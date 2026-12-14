use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Intel,
    Amd,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PciFunction {
    pub bdf: String,
    pub pci_class: String,
    pub vendor_id: String,
    pub device_id: String,
    pub subsystem_vendor: String,
    pub subsystem_device: String,
    pub driver: Option<String>,
    pub iommu_group: i32,
    pub name: String,
    pub is_vga: bool,
    pub is_audio: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GpuDevice {
    pub primary: PciFunction,
    pub vendor: GpuVendor,
    pub name: String,
    pub iommu_group: i32,
    pub isolated: bool,
    pub is_boot_vga: bool,
    pub is_mobile_nvidia: bool,
    pub group_members: Vec<PciFunction>,
    pub group_blockers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GpuTopology {
    pub iommu_enabled: bool,
    pub iommu_group_count: usize,
    pub is_laptop_chassis: bool,
    pub gpus: Vec<GpuDevice>,
}

pub fn normalize_bdf(bdf: &str) -> String {
    let trimmed = bdf.trim().to_ascii_lowercase();
    if trimmed.len() >= 12 && trimmed.as_bytes().get(4) == Some(&b':') {
        trimmed
    } else {
        format!("0000:{trimmed}")
    }
}

fn read_hex_attr(dev_dir: &Path, attr: &str) -> String {
    fs::read_to_string(dev_dir.join(attr))
        .ok()
        .map(|s| s.trim().trim_start_matches("0x").to_ascii_lowercase())
        .unwrap_or_default()
}

fn read_driver_name(dev_dir: &Path) -> Option<String> {
    let link = fs::read_link(dev_dir.join("driver")).ok()?;
    link.file_name()
        .map(|n| n.to_string_lossy().to_string())
}

fn read_iommu_group(dev_dir: &Path) -> i32 {
    let Ok(link) = fs::read_link(dev_dir.join("iommu_group")) else {
        return -1;
    };
    link.file_name()
        .and_then(|n| n.to_string_lossy().parse::<i32>().ok())
        .unwrap_or(-1)
}

fn is_pci_bridge(pci_class: &str) -> bool {
    pci_class.starts_with("0604") || pci_class.starts_with("0600")
}

fn is_display_class(pci_class: &str) -> bool {
    pci_class.starts_with("0300") || pci_class.starts_with("0302") || pci_class.starts_with("0380")
}

fn is_audio_class(pci_class: &str) -> bool {
    pci_class.starts_with("0403")
}

fn classify_vendor(vendor_id: &str) -> GpuVendor {
    match vendor_id {
        "10de" => GpuVendor::Nvidia,
        "8086" => GpuVendor::Intel,
        "1002" => GpuVendor::Amd,
        _ => GpuVendor::Other,
    }
}

fn detect_laptop_chassis(sysfs_root: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(sysfs_root.join("class/dmi/id/chassis_type")) else {
        return false;
    };
    let Ok(code) = raw.trim().parse::<u32>() else {
        return false;
    };
    matches!(code, 8 | 9 | 10 | 11 | 14 | 31 | 32)
}

fn query_lspci_names() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(out) = Command::new("lspci").args(["-D", "-nn"]).output() else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some((bdf, rest)) = line.split_once(' ') {
            let clean = rest
                .split_once(':')
                .map(|(_, desc)| desc.trim())
                .unwrap_or(rest.trim());
            map.insert(bdf.trim().to_ascii_lowercase(), clean.to_string());
        }
    }
    map
}

fn slot_prefix(bdf: &str) -> &str {
    bdf.rsplit_once('.').map(|(prefix, _)| prefix).unwrap_or(bdf)
}

pub fn scan_gpu_topology() -> GpuTopology {
    scan_gpu_topology_from(Path::new("/sys"), true)
}

