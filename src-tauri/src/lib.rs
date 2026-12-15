pub mod commands;
pub mod config;
pub mod constants;
pub mod gpu;
pub mod guest;
pub mod qemu;
pub mod rdp;
pub mod specs;
pub mod usb;

use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

use crate::commands::{AppState, VmStateSnapshot};
use crate::config::{load_config, save_config, InstanceLock};
use crate::guest::{guest_health_sync, guest_metrics_sync, guest_rdp_status_sync};
use crate::qemu::{QemuManager, VmStatus};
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
                loop {
                    let state = handle.state::<AppState>();
                    let status = state.qemu.get_status().await;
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

                    let rdp_monitoring = state.config.read().await.rdp.rdp_monitoring_enabled;
                    let rdp_connected = if is_online && rdp_monitoring {
                        tokio::task::spawn_blocking(guest_rdp_status_sync)
                            .await
                            .ok()
                            .and_then(|r| r.ok())
                            .unwrap_or(false)
                    } else {
                        false
                    };

                    if is_online && !was_online {
                        if !state.config.read().await.vm.install_completed {
                            let mut cfg = state.config.write().await;
                            if !cfg.vm.install_completed {
                                cfg.vm.install_completed = true;
                                cfg.vm.windows_iso_path = None;
                                let _ = save_config(&cfg);
                            }
                        }
                        let pt_list = state.config.read().await.passed_through_devices.clone();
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
                        is_updating_guest_server: false,
                    };
                    *state.vm_snapshot.write().await = snapshot.clone();
                    if last_snapshot.as_ref() != Some(&snapshot) {
                        last_snapshot = Some(snapshot.clone());
                        let _ = handle.emit("vm-state-updated", snapshot);
                    }
                    let sleep_secs = if status == VmStatus::Running { 2 } else { 3 };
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
            commands::open_vm_console_cmd,
            commands::get_vnc_port,
            commands::reset_winboat_cmd,
            commands::get_gpu_overview_cmd,
            commands::switch_supergfx_mode_cmd,
            commands::fix_vfio_permissions_cmd,
            commands::get_recommended_supergfxd_conf_cmd,
            commands::get_apps_cmd,
            commands::launch_app_cmd,
            commands::add_custom_app_cmd,
            commands::update_custom_app_cmd,
            commands::remove_custom_app_cmd,
            commands::fetch_app_icon_cmd,
            commands::resize_icon_file_cmd,
            commands::list_usb_devices_cmd,
            commands::add_usb_passthrough_cmd,
            commands::remove_usb_passthrough_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
