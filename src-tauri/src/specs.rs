use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;

use crate::rdp::find_freerdp;
use crate::resources::cpu::{detect_logical_cpus, systemd_user_scope_available};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostSpecs {
    pub cpu_cores: u32,
    pub logical_cpus: u32,
    pub ram_gb: f64,
    pub available_ram_gb: f64,
    pub kvm_enabled: bool,
    pub qemu_installed: bool,
    pub qemu_version: Option<String>,
    pub qemu_img_installed: bool,
    pub ovmf_code_path: Option<String>,
    pub ovmf_vars_path: Option<String>,
    pub swtpm_installed: bool,
    pub smbd_installed: bool,
    pub free_rdp3_installed: bool,
    pub free_rdp_command: Option<String>,
    pub vulkaninfo_installed: bool,
    pub systemd_scope_available: bool,
    pub virtio_iso_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub total_gb: f64,
    pub available_gb: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceInfo {
    pub free_gb: u64,
    pub total_gb: u64,
}

pub fn get_memory_info() -> MemoryInfo {
    let Ok(meminfo) = fs::read_to_string("/proc/meminfo") else {
        return MemoryInfo {
            total_gb: 0.0,
            available_gb: 0.0,
        };
    };
    let mut total_kb = 0_u64;
    let mut avail_kb = 0_u64;
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    let to_gb = |kb: u64| ((kb as f64 / 1024.0 / 1024.0) * 100.0).round() / 100.0;
    MemoryInfo {
        total_gb: to_gb(total_kb),
        available_gb: to_gb(avail_kb),
    }
}

pub fn detect_physical_cores() -> u32 {
    let mut pairs = BTreeSet::new();
    if let Ok(entries) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !name_str.starts_with("cpu") || !name_str[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let topo = entry.path().join("topology");
            let pkg = fs::read_to_string(topo.join("physical_package_id"))
                .ok()
                .unwrap_or_default()
                .trim()
                .to_string();
            let core = fs::read_to_string(topo.join("core_id"))
                .ok()
                .unwrap_or_default()
                .trim()
                .to_string();
            if !core.is_empty() {
                pairs.insert((pkg, core));
            }
        }
    }
    if !pairs.is_empty() {
        return pairs.len() as u32;
    }
    detect_logical_cpus().max(2)
}

pub fn detect_kvm_enabled() -> bool {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let has_virt_ext = cpuinfo.contains("vmx") || cpuinfo.contains("svm");
    let kvm_path = Path::new("/dev/kvm");
    if !has_virt_ext || !kvm_path.exists() {
        return false;
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(kvm_path)
        .is_ok()
}

pub fn find_non_secboot_ovmf_paths() -> (Option<String>, Option<String>) {
    let candidates: &[(&str, &str)] = &[
        (
            "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
            "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
        ),
        (
            "/usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd",
            "/usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd",
        ),
        (
            "/usr/share/edk2/x64/OVMF_CODE.fd",
            "/usr/share/edk2/x64/OVMF_VARS.fd",
        ),
        (
            "/usr/share/edk2-ovmf/x64/OVMF_CODE.fd",
            "/usr/share/edk2-ovmf/x64/OVMF_VARS.fd",
        ),
        (
            "/usr/share/OVMF/OVMF_CODE_4M.fd",
            "/usr/share/OVMF/OVMF_VARS_4M.fd",
        ),
        (
            "/usr/share/OVMF/OVMF_CODE.fd",
            "/usr/share/OVMF/OVMF_VARS.fd",
        ),
        (
            "/usr/share/edk2/ovmf/OVMF_CODE.fd",
            "/usr/share/edk2/ovmf/OVMF_VARS.fd",
        ),
        (
            "/run/libvirt/nix-ovmf/OVMF_CODE.fd",
            "/run/libvirt/nix-ovmf/OVMF_VARS.fd",
        ),
    ];

    for (code, vars) in candidates {
        if Path::new(code).exists() && Path::new(vars).exists() {
            return (Some((*code).to_string()), Some((*vars).to_string()));
        }
    }
    (None, None)
}

pub fn find_ovmf_paths() -> (Option<String>, Option<String>) {
    let non_sec = find_non_secboot_ovmf_paths();
    if non_sec.0.is_some() {
        return non_sec;
    }
    let fallback: &[(&str, &str)] = &[
        (
            "/usr/share/edk2/x64/OVMF_CODE.secboot.4m.fd",
            "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
        ),
        (
            "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd",
            "/usr/share/OVMF/OVMF_VARS_4M.fd",
        ),
    ];
    for (code, vars) in fallback {
        if Path::new(code).exists() && Path::new(vars).exists() {
            return (Some((*code).to_string()), Some((*vars).to_string()));
        }
    }
    (None, None)
}

pub fn find_virtio_iso_path() -> Option<String> {
    let candidates = [
        "/var/lib/libvirt/images/virtio-win.iso",
        "/usr/share/virtio/virtio-win.iso",
        "/usr/share/virtio-win/virtio-win.iso",
    ];
    candidates
        .iter()
        .find(|p| Path::new(p).is_file())
        .map(|p| (*p).to_string())
}

pub fn command_exists(bin: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(bin);
            if full.is_file() {
                return true;
            }
        }
    }
    false
}

