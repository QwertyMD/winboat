use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::constants::{config_path, lock_path, winboat_dir, RECOMMENDED_VM_RAM_GB};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayAdapter {
    #[default]
    Virtio,
    Std,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum MultiMonitorMode {
    #[default]
    None,
    MultiMon,
    Span,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RdpArg {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    pub new_arg: String,
    pub is_replacement: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UsbPassthroughConfig {
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct WinApp {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub args: String,
    pub icon: String,
    pub source: String,
    #[serde(default)]
    pub usage: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VmConfig {
    pub installed: bool,
    pub install_folder: String,
    pub disk_path: String,
    pub disk_format: String,
    pub windows_version: String,
    pub windows_language: String,
    pub cpu_cores: u32,
    pub ram_gb: u32,
    pub disk_space_gb: u32,
    pub username: String,
    pub password: String,
    pub shared_folder_enabled: bool,
    pub shared_folder_path: String,
    pub use_virtio: bool,
    pub display_adapter: DisplayAdapter,
    pub vnc_enabled: bool,
    pub enable_tpm: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_iso_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtio_iso_path: Option<String>,
    pub install_completed: bool,
    #[serde(default)]
    pub extra_qemu_args: Vec<String>,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            installed: false,
            install_folder: String::new(),
            disk_path: String::new(),
            disk_format: "qcow2".to_string(),
            windows_version: "11".to_string(),
            windows_language: "English".to_string(),
            cpu_cores: 4,
            ram_gb: RECOMMENDED_VM_RAM_GB,
            disk_space_gb: 64,
            username: "winboat".to_string(),
            password: String::new(),
            shared_folder_enabled: false,
            shared_folder_path: String::new(),
            use_virtio: false,
            display_adapter: DisplayAdapter::Virtio,
            vnc_enabled: true,
            enable_tpm: true,
            windows_iso_path: None,
            virtio_iso_path: None,
            install_completed: false,
            extra_qemu_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuConfig {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pci_bdf: Option<String>,
    pub include_group_members: bool,
    pub use_supergfxctl: bool,
    pub auto_switch_to_vfio: bool,
    pub restore_integrated_on_stop: bool,
    pub hide_kvm: bool,
    pub hide_hypervisor_bit: bool,
    pub inject_acpi_battery: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_acpi_table_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vbios_rom_path: Option<String>,
    pub disable_virtual_display_when_passthrough: bool,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            pci_bdf: None,
            include_group_members: true,
            use_supergfxctl: true,
            auto_switch_to_vfio: true,
            restore_integrated_on_stop: false,
            hide_kvm: true,
            hide_hypervisor_bit: false,
            inject_acpi_battery: true,
            custom_acpi_table_path: None,
            vbios_rom_path: None,
            disable_virtual_display_when_passthrough: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RdpConfig {
    pub scale: u32,
    pub scale_desktop: u32,
    pub smartcard_enabled: bool,
    pub rdp_monitoring_enabled: bool,
    pub multi_monitor: MultiMonitorMode,
    #[serde(default)]
    pub rdp_args: Vec<RdpArg>,
}

impl Default for RdpConfig {
    fn default() -> Self {
        Self {
            scale: 100,
            scale_desktop: 100,
            smartcard_enabled: false,
            rdp_monitoring_enabled: false,
            multi_monitor: MultiMonitorMode::None,
            rdp_args: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(default)]
    pub vm: VmConfig,
    #[serde(default)]
    pub gpu: GpuConfig,
    #[serde(default)]
    pub rdp: RdpConfig,
    #[serde(default)]
    pub passed_through_devices: Vec<UsbPassthroughConfig>,
    #[serde(default)]
    pub custom_apps: Vec<WinApp>,
    #[serde(default)]
    pub advanced_features: bool,
    #[serde(default)]
    pub disable_animations: bool,
    #[serde(default = "default_sort_order")]
    pub apps_sort_order: String,
}

fn default_sort_order() -> String {
    "name".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vm: VmConfig::default(),
            gpu: GpuConfig::default(),
            rdp: RdpConfig::default(),
            passed_through_devices: Vec::new(),
            custom_apps: Vec::new(),
            advanced_features: false,
            disable_animations: false,
            apps_sort_order: default_sort_order(),
        }
    }
}

pub fn sanitize_rdp_args(args: Vec<RdpArg>) -> Vec<RdpArg> {
    args.into_iter()
        .filter(|arg| !arg.new_arg.trim().is_empty())
        .collect()
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    load_config_from(&path)
}

pub fn load_config_from(path: &Path) -> AppConfig {
    if !path.exists() {
        return AppConfig::default();
    }
    match fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
            Ok(mut cfg) => {
                cfg.rdp.rdp_args = sanitize_rdp_args(cfg.rdp.rdp_args);
                cfg
            }
            Err(_) => AppConfig::default(),
        },
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    save_config_to(&config_path(), cfg)
}

pub fn save_config_to(path: &Path, cfg: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let mut sanitized = cfg.clone();
    sanitized.rdp.rdp_args = sanitize_rdp_args(sanitized.rdp.rdp_args);
    let json = serde_json::to_string_pretty(&sanitized)
        .map_err(|e| format!("Failed to serialize config: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write temp config: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Failed to commit config: {e}"))?;
    Ok(())
}

pub fn log_line(path: &Path, level: &str, msg: &str) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{ts} | {level} | {msg}");
    }
}

pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    pub fn acquire() -> Result<Self, String> {
        let dir = winboat_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create winboat dir: {e}"))?;
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path())
            .map_err(|e| format!("Failed to open lock file: {e}"))?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            return Err("Another instance of WinBoat is already running.".to_string());
        }
        Ok(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn config_roundtrip_and_sanitize() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("winboat-cfg-test-{nonce}"));
        let path = dir.join("winboat.config.json");

        let mut cfg = AppConfig::default();
        cfg.vm.installed = true;
        cfg.vm.ram_gb = 12;
        cfg.gpu.enabled = true;
        cfg.gpu.pci_bdf = Some("0000:01:00.0".to_string());
        cfg.rdp.rdp_args = vec![
            RdpArg {
                original: None,
                new_arg: "   ".to_string(),
                is_replacement: false,
            },
            RdpArg {
                original: Some("/compression".to_string()),
                new_arg: "/gfx:AVC444:on".to_string(),
                is_replacement: true,
            },
        ];

        save_config_to(&path, &cfg).unwrap();
        let loaded = load_config_from(&path);
        assert!(loaded.vm.installed);
        assert_eq!(loaded.vm.ram_gb, 12);
        assert_eq!(loaded.gpu.pci_bdf.as_deref(), Some("0000:01:00.0"));
        assert_eq!(loaded.rdp.rdp_args.len(), 1);
        assert_eq!(loaded.rdp.rdp_args[0].new_arg, "/gfx:AVC444:on");

        let _ = fs::remove_dir_all(&dir);
    }
}
