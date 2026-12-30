pub mod commands;
pub mod config;
pub mod constants;
pub mod gpu;
pub mod guest;
pub mod guest_tools;
pub mod qemu;
pub mod rdp;
pub mod resources;
pub mod specs;
pub mod tray;
pub mod usb;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tokio::sync::{watch, RwLock};
use tokio::task::JoinHandle;

use crate::commands::{AppState, VmStateSnapshot};
use crate::config::{
    load_config, log_line, save_config, GpuConfig, GpuMode, InstanceLock, VmConfig,
};
use crate::constants::{qmp_sock_path, winboat_log_path};
use crate::guest::{
    guest_extend_storage_sync, guest_gpu_drivers_sync, guest_health_sync, guest_metrics_sync,
    DiskMetrics, GuestGpuDrivers,
};
use crate::guest_tools::{keep_guest_current, Upkeep};
use crate::qemu::install::resolve_guest_server_dist_dir;
use crate::qemu::qmp::QmpClient;
use crate::qemu::{QemuManager, VmStatus};
use crate::resources::memory::{
    read_host_memory_mib, read_process_rss_mb, DynamicMemoryController,
};
use crate::resources::storage::{
    inspect_disk_actual_mb, plan_auto_grow, read_disk_image_info, AutoGrow,
};
use crate::usb::{list_host_usb_devices, qmp_attach_usb};

const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// Extending C: takes Windows a while to show in its metrics, and a failed attempt is not worth
/// repeating at each poll.
const AUTO_GROW_INTERVAL: Duration = Duration::from_secs(600);
const AUTO_GROW_STEP_GB: u32 = 64;
const UPKEEP_ATTEMPTS: u32 = 3;
const UPKEEP_RETRY_DELAY: Duration = Duration::from_secs(60);
/// How soon a finished driver setup in Windows shows in the app
const DRIVER_CHECK_INTERVAL: Duration = Duration::from_secs(20);

/// Grows the disk or C: if C: is filling up. Whether it tried.
async fn auto_grow_disk(state: &AppState, vm: &VmConfig, disk: &DiskMetrics) -> bool {
    // Spares a qemu-img run at each poll while there is plenty of room
    if plan_auto_grow(disk.total, disk.percentage, 0) == AutoGrow::Nothing {
        return false;
    }
    let path = vm.disk_path.clone();
    let info = tokio::task::spawn_blocking(move || read_disk_image_info(&path)).await;
    let plan = match info {
        Ok(Ok(info)) => plan_auto_grow(
            disk.total,
            disk.percentage,
            info.virtual_bytes / (1024 * 1024),
        ),
        Ok(Err(err)) => {
            log_line(&winboat_log_path(), "WARN", &format!("Auto-grow: {err}"));
            return true;
        }
        Err(_) => return true,
    };
    let warning = if plan == AutoGrow::GrowDisk {
        match state.qemu.expand_disk(vm, AUTO_GROW_STEP_GB).await {
            Ok(expansion) => {
                let mut guard = state.config.write().await;
                guard.vm.disk_space_gb = expansion.new_gb;
                let _ = save_config(&guard);
                log_line(
                    &winboat_log_path(),
                    "INFO",
                    &format!("Auto-grow: the disk is now {} GB.", expansion.new_gb),
                );
                expansion.warning
            }
            Err(err) => Some(err),
        }
    } else {
        match tokio::task::spawn_blocking(guest_extend_storage_sync).await {
            Ok(extended) => extended.err(),
            Err(err) => Some(err.to_string()),
        }
    };
    if let Some(warning) = warning {
        log_line(&winboat_log_path(), "WARN", &format!("Auto-grow: {warning}"));
    }
    true
}

/// Brings the programs in Windows up to date in the background, a few attempts for each VM start.
#[derive(Default)]
struct GuestUpkeep {
    attempts: u32,
    finished: bool,
    not_before: Option<Instant>,
    running: Option<JoinHandle<Result<Upkeep, String>>>,
}

impl GuestUpkeep {
    async fn poll(&mut self, app: &AppHandle, shared_gpu: bool) {
        if let Some(task) = self.running.take_if(|task| task.is_finished()) {
            match task.await {
                Ok(Ok(round)) => {
                    for note in &round.notes {
                        log_line(&winboat_log_path(), "INFO", note);
                    }
                    self.finished = !round.again;
                }
                Ok(Err(err)) => log_line(&winboat_log_path(), "WARN", &err),
                Err(err) => log_line(&winboat_log_path(), "WARN", &err.to_string()),
            }
            self.not_before = Some(Instant::now() + UPKEEP_RETRY_DELAY);
        }
        if self.finished
            || self.running.is_some()
            || self.attempts >= UPKEEP_ATTEMPTS
            || self.not_before.is_some_and(|at| Instant::now() < at)
        {
            return;
        }
        self.attempts += 1;
        let update_zip = resolve_guest_server_dist_dir(app)
            .map(|dir| dir.join("update").join("winboat_guest_server.zip"))
            .filter(|zip| zip.is_file());
        self.running = Some(tokio::task::spawn_blocking(move || {
            keep_guest_current(update_zip.as_deref(), shared_gpu)
        }));
    }
}

