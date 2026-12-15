use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::RwLock;

use crate::config::{save_config, AppConfig, WinApp};
use crate::constants::{qemu_log_path, winboat_log_path, HOST_VNC_PORT};
use crate::gpu::supergfx::{recommended_supergfxd_conf, switch_mode, GfxMode, SwitchModeResult};
use crate::gpu::vfio::grant_vfio_device_access;
use crate::gpu::{get_gpu_overview, GpuOverview};
use crate::guest::{
    add_custom_app as guest_add_custom_app, fetch_app_icon_sync, fetch_guest_apps_sync,
    increment_app_usage, remove_custom_app as guest_remove_custom_app, resize_icon_to_base64_png,
    update_custom_app as guest_update_custom_app, Metrics,
};
use crate::qemu::install::{run_installation, InstallConfiguration, InstallProgressEvent};
use crate::qemu::{QemuManager, VmStatus};
use crate::rdp::{launch_app as rdp_launch_app, open_vnc_console};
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
    pub is_updating_guest_server: bool,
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
    save_config(&new_config)?;
    let mut guard = state.config.write().await;
    *guard = new_config;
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
    Ok(tokio::task::spawn_blocking(move || get_gpu_overview(&cfg))
        .await
        .map_err(|e| e.to_string())?)
}

#[tauri::command]
pub async fn switch_supergfx_mode_cmd(mode: String) -> Result<SwitchModeResult, String> {
    let parsed = GfxMode::parse(&mode);
    Ok(tokio::task::spawn_blocking(move || switch_mode(parsed))
        .await
        .map_err(|e| e.to_string())?)
}

#[tauri::command]
pub async fn fix_vfio_permissions_cmd(group: i32) -> Result<String, String> {
    tokio::task::spawn_blocking(move || grant_vfio_device_access(group))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_recommended_supergfxd_conf_cmd() -> String {
    recommended_supergfxd_conf()
}

#[tauri::command]
pub async fn get_apps_cmd(
    state: State<'_, AppState>,
    presets: Vec<WinApp>,
) -> Result<Vec<WinApp>, String> {
    let cfg = state.config.read().await.clone();
    tokio::task::spawn_blocking(move || fetch_guest_apps_sync(&cfg, presets))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn launch_app_cmd(state: State<'_, AppState>, app: WinApp) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    increment_app_usage(&app.name);
    tokio::task::spawn_blocking(move || rdp_launch_app(&app, &cfg))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn add_custom_app_cmd(state: State<'_, AppState>, app: WinApp) -> Result<(), String> {
    let mut cfg = state.config.write().await;
    guest_add_custom_app(&mut cfg, app)
}

#[tauri::command]
pub async fn update_custom_app_cmd(
    state: State<'_, AppState>,
    old_name: String,
    updated: WinApp,
) -> Result<(), String> {
    let mut cfg = state.config.write().await;
    guest_update_custom_app(&mut cfg, &old_name, updated)
}

#[tauri::command]
pub async fn remove_custom_app_cmd(state: State<'_, AppState>, name: String) -> Result<(), String> {
    let mut cfg = state.config.write().await;
    guest_remove_custom_app(&mut cfg, &name)
}

#[tauri::command]
pub async fn fetch_app_icon_cmd(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || fetch_app_icon_sync(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn resize_icon_file_cmd(file_path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || resize_icon_to_base64_png(&file_path))
        .await
        .map_err(|e| e.to_string())?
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
