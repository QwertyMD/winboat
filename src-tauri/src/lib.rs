pub mod commands;
pub mod config;
pub mod constants;
pub mod gpu;
pub mod guest;
pub mod qemu;
pub mod rdp;
pub mod resources;
pub mod specs;
pub mod usb;

use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

use crate::commands::{AppState, VmStateSnapshot};
use crate::config::{load_config, save_config, InstanceLock};
use crate::constants::qmp_sock_path;
use crate::guest::{guest_health_sync, guest_metrics_sync, guest_rdp_status_sync};
use crate::qemu::qmp::QmpClient;
use crate::qemu::{QemuManager, VmStatus};
use crate::resources::memory::{
    read_host_memory_mib, read_process_rss_mb, DynamicMemoryController,
};
use crate::resources::storage::inspect_disk_actual_mb;
use crate::usb::{list_host_usb_devices, qmp_attach_usb};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _lock = match InstanceLock::acquire() {
        Ok(lock) => Some(lock),
        Err(msg) => {
            eprintln!("{msg}");
            return;
        }
    };

    let initial_cfg = load_config();
    let state = AppState {
        config: Arc::new(RwLock::new(initial_cfg)),
        qemu: Arc::new(QemuManager::new()),
        vm_snapshot: Arc::new(RwLock::new(VmStateSnapshot::default())),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(state)
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut was_online = false;
                let mut last_snapshot: Option<VmStateSnapshot> = None;
                let mut mem_ctrl = DynamicMemoryController::default();

                loop {
                    let state = handle.state::<AppState>();
                    let status = state.qemu.get_status().await;
                    let cfg_snap = state.config.read().await.clone();

                    let is_online = if status == VmStatus::Running {
                        tokio::task::spawn_blocking(guest_health_sync)
                            .await
                            .unwrap_or(false)
                    } else {
                        false
                    };

                    let metrics = if is_online {
                        tokio::task::spawn_blocking(guest_metrics_sync)
                            .await
                            .ok()
                            .and_then(|r| r.ok())
                            .unwrap_or_default()
                    } else {
                        Default::default()
                    };

                    let rdp_connected = if is_online && cfg_snap.rdp.rdp_monitoring_enabled {
                        tokio::task::spawn_blocking(guest_rdp_status_sync)
                            .await
                            .ok()
                            .and_then(|r| r.ok())
                            .unwrap_or(false)
                    } else {
                        false
                    };

                    // Dynamic host-shared memory controller & RSS reporting
                    let (shared_gpu_active, active_cpu_threads, ram_ceiling_mb) =
                        state.qemu.runtime_flags().await;
                    let mut host_ram_rss_mb = 0_u64;
                    let mut ram_actual_mb = 0_u64;
                    let mut balloon_active = false;

                    if status == VmStatus::Running {
                        if let Some(pid) = state.qemu.active_qemu_pid().await {
                            host_ram_rss_mb = read_process_rss_mb(pid).unwrap_or(0);
                        }
                        if cfg_snap.vm.dynamic_memory && ram_ceiling_mb > 0 && !shared_gpu_active {
                            let sock = qmp_sock_path();
                            if sock.exists() {
                                if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                                    if let Ok(actual_bytes) = qmp.query_balloon().await {
                                        let actual_mib = actual_bytes / (1024 * 1024);
                                        ram_actual_mb = actual_mib;
                                        let guest_usable_mib = qmp
                                            .query_balloon_stats()
                                            .await
                                            .ok()
                                            .and_then(|s| s.available_bytes.or(s.free_bytes))
                                            .map(|b| b / (1024 * 1024));
                                        let (host_total_mib, host_avail_mib) = read_host_memory_mib();
                                        let guest_min_mib = (cfg_snap.vm.ram_min_gb.max(2) as u64) * 1024;
                                        if let Some(target_mib) = mem_ctrl.plan_adjustment(
                                            host_total_mib,
                                            host_avail_mib,
                                            ram_ceiling_mb,
                                            actual_mib,
                                            guest_min_mib,
                                            guest_usable_mib,
                                        ) {
                                            let _ = qmp
                                                .set_balloon(target_mib * 1024 * 1024)
                                                .await;
                                        }
                                        balloon_active = mem_ctrl.driver_active();
                                    }
                                }
                            }
                        }
                    } else {
                        mem_ctrl.reset();
                    }

                    // Dynamic storage tracking & optional auto-grow ceiling
                    let disk_host_actual_mb = inspect_disk_actual_mb(&cfg_snap.vm.disk_path);
                    let disk_virtual_ceiling_mb = (cfg_snap.vm.disk_space_gb as u64) * 1024;
                    if is_online
                        && cfg_snap.vm.dynamic_storage
                        && cfg_snap.vm.auto_grow_disk
                        && metrics.disk.percentage >= 90.0
                        && metrics.disk.total > 0
                    {
                        let mut cfg_grow = cfg_snap.clone();
                        if let Ok(new_gb) = state.qemu.expand_disk(&mut cfg_grow, 64).await {
                            let mut guard = state.config.write().await;
                            guard.vm.disk_space_gb = new_gb;
                        }
                    }

                    if is_online && !was_online {
                        if !cfg_snap.vm.install_completed {
                            let mut cfg = state.config.write().await;
                            if !cfg.vm.install_completed {
                                cfg.vm.install_completed = true;
                                cfg.vm.windows_iso_path = None;
                                let _ = save_config(&cfg);
                            }
                        }
                        let pt_list = cfg_snap.passed_through_devices.clone();
                        if !pt_list.is_empty() {
                            let host_devs = list_host_usb_devices(Some(&handle));
                            for pt in pt_list {
                                if let Some(dev) = host_devs.iter().find(|d| {
                                    d.vendor_id == pt.vendor_id && d.product_id == pt.product_id
                                }) {
                                    let _ = qmp_attach_usb(dev).await;
                                }
                            }
                        }
                    }
                    was_online = is_online;

                    let snapshot = VmStateSnapshot {
                        status: Some(status),
                        is_online,
                        rdp_connected,
                        metrics,
                        host_ram_rss_mb,
                        ram_actual_mb,
                        ram_ceiling_mb,
                        balloon_active,
                        disk_host_actual_mb,
                        disk_virtual_ceiling_mb,
                        active_cpu_threads,
                        shared_gpu_active,
                    };
                    *state.vm_snapshot.write().await = snapshot.clone();
                    if last_snapshot.as_ref() != Some(&snapshot) {
                        last_snapshot = Some(snapshot.clone());
                        let _ = handle.emit("vm-state-updated", snapshot);
                    }
                    let sleep_secs = if status == VmStatus::Running { 3 } else { 3 };
                    tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_host_username,
            commands::get_host_specs_cmd,
            commands::get_memory_info_cmd,
            commands::get_disk_space_cmd,
            commands::check_path_writable_cmd,
            commands::get_log_paths,
            commands::is_installed_cmd,
            commands::get_config_cmd,
            commands::save_config_cmd,
            commands::start_install_cmd,
            commands::get_vm_state_cmd,
            commands::start_vm_cmd,
            commands::stop_vm_cmd,
            commands::restart_vm_cmd,
            commands::pause_vm_cmd,
            commands::unpause_vm_cmd,
            commands::open_windows_desktop_cmd,
            commands::open_windows_rdp_cmd,
            commands::open_vm_console_cmd,
            commands::get_vnc_port,
            commands::reset_winboat_cmd,
            commands::get_gpu_overview_cmd,
            commands::install_shared_gpu_runtime_cmd,
            commands::build_guest_drivers_iso_cmd,
            commands::set_cpu_priority_cmd,
            commands::reclaim_disk_space_cmd,
            commands::expand_disk_ceiling_cmd,
            commands::list_usb_devices_cmd,
            commands::add_usb_passthrough_cmd,
            commands::remove_usb_passthrough_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
