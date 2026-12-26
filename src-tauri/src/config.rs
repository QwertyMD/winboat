use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::constants::{config_path, lock_path, winboat_dir, DEFAULT_DYNAMIC_DISK_GB, MIN_DYNAMIC_RAM_GB};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayAdapter {
    #[default]
    Virtio,
    Std,
    None,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CpuPriority {
    Low,
    #[default]
    Balanced,
    High,
}

impl CpuPriority {
    pub fn systemd_weight(&self) -> u32 {
        match self {
            CpuPriority::Low => 50,
            CpuPriority::Balanced => 100,
            CpuPriority::High => 200,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DiskBus {
    #[default]
    Auto,
    Nvme,
    VirtioBlk,
    Ahci,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum GpuMode {
    #[default]
    Shared,
    Virtual,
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

fn default_true() -> bool {
    true
}

fn default_disk_format() -> String {
    "qcow2".to_string()
}

fn default_windows_version() -> String {
    "11".to_string()
}

fn default_windows_language() -> String {
    "English".to_string()
}

fn default_cpu_cores() -> u32 {
    4
}

fn default_ram_gb() -> u32 {
    8
}

fn default_ram_min_gb() -> u32 {
    MIN_DYNAMIC_RAM_GB
}

fn default_disk_space_gb() -> u32 {
    DEFAULT_DYNAMIC_DISK_GB
}

fn default_username() -> String {
    "winboat".to_string()
}

fn default_rdp_scale() -> u32 {
    100
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VmConfig {
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub install_folder: String,
    #[serde(default)]
    pub disk_path: String,
    #[serde(default = "default_disk_format")]
    pub disk_format: String,
    #[serde(default = "default_windows_version")]
    pub windows_version: String,
    #[serde(default = "default_windows_language")]
    pub windows_language: String,
    #[serde(default = "default_true")]
    pub dynamic_cpu: bool,
    #[serde(default)]
    pub cpu_priority: CpuPriority,
    #[serde(default = "default_cpu_cores")]
    pub cpu_cores: u32,
    #[serde(default = "default_true")]
    pub dynamic_memory: bool,
    #[serde(default = "default_ram_min_gb")]
    pub ram_min_gb: u32,
    #[serde(default = "default_ram_gb")]
    pub ram_gb: u32,
    #[serde(default = "default_true")]
    pub dynamic_storage: bool,
    #[serde(default = "default_disk_space_gb")]
    pub disk_space_gb: u32,
    #[serde(default)]
    pub disk_bus: DiskBus,
    #[serde(default = "default_true")]
    pub auto_grow_disk: bool,
    #[serde(default = "default_username")]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub shared_folder_enabled: bool,
    #[serde(default)]
    pub shared_folder_path: String,
    #[serde(default)]
    pub use_virtio: bool,
    #[serde(default)]
    pub display_adapter: DisplayAdapter,
    #[serde(default = "default_true")]
    pub vnc_enabled: bool,
    #[serde(default = "default_true")]
    pub enable_tpm: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_iso_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtio_iso_path: Option<String>,
    #[serde(default)]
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
            disk_format: default_disk_format(),
            windows_version: default_windows_version(),
            windows_language: default_windows_language(),
            dynamic_cpu: true,
            cpu_priority: CpuPriority::Balanced,
            cpu_cores: default_cpu_cores(),
            dynamic_memory: true,
            ram_min_gb: default_ram_min_gb(),
            ram_gb: default_ram_gb(),
            dynamic_storage: true,
            disk_space_gb: default_disk_space_gb(),
            disk_bus: DiskBus::Auto,
            auto_grow_disk: true,
            username: default_username(),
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
    #[serde(default)]
    pub mode: GpuMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_gpu_uuid: Option<String>,
    #[serde(default)]
    pub hybrid_mode: bool,
    #[serde(default)]
    pub vram_reserve_mib: u32,
    #[serde(default)]
    pub host_window_mib: u32,
    #[serde(default)]
    pub driver_installed: bool,
    #[serde(default)]
    pub display_driver_installed: bool,
    #[serde(default)]
    pub vendor_identity_staged: bool,
    #[serde(default = "default_true")]
    pub attach_drivers_iso: bool,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            mode: GpuMode::Shared,
            host_gpu_uuid: None,
            hybrid_mode: false,
            vram_reserve_mib: 0,
            host_window_mib: 0,
            driver_installed: false,
            display_driver_installed: false,
            vendor_identity_staged: false,
            attach_drivers_iso: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RdpConfig {
    #[serde(default = "default_rdp_scale")]
    pub scale: u32,
    #[serde(default)]
    pub smartcard_enabled: bool,
    #[serde(default)]
    pub rdp_monitoring_enabled: bool,
    #[serde(default)]
    pub multi_monitor: MultiMonitorMode,
    #[serde(default)]
    pub rdp_args: Vec<RdpArg>,
}

impl Default for RdpConfig {
    fn default() -> Self {
        Self {
            scale: default_rdp_scale(),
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
    pub advanced_features: bool,
    #[serde(default)]
    pub disable_animations: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vm: VmConfig::default(),
            gpu: GpuConfig::default(),
            rdp: RdpConfig::default(),
            passed_through_devices: Vec::new(),
            advanced_features: false,
            disable_animations: false,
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
        cfg.vm.dynamic_cpu = true;
        cfg.vm.cpu_priority = CpuPriority::High;
        cfg.vm.dynamic_memory = true;
        cfg.vm.dynamic_storage = true;
        cfg.vm.disk_bus = DiskBus::Nvme;
        cfg.gpu.mode = GpuMode::Shared;
        cfg.gpu.host_gpu_uuid = Some("60270462-2264-2a5f-8f5e-06e54db2f04b".to_string());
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
        assert_eq!(loaded.vm.cpu_priority, CpuPriority::High);
        assert_eq!(loaded.vm.disk_bus, DiskBus::Nvme);
        assert_eq!(loaded.gpu.mode, GpuMode::Shared);
        assert_eq!(
            loaded.gpu.host_gpu_uuid.as_deref(),
            Some("60270462-2264-2a5f-8f5e-06e54db2f04b")
        );
        assert_eq!(loaded.rdp.rdp_args.len(), 1);
        assert_eq!(loaded.rdp.rdp_args[0].new_arg, "/gfx:AVC444:on");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_v095_config_migrates_without_losing_vm() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("winboat-legacy-cfg-{nonce}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("winboat.config.json");

        let legacy_json = r#"{
  "vm": {
    "installed": true,
    "installFolder": "/home/qwerty/Downloads/winboat",
    "diskPath": "/home/qwerty/Downloads/winboat/windows.qcow2",
    "diskFormat": "qcow2",
    "windowsVersion": "11l",
    "windowsLanguage": "English",
    "cpuCores": 8,
    "ramGb": 6,
    "diskSpaceGb": 64,
    "username": "admin",
    "password": "qqqq",
    "sharedFolderEnabled": true,
    "sharedFolderPath": "/home/qwerty/Downloads/GD",
    "useVirtio": true,
    "displayAdapter": "virtio",
    "vncEnabled": true,
    "enableTpm": true,
    "virtioIsoPath": "/var/lib/libvirt/images/virtio-win.iso",
    "installCompleted": true,
    "extraQemuArgs": []
  },
  "gpu": {
    "enabled": false,
    "includeGroupMembers": true,
    "useSupergfxctl": true,
    "autoSwitchToVfio": false,
    "restoreIntegratedOnStop": false,
    "hideKvm": true,
    "hideHypervisorBit": false,
    "injectAcpiBattery": true,
    "disableVirtualDisplayWhenPassthrough": false
  },
  "rdp": {
    "scale": 100,
    "scaleDesktop": 100,
    "smartcardEnabled": false,
    "rdpMonitoringEnabled": false,
    "multiMonitor": "None",
    "rdpArgs": [
      { "newArg": "/audio-mode:1", "isReplacement": false }
    ]
  },
  "passedThroughDevices": [],
  "customApps": [],
  "advancedFeatures": true,
  "disableAnimations": false,
  "appsSortOrder": "name"
}"#;

        fs::write(&path, legacy_json).unwrap();
        let loaded = load_config_from(&path);
        assert!(loaded.vm.installed);
        assert!(loaded.vm.install_completed);
        assert_eq!(
            loaded.vm.disk_path,
            "/home/qwerty/Downloads/winboat/windows.qcow2"
        );
        assert_eq!(loaded.vm.username, "admin");
        assert!(loaded.vm.use_virtio);
        assert!(loaded.vm.shared_folder_enabled);
        assert!(loaded.vm.dynamic_cpu);
        assert!(loaded.vm.dynamic_memory);
        assert!(loaded.vm.dynamic_storage);
        assert_eq!(loaded.vm.disk_bus, DiskBus::Auto);
        assert_eq!(loaded.gpu.mode, GpuMode::Shared);
        assert!(!loaded.gpu.driver_installed);
        assert!(loaded.gpu.attach_drivers_iso);
        assert_eq!(loaded.rdp.rdp_args.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
