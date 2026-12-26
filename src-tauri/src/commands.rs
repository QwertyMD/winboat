use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::RwLock;

use crate::config::{save_config, AppConfig, CpuPriority, GpuMode};
use crate::constants::{
    drivers_iso_path, gpupv_run_dir, qemu_log_path, winboat_log_path, HOST_VNC_PORT,
};
use crate::gpu::runtime::{
    build_guest_drivers_iso, detect_shared_gpu_runtime, install_shared_gpu_runtime,
    SharedGpuRuntime,
};
use crate::gpu::vulkan::enumerate_host_gpus;
use crate::gpu::{get_gpu_overview, GpuOverview};
use crate::guest::{guest_trim_storage_sync, Metrics};
use crate::qemu::install::{run_installation, InstallConfiguration, InstallProgressEvent};
use crate::qemu::{QemuManager, VmStatus};
use crate::rdp::{open_guesthouse_screen, open_vnc_console, open_windows_desktop};
use crate::resources::cpu::apply_live_cpu_priority;
use crate::specs::{
    get_disk_space_gb, get_host_specs, get_memory_info, is_path_writable, DiskSpaceInfo,
    HostSpecs, MemoryInfo,
};
use crate::usb::{list_host_usb_devices, qmp_attach_usb, qmp_detach_usb, HostUsbDevice};