pub fn scan_gpu_topology_from(sysfs_root: &Path, use_lspci: bool) -> GpuTopology {
    let iommu_groups_dir = sysfs_root.join("kernel/iommu_groups");
    let iommu_group_count = fs::read_dir(&iommu_groups_dir)
        .map(|it| it.flatten().count())
        .unwrap_or(0);
    let iommu_enabled = iommu_group_count > 0;
    let is_laptop_chassis = detect_laptop_chassis(sysfs_root);
    let lspci_names = if use_lspci {
        query_lspci_names()
    } else {
        BTreeMap::new()
    };

    let mut all_funcs: Vec<PciFunction> = Vec::new();
    let mut boot_vga_bdfs = BTreeMap::<String, bool>::new();

    let pci_dir = sysfs_root.join("bus/pci/devices");
    if let Ok(entries) = fs::read_dir(pci_dir) {
        for entry in entries.flatten() {
            let bdf = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let path = entry.path();
            let pci_class = read_hex_attr(&path, "class");
            let vendor_id = read_hex_attr(&path, "vendor");
            let device_id = read_hex_attr(&path, "device");
            let subsystem_vendor = read_hex_attr(&path, "subsystem_vendor");
            let subsystem_device = read_hex_attr(&path, "subsystem_device");
            let driver = read_driver_name(&path);
            let iommu_group = read_iommu_group(&path);
            let is_boot_vga = fs::read_to_string(path.join("boot_vga"))
                .ok()
                .map(|s| s.trim() == "1")
                .unwrap_or(false);
            boot_vga_bdfs.insert(bdf.clone(), is_boot_vga);

            let fallback_name = format!("PCI {vendor_id}:{device_id}");
            let name = lspci_names.get(&bdf).cloned().unwrap_or(fallback_name);

            all_funcs.push(PciFunction {
                bdf,
                is_vga: is_display_class(&pci_class),
                is_audio: is_audio_class(&pci_class),
                pci_class,
                vendor_id,
                device_id,
                subsystem_vendor,
                subsystem_device,
                driver,
                iommu_group,
                name,
            });
        }
    }

    all_funcs.sort_by(|a, b| a.bdf.cmp(&b.bdf));

    let mut gpus = Vec::new();
    for primary in all_funcs.iter().filter(|f| f.is_vga) {
        let group_id = primary.iommu_group;
        let primary_slot = slot_prefix(&primary.bdf);

        let mut group_members = Vec::new();
        let mut group_blockers = Vec::new();

        if group_id >= 0 {
            for peer in all_funcs.iter().filter(|f| f.iommu_group == group_id) {
                if is_pci_bridge(&peer.pci_class) {
                    continue;
                }
                if slot_prefix(&peer.bdf) == primary_slot {
                    group_members.push(peer.clone());
                } else {
                    group_blockers.push(format!("{} ({})", peer.bdf, peer.name));
                    group_members.push(peer.clone());
                }
            }
        } else {
            group_members.push(primary.clone());
        }

        let vendor = classify_vendor(&primary.vendor_id);
        let isolated = group_id >= 0 && group_blockers.is_empty();
        let is_boot_vga = *boot_vga_bdfs.get(&primary.bdf).unwrap_or(&false);
        let name_lower = primary.name.to_ascii_lowercase();
        let is_mobile_nvidia = vendor == GpuVendor::Nvidia
            && (is_laptop_chassis
                || name_lower.contains("mobile")
                || name_lower.contains("max-q")
                || name_lower.contains("laptop"));

        gpus.push(GpuDevice {
            primary: primary.clone(),
            vendor,
            name: primary.name.clone(),
            iommu_group: group_id,
            isolated,
            is_boot_vga,
            is_mobile_nvidia,
            group_members,
            group_blockers,
        });
    }

    gpus.sort_by_key(|g| {
        let nvidia_rank = if g.vendor == GpuVendor::Nvidia { 0 } else { 1 };
        let boot_rank = if g.is_boot_vga { 1 } else { 0 };
        (nvidia_rank, boot_rank, g.primary.bdf.clone())
    });

    GpuTopology {
        iommu_enabled,
        iommu_group_count,
        is_laptop_chassis,
        gpus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn synthetic_topology_detects_isolated_nvidia_pair() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("winboat-topo-{nonce}"));
        let pci = root.join("bus/pci/devices");
        let grp13 = root.join("kernel/iommu_groups/13");
        let grp0 = root.join("kernel/iommu_groups/0");
        fs::create_dir_all(&grp13).unwrap();
        fs::create_dir_all(&grp0).unwrap();
        fs::create_dir_all(root.join("class/dmi/id")).unwrap();
        fs::write(root.join("class/dmi/id/chassis_type"), "10\n").unwrap();

        let mkdev = |bdf: &str, cls: &str, vid: &str, did: &str, drv: &str, grp: &Path| {
            let d = pci.join(bdf);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("class"), format!("0x{cls}\n")).unwrap();
            fs::write(d.join("vendor"), format!("0x{vid}\n")).unwrap();
            fs::write(d.join("device"), format!("0x{did}\n")).unwrap();
            fs::write(d.join("subsystem_vendor"), "0x17aa\n").unwrap();
            fs::write(d.join("subsystem_device"), "0x3d06\n").unwrap();
            symlink(grp, d.join("iommu_group")).unwrap();
            symlink(format!("/sys/bus/pci/drivers/{drv}"), d.join("driver")).unwrap();
        };

        mkdev("0000:00:02.0", "030000", "8086", "a788", "i915", &grp0);
        mkdev("0000:01:00.0", "030000", "10de", "28e0", "nvidia", &grp13);
        mkdev(
            "0000:01:00.1",
            "040300",
            "10de",
            "22be",
            "snd_hda_intel",
            &grp13,
        );

        let topo = scan_gpu_topology_from(&root, false);
        assert!(topo.iommu_enabled);
        assert!(topo.is_laptop_chassis);
        assert_eq!(topo.gpus.len(), 2);
        let nv = &topo.gpus[0];
        assert_eq!(nv.vendor, GpuVendor::Nvidia);
        assert_eq!(nv.iommu_group, 13);
        assert!(nv.isolated);
        assert!(nv.is_mobile_nvidia);
        assert_eq!(nv.group_members.len(), 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn real_host_sysfs_scan_succeeds() {
        let topo = scan_gpu_topology();
        if Path::new("/sys/kernel/iommu_groups/13").exists() {
            assert!(topo.iommu_enabled);
            if let Some(nv) = topo.gpus.iter().find(|g| g.vendor == GpuVendor::Nvidia) {
                assert_eq!(nv.iommu_group, 13);
                assert!(nv.isolated);
                assert!(nv.group_members.len() >= 2);
            }
        }
    }
}