/// Asks Windows which GPU drivers it has: once per VM start, and on until all are installed.
#[derive(Default)]
struct DriverCheck {
    finished: bool,
    not_before: Option<Instant>,
    last_error: Option<String>,
    running: Option<JoinHandle<Result<Option<GuestGpuDrivers>, String>>>,
}

impl DriverCheck {
    async fn poll(&mut self, state: &AppState) {
        if let Some(task) = self.running.take_if(|task| task.is_finished()) {
            match task.await {
                Ok(Ok(Some(found))) => {
                    self.finished = found.nvidia && found.display && found.identity;
                    let mut cfg = state.config.write().await;
                    let mut gpu = cfg.gpu.clone();
                    note_guest_drivers(&mut gpu, found);
                    if gpu != cfg.gpu {
                        cfg.gpu = gpu;
                        let _ = save_config(&cfg);
                        log_line(
                            &winboat_log_path(),
                            "INFO",
                            &format!("GPU drivers in Windows: {found:?}"),
                        );
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(err)) => {
                    if self.last_error.as_ref() != Some(&err) {
                        log_line(&winboat_log_path(), "WARN", &err);
                        self.last_error = Some(err);
                    }
                }
                Err(err) => log_line(&winboat_log_path(), "WARN", &err.to_string()),
            }
            self.not_before = Some(Instant::now() + DRIVER_CHECK_INTERVAL);
        }
        if self.finished
            || self.running.is_some()
            || self.not_before.is_some_and(|at| Instant::now() < at)
        {
            return;
        }
        self.running = Some(tokio::task::spawn_blocking(guest_gpu_drivers_sync));
    }
}

fn note_guest_drivers(gpu: &mut GpuConfig, found: GuestGpuDrivers) {
    gpu.driver_installed = found.nvidia;
    gpu.display_driver_installed = found.display;
    gpu.vendor_identity_staged = found.identity;
    if gpu.guest_drivers_ready() {
        gpu.attach_drivers_iso = false;
    }
}

pub fn request_quit(app: AppHandle) {
    let should_start = {
        let state = app.state::<AppState>();
        !state.quitting.swap(true, Ordering::SeqCst)
    };
    if !should_start {
        return;
    }

    {
        let state = app.state::<AppState>();
        let _ = state.shutdown_tx.send(true);
    }

    log_line(
        &winboat_log_path(),
        "INFO",
        "Quitting WinBoat; shutting down VM and closing all resources...",
    );

    let hide_app = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = hide_app.get_webview_window("main") {
            let _ = win.hide();
        }
    });

    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        if let Some(tray) = state.tray_handle.read().await.clone() {
            let _ = tray
                .update(|t| {
                    t.quitting = true;
                })
                .await;
        }

        let _ = tokio::task::spawn_blocking(crate::rdp::close_all_viewers).await;

        let cfg = state.config.read().await.clone();
        state.qemu.shutdown_everything(&cfg).await;

        if let Some(tray) = state.tray_handle.write().await.take() {
            tray.shutdown().await;
        }

        log_line(&winboat_log_path(), "INFO", "WinBoat shutdown complete.");
        state.shutdown_complete.store(true, Ordering::SeqCst);
        app.exit(0);
    });
}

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
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let state = AppState {
        config: Arc::new(RwLock::new(initial_cfg)),
        qemu: Arc::new(QemuManager::new()),
        vm_snapshot: Arc::new(RwLock::new(VmStateSnapshot::default())),
        quitting: Arc::new(AtomicBool::new(false)),
        shutdown_complete: Arc::new(AtomicBool::new(false)),
        shutdown_tx,
        tray_handle: Arc::new(RwLock::new(None)),
        tray_available: Arc::new(AtomicBool::new(false)),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        .difference(tauri_plugin_window_state::StateFlags::VISIBLE),
                )
                .build(),
        )
        .manage(state)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = window.state::<AppState>();
                    if !state.is_quitting() {
                        api.prevent_close();
                        if state.has_tray() {
                            let _ = window.hide();
                        } else {
                            request_quit(window.app_handle().clone());
                        }
                    } else if !state.is_shutdown_complete() {
                        api.prevent_close();
                    }
                }
            }
        })
        .setup(|app| {
            let tray_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                match crate::tray::spawn_tray(tray_app.clone()).await {
                    Ok(handle) => {
                        let state = tray_app.state::<AppState>();
                        *state.tray_handle.write().await = Some(handle);
                        state.tray_available.store(true, Ordering::SeqCst);
                    }
                    Err(err) => {
                        log_line(
                            &winboat_log_path(),
                            "WARN",
                            &format!(
                                "System tray unavailable; closing window will quit WinBoat: {err}"
                            ),
                        );
                    }
                }
            });

            let sig_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::signal::unix::{signal, SignalKind};
                let mut sigterm = signal(SignalKind::terminate()).ok();
                let mut sigint = signal(SignalKind::interrupt()).ok();
                tokio::select! {
                    _ = async {
                        if let Some(ref mut s) = sigterm {
                            s.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {}
                    _ = async {
                        if let Some(ref mut s) = sigint {
                            s.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {}
                }
                request_quit(sig_app);
            });

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut was_online = false;
                let mut last_snapshot: Option<VmStateSnapshot> = None;
                let mut mem_ctrl = DynamicMemoryController::default();
                let mut last_auto_grow: Option<Instant> = None;
                let mut upkeep = GuestUpkeep::default();
                let mut driver_check = DriverCheck::default();

                loop {
                    if *shutdown_rx.borrow() {
                        break;
                    }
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
                        if !*shutdown_rx.borrow()
                            && cfg_snap.vm.dynamic_memory
                            && ram_ceiling_mb > 0
                            && !shared_gpu_active
                        {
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
                                        if let Some(target_mib) = mem_ctrl.plan_adjustment(
                                            host_total_mib,
                                            host_avail_mib,
                                            ram_ceiling_mb,
                                            actual_mib,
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

                    // Dynamic storage tracking & auto-grow ceiling
                    let disk_host_actual_mb = inspect_disk_actual_mb(&cfg_snap.vm.disk_path);
                    let disk_virtual_ceiling_mb = (cfg_snap.vm.disk_space_gb as u64) * 1024;
                    if !*shutdown_rx.borrow()
                        && is_online
                        && last_auto_grow.is_none_or(|at| at.elapsed() >= AUTO_GROW_INTERVAL)
                        && auto_grow_disk(&state, &cfg_snap.vm, &metrics.disk).await
                    {
                        last_auto_grow = Some(Instant::now());
                    }

                    // Guest server and guest tools, once per start of the VM
                    if status != VmStatus::Running {
                        upkeep = GuestUpkeep::default();
                        driver_check = DriverCheck::default();
                    } else if is_online && !*shutdown_rx.borrow() {
                        upkeep.poll(&handle, shared_gpu_active).await;
                        if cfg_snap.gpu.mode == GpuMode::Shared {
                            driver_check.poll(&state).await;
                        }
                    }

                    if is_online && !was_online && !*shutdown_rx.borrow() {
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
                        metrics,
                        host_ram_rss_mb,
                        ram_actual_mb,
                        ram_ceiling_mb,
                        balloon_active,
                        disk_host_actual_mb,
                        disk_virtual_ceiling_mb,
                        active_cpu_threads,
                        shared_gpu_active,
                        gpu_drivers_installed: cfg_snap.gpu.guest_drivers_ready(),
                        gpu_restart_needed: shared_gpu_active
                            && cfg_snap.gpu.guest_drivers_ready()
                            && state.qemu.started_without_gpu_identity().await,
                    };
                    *state.vm_snapshot.write().await = snapshot.clone();
                    if last_snapshot.as_ref() != Some(&snapshot) {
                        last_snapshot = Some(snapshot.clone());
                        let _ = handle.emit("vm-state-updated", snapshot);
                    }
                    tokio::select! {
                        _ = tokio::time::sleep(POLL_INTERVAL) => {}
                        _ = shutdown_rx.changed() => { break; }
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_host_username,
            commands::get_host_specs_cmd,
            commands::get_disk_space_cmd,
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
            commands::reclaim_disk_space_cmd,
            commands::expand_disk_ceiling_cmd,
            commands::list_usb_devices_cmd,
            commands::add_usb_passthrough_cmd,
            commands::remove_usb_passthrough_cmd,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            let state = app_handle.state::<AppState>();
            if !state.is_shutdown_complete() {
                api.prevent_exit();
                request_quit(app_handle.clone());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_disc_stays_until_windows_has_everything() {
        let mut gpu = GpuConfig::default();
        note_guest_drivers(&mut gpu, GuestGpuDrivers { nvidia: true, display: true, identity: false });
        assert!(gpu.driver_installed && !gpu.guest_drivers_ready() && gpu.attach_drivers_iso);
        note_guest_drivers(&mut gpu, GuestGpuDrivers { nvidia: true, display: true, identity: true });
        assert!(gpu.guest_drivers_ready() && !gpu.attach_drivers_iso);
        // A Windows without the package must not be started with NVIDIA's number
        note_guest_drivers(&mut gpu, GuestGpuDrivers { nvidia: false, display: false, identity: false });
        assert!(!gpu.vendor_identity_staged);
    }
}