pub struct AppState {
    pub config: Arc<RwLock<AppConfig>>,
    pub qemu: Arc<QemuManager>,
    pub vm_snapshot: Arc<RwLock<VmStateSnapshot>>,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VmStateSnapshot {
    pub status: Option<VmStatus>,
    pub is_online: bool,
    pub rdp_connected: bool,
    pub metrics: Metrics,
    pub host_ram_rss_mb: u64,
    pub ram_actual_mb: u64,
    pub ram_ceiling_mb: u64,
    pub balloon_active: bool,
    pub disk_host_actual_mb: u64,
    pub disk_virtual_ceiling_mb: u64,
    pub active_cpu_threads: u32,
    pub shared_gpu_active: bool,
}

#[tauri::command]
pub fn get_host_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

#[tauri::command]
pub async fn get_host_specs_cmd() -> Result<HostSpecs, String> {
    tokio::task::spawn_blocking(get_host_specs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_memory_info_cmd() -> Result<MemoryInfo, String> {
    tokio::task::spawn_blocking(get_memory_info)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_disk_space_cmd(path: String) -> Result<DiskSpaceInfo, String> {
    tokio::task::spawn_blocking(move || get_disk_space_gb(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn check_path_writable_cmd(path: String) -> Result<bool, String> {
    tokio::task::spawn_blocking(move || is_path_writable(&path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_log_paths() -> (String, String) {
    (
        winboat_log_path().to_string_lossy().to_string(),
        qemu_log_path().to_string_lossy().to_string(),
    )
}

#[tauri::command]
pub async fn is_installed_cmd(state: State<'_, AppState>) -> Result<bool, String> {
    let cfg = state.config.read().await;
    Ok(cfg.vm.installed && !cfg.vm.disk_path.is_empty())
}

#[tauri::command]
pub async fn get_config_cmd(state: State<'_, AppState>) -> Result<AppConfig, String> {
    Ok(state.config.read().await.clone())
}

#[tauri::command]
pub async fn save_config_cmd(
    state: State<'_, AppState>,
    new_config: AppConfig,
) -> Result<(), String> {
    let priority = new_config.vm.cpu_priority;
    save_config(&new_config)?;
    let mut guard = state.config.write().await;
    *guard = new_config;
    drop(guard);
    let _ = tokio::task::spawn_blocking(move || apply_live_cpu_priority(priority)).await;
    Ok(())
}

#[tauri::command]
pub async fn start_install_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    install_config: InstallConfiguration,
) -> Result<(), String> {
    let qemu = state.qemu.clone();
    let cfg = state.config.clone();
    tokio::spawn(async move {
        if let Err(err) = run_installation(app.clone(), qemu, cfg, install_config).await {
            let _ = app.emit(
                "install-progress",
                InstallProgressEvent {
                    state: "Install Error".to_string(),
                    message: err,
                },
            );
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn get_vm_state_cmd(state: State<'_, AppState>) -> Result<VmStateSnapshot, String> {
    Ok(state.vm_snapshot.read().await.clone())
}

#[tauri::command]
pub async fn start_vm_cmd(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state.config.read().await.clone();
    let install_mode = !cfg.vm.install_completed;
    state.qemu.start_vm(&cfg, install_mode).await
}

#[tauri::command]
pub async fn stop_vm_cmd(state: State<'_, AppState>, force: bool) -> Result<String, String> {
    let cfg = state.config.read().await.clone();
    state.qemu.stop_vm(&cfg, force).await
}

#[tauri::command]
pub async fn restart_vm_cmd(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state.config.read().await.clone();
    state.qemu.restart_vm(&cfg).await
}

#[tauri::command]
pub async fn pause_vm_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.qemu.pause_vm().await
}

#[tauri::command]
pub async fn unpause_vm_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.qemu.unpause_vm().await
}

#[tauri::command]
pub async fn open_windows_desktop_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    let (shared_gpu_active, _, _) = state.qemu.runtime_flags().await;
    let display_ready = gpupv_run_dir().join("display.sock").exists();
    if cfg.gpu.mode == GpuMode::Shared
        && (shared_gpu_active || display_ready)
        && detect_shared_gpu_runtime().screen_binary.is_some()
    {
        return tokio::task::spawn_blocking(open_guesthouse_screen)
            .await
            .map_err(|e| e.to_string())?;
    }
    tokio::task::spawn_blocking(move || open_windows_desktop(&cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_windows_rdp_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    tokio::task::spawn_blocking(move || open_windows_desktop(&cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn open_vm_console_cmd() -> Result<(), String> {
    tokio::task::spawn_blocking(open_vnc_console)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_vnc_port() -> u16 {
    HOST_VNC_PORT
}

#[tauri::command]
pub async fn reset_winboat_cmd(state: State<'_, AppState>) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    state.qemu.reset_winboat(&cfg).await?;
    let mut guard = state.config.write().await;
    *guard = AppConfig::default();
    Ok(())
}

#[tauri::command]
pub async fn get_gpu_overview_cmd(state: State<'_, AppState>) -> Result<GpuOverview, String> {
    let cfg = state.config.read().await.clone();
    tokio::task::spawn_blocking(move || get_gpu_overview(&cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_shared_gpu_runtime_cmd(app: AppHandle) -> Result<SharedGpuRuntime, String> {
    tokio::task::spawn_blocking(move || install_shared_gpu_runtime(Some(&app)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn build_guest_drivers_iso_cmd() -> Result<String, String> {
    tokio::task::spawn_blocking(|| {
        let runtime = detect_shared_gpu_runtime();
        if !runtime.installed {
            return Err("Install the Shared GPU runtime first.".to_string());
        }
        let gpus = enumerate_host_gpus();
        let primary = crate::gpu::vulkan::select_primary_gpu(&gpus, None);
        let path = build_guest_drivers_iso(&runtime, primary, &drivers_iso_path())?;
        Ok(path.to_string_lossy().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn set_cpu_priority_cmd(
    state: State<'_, AppState>,
    priority: CpuPriority,
) -> Result<(), String> {
    {
        let mut cfg = state.config.write().await;
        cfg.vm.cpu_priority = priority;
        save_config(&cfg)?;
    }
    tokio::task::spawn_blocking(move || apply_live_cpu_priority(priority))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reclaim_disk_space_cmd() -> Result<String, String> {
    tokio::task::spawn_blocking(guest_trim_storage_sync)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn expand_disk_ceiling_cmd(
    state: State<'_, AppState>,
    add_gb: u32,
) -> Result<u32, String> {
    let mut cfg = state.config.read().await.clone();
    let new_gb = state.qemu.expand_disk(&mut cfg, add_gb.max(16)).await?;
    let mut guard = state.config.write().await;
    guard.vm.disk_space_gb = new_gb;
    Ok(new_gb)
}

#[tauri::command]
pub async fn list_usb_devices_cmd(app: AppHandle) -> Result<Vec<HostUsbDevice>, String> {
    tokio::task::spawn_blocking(move || list_host_usb_devices(Some(&app)))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn add_usb_passthrough_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    device: HostUsbDevice,
) -> Result<(), String> {
    {
        let mut cfg = state.config.write().await;
        if !cfg
            .passed_through_devices
            .iter()
            .any(|d| d.vendor_id == device.vendor_id && d.product_id == device.product_id)
        {
            cfg.passed_through_devices
                .push(crate::config::UsbPassthroughConfig {
                    vendor_id: device.vendor_id,
                    product_id: device.product_id,
                    manufacturer: device.manufacturer.clone(),
                    product: device.product.clone(),
                });
            save_config(&cfg)?;
        }
    }
    let _ = qmp_attach_usb(&device).await;
    let _ = app;
    Ok(())
}

#[tauri::command]
pub async fn remove_usb_passthrough_cmd(
    state: State<'_, AppState>,
    vendor_id: u16,
    product_id: u16,
) -> Result<(), String> {
    {
        let mut cfg = state.config.write().await;
        cfg.passed_through_devices
            .retain(|d| d.vendor_id != vendor_id || d.product_id != product_id);
        save_config(&cfg)?;
    }
    let _ = qmp_detach_usb(vendor_id, product_id).await;
    Ok(())
}