pub fn get_qemu_version() -> Option<String> {
    let out = Command::new("qemu-system-x86_64")
        .arg("--version")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().next().map(|l| l.trim().to_string())
}

pub fn get_host_specs() -> HostSpecs {
    let mem = get_memory_info();
    let (ovmf_code_path, ovmf_vars_path) = find_ovmf_paths();
    let qemu_version = get_qemu_version();
    let freerdp = find_freerdp();

    HostSpecs {
        cpu_cores: detect_physical_cores(),
        logical_cpus: detect_logical_cpus(),
        ram_gb: mem.total_gb,
        available_ram_gb: mem.available_gb,
        kvm_enabled: detect_kvm_enabled(),
        qemu_installed: qemu_version.is_some(),
        qemu_version,
        qemu_img_installed: command_exists("qemu-img"),
        ovmf_code_path,
        ovmf_vars_path,
        swtpm_installed: command_exists("swtpm"),
        smbd_installed: command_exists("smbd"),
        free_rdp3_installed: freerdp.is_some(),
        free_rdp_command: freerdp.map(|f| f.display()),
        vulkaninfo_installed: command_exists("vulkaninfo"),
        systemd_scope_available: systemd_user_scope_available(),
        virtio_iso_path: find_virtio_iso_path(),
    }
}

pub fn get_disk_space_gb(path: &str) -> Result<DiskSpaceInfo, String> {
    let mut target = Path::new(path);
    while !target.exists() {
        target = target
            .parent()
            .ok_or_else(|| format!("Path has no existing parent: {path}"))?;
    }
    let c_path = CString::new(target.as_os_str().as_bytes())
        .map_err(|_| "Invalid path containing NUL byte".to_string())?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(format!(
            "statvfs failed for {}: {}",
            target.display(),
            std::io::Error::last_os_error()
        ));
    }
    let bsize = if stat.f_frsize > 0 {
        stat.f_frsize as u128
    } else {
        stat.f_bsize as u128
    };
    let free_bytes = (stat.f_bavail as u128).saturating_mul(bsize);
    let total_bytes = (stat.f_blocks as u128).saturating_mul(bsize);
    let gb = 1024_u128 * 1024 * 1024;
    Ok(DiskSpaceInfo {
        free_gb: (free_bytes / gb) as u64,
        total_gb: (total_bytes / gb) as u64,
    })
}

pub fn is_path_writable(path: &str) -> bool {
    let mut target = Path::new(path);
    while !target.exists() {
        let Some(p) = target.parent() else {
            return false;
        };
        target = p;
    }
    let Ok(c_path) = CString::new(target.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_mem_and_disk_space_work() {
        let mem = get_memory_info();
        assert!(mem.total_gb > 0.0);
        let disk = get_disk_space_gb("/tmp").unwrap();
        assert!(disk.total_gb > 0);
        assert!(is_path_writable("/tmp"));
    }
}
