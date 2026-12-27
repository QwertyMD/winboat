use std::fs;
use std::os::unix::fs::MetadataExt;
use std::process::Command;

use crate::config::{DiskBus, VmConfig};

const BYTES_PER_GB: u64 = 1024 * 1024 * 1024;

/// What a disk image itself says, which the config can be behind on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskImageInfo {
    pub virtual_bytes: u64,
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

/// Asks `qemu-img` about an image. It also works while QEMU has the image open.
pub fn read_disk_image_info(disk_path: &str) -> Result<DiskImageInfo, String> {
    let out = Command::new("qemu-img")
        .args(["info", "--force-share", "--output=json", disk_path])
        .output()
        .map_err(|e| format!("Failed invoking qemu-img info: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "qemu-img info failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_disk_image_info(&out.stdout)
}

fn parse_disk_image_info(json: &[u8]) -> Result<DiskImageInfo, String> {
    let val: serde_json::Value =
        serde_json::from_slice(json).map_err(|e| format!("Unreadable qemu-img info: {e}"))?;
    match (val["virtual-size"].as_u64(), val["format"].as_str()) {
        (Some(virtual_bytes), Some(format)) if virtual_bytes > 0 => Ok(DiskImageInfo {
            virtual_bytes,
            format: format.to_string(),
        }),
        _ => Err("qemu-img info names no size or format".to_string()),
    }
}

/// The image's size in the config's whole gigabytes, rounded up so that it never reads as smaller.
pub fn bytes_to_gb_ceil(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(BYTES_PER_GB)).unwrap_or(u32::MAX)
}

/// The least the partition can lag behind the disk before Windows is taken not to have grown it. The
/// EFI, reserved and recovery partitions fit in this.
const UNCLAIMED_DISK_MB: u64 = 8 * 1024;
const AUTO_GROW_AT_PERCENT: f64 = 90.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoGrow {
    Nothing,
    /// The disk already has room that C: doesn't use, so only the partition has to grow.
    ExtendPartition,
    GrowDisk,
}

/// What a filling C: needs. The disk is only grown once Windows has taken the last growth, or each
/// look at a guest that can't extend C: would add to it without end.
pub fn plan_auto_grow(partition_total_mb: u64, used_percent: f64, disk_virtual_mb: u64) -> AutoGrow {
    if partition_total_mb == 0 || used_percent < AUTO_GROW_AT_PERCENT {
        AutoGrow::Nothing
    } else if disk_virtual_mb > partition_total_mb + UNCLAIMED_DISK_MB {
        AutoGrow::ExtendPartition
    } else {
        AutoGrow::GrowDisk
    }
}

pub fn expand_disk_offline(disk_path: &str, format: &str, new_size_gb: u32) -> Result<(), String> {
    let out = Command::new("qemu-img")
        .args(["resize", "-f", format, disk_path, &format!("{new_size_gb}G")])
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

    #[test]
    fn reads_image_size_and_format() {
        let info = parse_disk_image_info(br#"{"virtual-size": 68719476736, "format": "raw"}"#).unwrap();
        assert_eq!(bytes_to_gb_ceil(info.virtual_bytes), 64);
        assert_eq!(info.format, "raw");
        assert!(parse_disk_image_info(br#"{"format": "raw"}"#).is_err());
        assert_eq!(bytes_to_gb_ceil(64 * BYTES_PER_GB + 1), 65);
    }

    #[test]
    fn auto_grow_waits_for_windows_to_take_the_last_growth() {
        let disk = 64 * 1024;
        assert_eq!(plan_auto_grow(disk - 500, 89.0, disk), AutoGrow::Nothing);
        assert_eq!(plan_auto_grow(0, 100.0, disk), AutoGrow::Nothing);
        assert_eq!(plan_auto_grow(disk - 500, 95.0, disk), AutoGrow::GrowDisk);
        assert_eq!(plan_auto_grow(disk - 500, 95.0, disk * 2), AutoGrow::ExtendPartition);
    }

    #[test]
    fn offline_expand_keeps_the_images_format() {
        if !crate::specs::command_exists("qemu-img") {
            return;
        }
        for format in ["raw", "qcow2"] {
            let path = std::env::temp_dir().join(format!("winboat-{}.{format}", uuid::Uuid::new_v4()));
            let disk = path.to_str().unwrap();
            let made = Command::new("qemu-img")
                .args(["create", "-q", "-f", format, disk, "1G"])
                .status()
                .unwrap();
            assert!(made.success());
            expand_disk_offline(disk, format, 2).unwrap();
            let info = read_disk_image_info(disk).unwrap();
            assert_eq!(bytes_to_gb_ceil(info.virtual_bytes), 2);
            assert_eq!(info.format, format);
            // A size below the image's is refused, so nothing is ever cut off
            assert!(expand_disk_offline(disk, format, 1).is_err());
            let _ = fs::remove_file(&path);
        }
    }
}
