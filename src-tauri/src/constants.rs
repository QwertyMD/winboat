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
pub const MIN_DYNAMIC_RAM_GB: u32 = 2;
pub const MIN_DISK_GB: u32 = 32;
pub const DEFAULT_DYNAMIC_DISK_GB: u32 = 256;
pub const DEFAULT_HOST_WINDOW_MIB: u32 = 4096;

pub const USB_VID_BLACKLIST: &[&str] = &["1d6b:"];

pub const SYSTEMD_VM_SCOPE_UNIT: &str = "winboat-vm.scope";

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

pub fn guest_token_path() -> PathBuf {
    winboat_dir().join("guest_token")
}

pub fn winboat_log_path() -> PathBuf {
    winboat_dir().join("winboat.log")
}

pub fn qemu_log_path() -> PathBuf {
    winboat_dir().join("qemu.log")
}

pub fn avgpu_log_path() -> PathBuf {
    winboat_dir().join("avgpu.log")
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

pub fn gpu_runtime_dir() -> PathBuf {
    winboat_dir().join("guesthouse-runtime")
}

pub fn guesthouse_store_dir() -> PathBuf {
    winboat_dir().join("guesthouse-store")
}

pub fn gpupv_project_dir() -> PathBuf {
    winboat_dir().join("gpupv")
}

pub fn gpupv_run_dir() -> PathBuf {
    gpupv_project_dir().join("run")
}

pub fn gpupv_control_dir() -> PathBuf {
    gpupv_project_dir().join("run-control")
}

pub fn gpupv_notes_dir() -> PathBuf {
    gpupv_project_dir().join("run-notes")
}

pub fn gpupv_xdg_data_dir() -> PathBuf {
    gpupv_project_dir().join("xdg-data")
}

pub fn guesthouse_machine_dir() -> PathBuf {
    guesthouse_store_dir().join("machines").join("winboat")
}

pub fn guesthouse_machine_json_path() -> PathBuf {
    guesthouse_machine_dir().join("machine.json")
}

pub fn gpupv_daemon_log_path() -> PathBuf {
    winboat_dir().join("gpupv-daemon.log")
}

pub fn gpupv_daemon_pid_path() -> PathBuf {
    winboat_dir().join("gpupv-daemon.pid")
}

pub fn shader_cache_dir() -> PathBuf {
    winboat_dir().join("shader-cache")
}

pub fn drivers_iso_path() -> PathBuf {
    winboat_dir().join("winboat-drivers.iso")
}

pub fn drivers_iso_root_dir() -> PathBuf {
    winboat_dir().join("drivers_iso_root")
}

pub fn guest_api_url() -> String {
    format!("http://127.0.0.1:{HOST_API_PORT}")
}

pub fn guest_update_url() -> String {
    format!("http://127.0.0.1:{HOST_UPDATE_PORT}")
}
