use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;

use crate::constants::ssdt_battery_path;
use crate::gpu::topology::GpuDevice;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VfioReadiness {
    pub vfio_control_exists: bool,
    pub group_device_path: String,
    pub group_device_exists: bool,
    pub group_device_accessible: bool,
    pub all_group_members_bound_to_vfio: bool,
    pub memlock_limit_bytes: Option<u64>,
    pub memlock_sufficient: bool,
    pub issues: Vec<String>,
    pub setup_commands: Vec<String>,
}

pub fn get_memlock_limit_bytes() -> Option<u64> {
    let mut rlim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    let rc = unsafe { libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut rlim) };
    if rc != 0 {
        return Some(0);
    }
    if rlim.rlim_cur == libc::RLIM_INFINITY {
        None
    } else {
        Some(rlim.rlim_cur as u64)
    }
}

pub fn raise_memlock_to_hard_limit() {
    let mut rlim = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    unsafe {
        if libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut rlim) == 0 && rlim.rlim_cur < rlim.rlim_max {
            rlim.rlim_cur = rlim.rlim_max;
            libc::setrlimit(libc::RLIMIT_MEMLOCK, &rlim);
        }
    }
}

fn has_rw_access(path: &str) -> bool {
    let Ok(c_path) = CString::new(Path::new(path).as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(c_path.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
}

fn is_vfio_group_accessible(path: &str) -> bool {
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(_) => true,
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => has_rw_access(path),
        Err(_) => false,
    }
}

pub fn evaluate_vfio_readiness(gpu: &GpuDevice, vm_ram_gb: u32) -> VfioReadiness {
    let vfio_control_exists = Path::new("/dev/vfio/vfio").exists();
    let group_device_path = if gpu.iommu_group >= 0 {
        format!("/dev/vfio/{}", gpu.iommu_group)
    } else {
        String::new()
    };
    let group_device_exists = !group_device_path.is_empty() && Path::new(&group_device_path).exists();
    let group_device_accessible = group_device_exists && is_vfio_group_accessible(&group_device_path);

    let all_group_members_bound_to_vfio = !gpu.group_members.is_empty()
        && gpu
            .group_members
            .iter()
            .all(|m| m.driver.as_deref() == Some("vfio-pci"));

    let memlock_limit_bytes = get_memlock_limit_bytes();
    let needed_bytes = (vm_ram_gb as u64 + 1) * 1024 * 1024 * 1024;
    let memlock_sufficient = match memlock_limit_bytes {
        None => true,
        Some(limit) => limit >= needed_bytes,
    };

    let mut issues = Vec::new();
    let mut setup_commands = Vec::new();

    if gpu.iommu_group < 0 {
        issues.push("GPU is not assigned to an IOMMU group. Enable VT-d / AMD-Vi in BIOS and intel_iommu=on.".to_string());
    }
    if !gpu.isolated {
        issues.push(format!(
            "IOMMU group {} contains non-GPU devices: {}",
            gpu.iommu_group,
            gpu.group_blockers.join(", ")
        ));
    }
    if !all_group_members_bound_to_vfio {
        let unbound: Vec<String> = gpu
            .group_members
            .iter()
            .filter(|m| m.driver.as_deref() != Some("vfio-pci"))
            .map(|m| format!("{} ({})", m.bdf, m.driver.as_deref().unwrap_or("none")))
            .collect();
        issues.push(format!(
            "Not all GPU group functions are bound to vfio-pci: {}",
            unbound.join(", ")
        ));
        if gpu
            .group_members
            .iter()
            .any(|m| m.driver.as_deref() == Some("snd_hda_intel"))
        {
            setup_commands.push(
                r#"echo 'softdep snd_hda_intel pre: vfio-pci' | sudo tee /etc/modprobe.d/99-winboat-vfio-softdep.conf"#.to_string(),
            );
        }
    }
    if group_device_exists && !group_device_accessible {
        issues.push(format!(
            "Permission denied opening {group_device_path}. Add a udev rule or click Fix Permissions."
        ));
        setup_commands.push(
            r#"echo 'SUBSYSTEM=="vfio", OWNER="root", GROUP="kvm", MODE="0660"' | sudo tee /etc/udev/rules.d/99-winboat-vfio.rules && sudo udevadm control --reload-rules && sudo udevadm trigger"#.to_string(),
        );
    }
    if !memlock_sufficient {
        issues.push(format!(
            "RLIMIT_MEMLOCK is too low for {} GB VM RAM. Increase memlock limit in /etc/security/limits.d/.",
            vm_ram_gb
        ));
        setup_commands.push(
            r#"printf "* soft memlock unlimited\n* hard memlock unlimited\n" | sudo tee /etc/security/limits.d/99-winboat-memlock.conf"#.to_string(),
        );
    }

    VfioReadiness {
        vfio_control_exists,
        group_device_path,
        group_device_exists,
        group_device_accessible,
        all_group_members_bound_to_vfio,
        memlock_limit_bytes,
        memlock_sufficient,
        issues,
        setup_commands,
    }
}

pub fn grant_vfio_device_access(group: i32) -> Result<String, String> {
    if group < 0 {
        return Err("Invalid IOMMU group".to_string());
    }
    let dev = format!("/dev/vfio/{group}");
    if !Path::new(&dev).exists() {
        return Err(format!("{dev} does not exist yet. Switch to VFIO mode first."));
    }
    let status = Command::new("pkexec")
        .args(["chmod", "0666", &dev])
        .status()
        .map_err(|e| format!("Failed to invoke pkexec: {e}"))?;
    if !status.success() {
        return Err("pkexec chmod cancelled or failed".to_string());
    }
    Ok(format!("Granted read/write access on {dev}"))
}

fn encode_pkg_length(payload_len: usize) -> Vec<u8> {
    // Include length of the PkgLength encoding itself
    let total_1 = payload_len + 1;
    if total_1 <= 63 {
        return vec![total_1 as u8];
    }
    let total_2 = payload_len + 2;
    if total_2 <= 4095 {
        return vec![
            0x40 | ((total_2 & 0x0f) as u8),
            ((total_2 >> 4) & 0xff) as u8,
        ];
    }
    let total_3 = payload_len + 3;
    vec![
        0x80 | ((total_3 & 0x0f) as u8),
        ((total_3 >> 4) & 0xff) as u8,
        ((total_3 >> 12) & 0xff) as u8,
    ]
}

fn wrap_aml_op(opcode: &[u8], inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::from(opcode);
    out.extend_from_slice(&encode_pkg_length(inner.len()));
    out.extend_from_slice(inner);
    out
}

fn aml_dword(val: u32) -> Vec<u8> {
    let mut out = vec![0x0c];
    out.extend_from_slice(&val.to_le_bytes());
    out
}

fn aml_byte(val: u8) -> Vec<u8> {
    if val == 0 {
        vec![0x00]
    } else if val == 1 {
        vec![0x01]
    } else {
        vec![0x0a, val]
    }
}

fn aml_string(s: &str) -> Vec<u8> {
    let mut out = vec![0x0d];
    out.extend_from_slice(s.as_bytes());
    out.push(0x00);
    out
}

fn aml_package(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = vec![items.len() as u8];
    for item in items {
        body.extend_from_slice(item);
    }
    wrap_aml_op(&[0x12], &body)
}

/// Generates a minimal ACPI 2.0 SSDT table exposing `_SB.PCI0.BAT0` (`PNP0C0A`)
/// so NVIDIA mobile drivers detect an ACPI battery inside QEMU/OVMF.
pub fn generate_acpi_battery_ssdt() -> Vec<u8> {
    // Name (_HID, 0x0A0CD041) -> EISA ID "PNP0C0A" in compressed little-endian form
    let mut hid = vec![0x08];
    hid.extend_from_slice(b"_HID");
    hid.extend_from_slice(&aml_dword(0x0A0CD041));

    // Name (_UID, Zero)
    let mut uid = vec![0x08];
    uid.extend_from_slice(b"_UID");
    uid.push(0x00);

    // Method (_STA, 0, NotSerialized) { Return (0x0F) }
    let mut sta_body = Vec::from(b"_STA".as_slice());
    sta_body.push(0x00); // 0 args, NotSerialized
    sta_body.push(0xa4); // ReturnOp
    sta_body.extend_from_slice(&aml_byte(0x0f));
    let sta = wrap_aml_op(&[0x14], &sta_body);

    // Method (_BIF, 0, NotSerialized) { Return (Package(13) { ... }) }
    let bif_pkg = aml_package(&[
        aml_byte(1),         // Power Unit: mWh
        aml_dword(50000),    // Design Capacity
        aml_dword(50000),    // Last Full Charge Capacity
        aml_byte(1),         // Battery Technology: Rechargeable
        aml_dword(15400),    // Design Voltage (mV)
        aml_dword(5000),     // Design Capacity of Warning
        aml_dword(1000),     // Design Capacity of Low
        aml_dword(1),        // Battery Capacity Granularity 1
        aml_dword(1),        // Battery Capacity Granularity 2
        aml_string("WBAT0"), // Model Number
        aml_string("0001"),  // Serial Number
        aml_string("LION"),  // Battery Type
        aml_string("WinBoat"),
    ]);
    let mut bif_body = Vec::from(b"_BIF".as_slice());
    bif_body.push(0x00);
    bif_body.push(0xa4);
    bif_body.extend_from_slice(&bif_pkg);
    let bif = wrap_aml_op(&[0x14], &bif_body);

    // Method (_BST, 0, NotSerialized) { Return (Package(4) { 0, 0xFFFFFFFF, 50000, 15400 }) }
    let bst_pkg = aml_package(&[
        aml_byte(0),
        aml_dword(0xFFFF_FFFF),
        aml_dword(50000),
        aml_dword(15400),
    ]);
    let mut bst_body = Vec::from(b"_BST".as_slice());
    bst_body.push(0x00);
    bst_body.push(0xa4);
    bst_body.extend_from_slice(&bst_pkg);
    let bst = wrap_aml_op(&[0x14], &bst_body);

    // Device (BAT0) { ... }
    let mut bat_inner = Vec::from(b"BAT0".as_slice());
    bat_inner.extend_from_slice(&hid);
    bat_inner.extend_from_slice(&uid);
    bat_inner.extend_from_slice(&sta);
    bat_inner.extend_from_slice(&bif);
    bat_inner.extend_from_slice(&bst);
    let bat_dev = wrap_aml_op(&[0x5b, 0x82], &bat_inner); // ExtOpPrefix + DeviceOp

    // Scope (\_SB.PCI0) { Device (BAT0) ... }
    let mut scope_inner = vec![0x5c, 0x2e]; // RootChar '\' + DualNamePrefix '.'
    scope_inner.extend_from_slice(b"_SB_PCI0");
    scope_inner.extend_from_slice(&bat_dev);
    let scope = wrap_aml_op(&[0x10], &scope_inner);

    let total_len = 36 + scope.len();
    let mut table = Vec::with_capacity(total_len);
    table.extend_from_slice(b"SSDT"); // Signature (0..4)
    table.extend_from_slice(&(total_len as u32).to_le_bytes()); // Length (4..8)
    table.push(2); // Revision (8)
    table.push(0); // Checksum placeholder (9)
    table.extend_from_slice(b"WINBT "); // OEM ID (10..16)
    table.extend_from_slice(b"WBATTERY"); // OEM Table ID (16..24)
    table.extend_from_slice(&1_u32.to_le_bytes()); // OEM Revision (24..28)
    table.extend_from_slice(b"INTL"); // Creator ID (28..32)
    table.extend_from_slice(&0x20240101_u32.to_le_bytes()); // Creator Rev (32..36)
    table.extend_from_slice(&scope);

    let sum: u8 = table.iter().fold(0_u8, |acc, &b| acc.wrapping_add(b));
    table[9] = 0_u8.wrapping_sub(sum);
    table
}

pub fn ensure_acpi_battery_ssdt_file() -> Result<String, String> {
    let path = ssdt_battery_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let bytes = generate_acpi_battery_ssdt();
    fs::write(&path, bytes).map_err(|e| format!("Failed to write SSDT AML: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acpi_battery_ssdt_has_valid_header_and_zero_checksum() {
        let aml = generate_acpi_battery_ssdt();
        assert_eq!(&aml[0..4], b"SSDT");
        let len = u32::from_le_bytes(aml[4..8].try_into().unwrap()) as usize;
        assert_eq!(len, aml.len());
        let sum: u8 = aml.iter().fold(0_u8, |acc, &b| acc.wrapping_add(b));
        assert_eq!(sum, 0);
    }

    #[test]
    fn has_rw_access_and_snd_hda_intel_softdep_hint() {
        use crate::gpu::topology::{GpuVendor, PciFunction};
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!("winboat-rw-test-{nonce}"));
        fs::write(&tmp, b"ok").unwrap();
        assert!(has_rw_access(tmp.to_str().unwrap()));
        let _ = fs::remove_file(&tmp);

        let vga = PciFunction {
            bdf: "0000:01:00.0".to_string(),
            pci_class: "030000".to_string(),
            vendor_id: "10de".to_string(),
            device_id: "28e0".to_string(),
            subsystem_vendor: "17aa".to_string(),
            subsystem_device: "3d06".to_string(),
            driver: Some("vfio-pci".to_string()),
            iommu_group: 13,
            name: "RTX 4060 Mobile".to_string(),
            is_vga: true,
            is_audio: false,
        };
        let audio = PciFunction {
            bdf: "0000:01:00.1".to_string(),
            pci_class: "040300".to_string(),
            vendor_id: "10de".to_string(),
            device_id: "22be".to_string(),
            subsystem_vendor: "17aa".to_string(),
            subsystem_device: "3d06".to_string(),
            driver: Some("snd_hda_intel".to_string()),
            iommu_group: 13,
            name: "AD107 Audio".to_string(),
            is_vga: false,
            is_audio: true,
        };
        let gpu = GpuDevice {
            primary: vga.clone(),
            vendor: GpuVendor::Nvidia,
            name: vga.name.clone(),
            iommu_group: 13,
            isolated: true,
            is_boot_vga: false,
            is_mobile_nvidia: true,
            group_members: vec![vga, audio],
            group_blockers: vec![],
        };
        let readiness = evaluate_vfio_readiness(&gpu, 8);
        assert!(!readiness.all_group_members_bound_to_vfio);
        assert!(readiness
            .setup_commands
            .iter()
            .any(|c| c.contains("softdep snd_hda_intel pre: vfio-pci")));
    }
}
