use serde::Serialize;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

use crate::config::{DiskBus, VmConfig};

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiskHostUsage {
    pub host_actual_mb: u64,
    pub virtual_ceiling_mb: u64,
    pub format: String,
}

pub fn resolve_disk_bus(vm: &VmConfig) -> DiskBus {
    match vm.disk_bus {
        DiskBus::Auto => {
            if vm.install_completed {
                if vm.use_virtio {
                    DiskBus::VirtioBlk
                } else {
                    DiskBus::Ahci
                }
            } else {
                DiskBus::Nvme
            }
        }
        explicit => explicit,
    }
}

pub fn inspect_disk_actual_mb(disk_path: &str) -> u64 {
    if disk_path.trim().is_empty() {
        return 0;
    }
    let Ok(meta) = fs::metadata(disk_path) else {
        return 0;
    };
    (meta.blocks().saturating_mul(512)) / (1024 * 1024)
}

pub fn inspect_disk_usage(disk_path: &str) -> DiskHostUsage {
    if disk_path.trim().is_empty() || !Path::new(disk_path).exists() {
        return DiskHostUsage::default();
    }
    let host_actual_mb = inspect_disk_actual_mb(disk_path);
    let (virtual_ceiling_mb, format) = Command::new("qemu-img")
        .args(["info", "--output=json", disk_path])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .map(|val| {
            let vbytes = val
                .get("virtual-size")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let fmt = val
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("qcow2")
                .to_string();
            (vbytes / (1024 * 1024), fmt)
        })
        .unwrap_or((0, "qcow2".to_string()));

    DiskHostUsage {
        host_actual_mb,
        virtual_ceiling_mb,
        format,
    }
}

pub fn expand_disk_offline(disk_path: &str, new_size_gb: u32) -> Result<(), String> {
    let out = Command::new("qemu-img")
        .args([
            "resize",
            "-f",
            "qcow2",
            disk_path,
            &format!("{new_size_gb}G"),
        ])
        .output()
        .map_err(|e| format!("Failed invoking qemu-img resize: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "qemu-img resize failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn resolves_disk_bus_safely_for_existing_and_fresh_vms() {
        let mut vm = VmConfig::default();
        vm.disk_bus = DiskBus::Auto;
        vm.install_completed = false;
        assert_eq!(resolve_disk_bus(&vm), DiskBus::Nvme);

        vm.install_completed = true;
        vm.use_virtio = true;
        assert_eq!(resolve_disk_bus(&vm), DiskBus::VirtioBlk);

        vm.use_virtio = false;
        assert_eq!(resolve_disk_bus(&vm), DiskBus::Ahci);

        vm.disk_bus = DiskBus::Nvme;
        assert_eq!(resolve_disk_bus(&vm), DiskBus::Nvme);
    }

    #[test]
    fn inspects_actual_allocated_size_on_sparse_file() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("winboat-sparse-{nonce}.img"));
        let f = fs::File::create(&path).unwrap();
        f.set_len(128 * 1024 * 1024).unwrap();
        drop(f);
        let actual_mb = inspect_disk_actual_mb(path.to_str().unwrap());
        assert_eq!(actual_mb, 0);
        let _ = fs::remove_file(&path);
    }
}
