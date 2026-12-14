use std::path::PathBuf;

pub const GUEST_API_PORT: u16 = 7148;
pub const GUEST_UPDATE_PORT: u16 = 7150;
pub const GUEST_RDP_PORT: u16 = 3389;

pub const HOST_API_PORT: u16 = 47271;
pub const HOST_RDP_PORT: u16 = 47273;
pub const HOST_UPDATE_PORT: u16 = 47274;
pub const HOST_VNC_DISPLAY: u16 = 0;
pub const HOST_VNC_PORT: u16 = 5900;

pub const MIN_HOST_RAM_GB: u32 = 4;
pub const MIN_VM_RAM_GB: u32 = 2;
pub const RECOMMENDED_VM_RAM_GB: u32 = 4;
pub const MIN_DISK_GB: u32 = 32;

pub const USB_VID_BLACKLIST: &[&str] = &["1d6b:"];

pub fn winboat_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("winboat-app");
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".local")
        .join("share")
        .join("winboat-app")
}

pub fn config_path() -> PathBuf {
    winboat_dir().join("winboat.config.json")
}

pub fn app_usage_path() -> PathBuf {
    winboat_dir().join("appUsage.json")
}

pub fn guest_token_path() -> PathBuf {
    winboat_dir().join("guest_token")
}

pub fn winboat_log_path() -> PathBuf {
    winboat_dir().join("winboat.log")
}

pub fn qemu_log_path() -> PathBuf {
    winboat_dir().join("qemu.log")
}

pub fn qmp_sock_path() -> PathBuf {
    winboat_dir().join("qmp.sock")
}

pub fn qemu_pid_path() -> PathBuf {
    winboat_dir().join("qemu.pid")
}

pub fn swtpm_pid_path() -> PathBuf {
    winboat_dir().join("swtpm.pid")
}

pub fn lock_path() -> PathBuf {
    winboat_dir().join("winboat.lock")
}

pub fn oem_dir() -> PathBuf {
    winboat_dir().join("oem")
}

pub fn oem_iso_path() -> PathBuf {
    winboat_dir().join("oem.iso")
}

pub fn ssdt_battery_path() -> PathBuf {
    winboat_dir().join("ssdt-battery.aml")
}

pub fn guest_api_url() -> String {
    format!("http://127.0.0.1:{HOST_API_PORT}")
}

pub fn guest_update_url() -> String {
    format!("http://127.0.0.1:{HOST_UPDATE_PORT}")
}
