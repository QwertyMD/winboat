use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use crate::resources::memory::read_host_memory_mib;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuDeviceType {
    Discrete,
    Integrated,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostGpu {
    pub name: String,
    pub vendor: GpuVendor,
    pub vendor_id_hex: String,
    pub device_id_hex: String,
    pub device_type: GpuDeviceType,
    pub vulkan_uuid: Option<String>,
    pub driver_name: Option<String>,
    pub driver_info: Option<String>,
    pub vram_mib: u64,
    pub pci_bdf: Option<String>,
}

fn classify_vendor(vendor_hex: &str) -> GpuVendor {
    match vendor_hex.to_ascii_lowercase().as_str() {
        "10de" => GpuVendor::Nvidia,
        "1002" => GpuVendor::Amd,
        "8086" => GpuVendor::Intel,
        _ => GpuVendor::Other,
    }
}

fn strip_hex(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X")
        .to_ascii_lowercase()
}

fn parse_device_type(raw: &str) -> Option<GpuDeviceType> {
    let trimmed = raw.trim();
    if trimmed.contains("CPU") {
        return None;
    }
    if trimmed.contains("DISCRETE_GPU") {
        Some(GpuDeviceType::Discrete)
    } else if trimmed.contains("INTEGRATED_GPU") {
        Some(GpuDeviceType::Integrated)
    } else {
        Some(GpuDeviceType::Other)
    }
}

pub fn parse_vulkaninfo_summary(output: &str) -> Vec<HostGpu> {
    let mut gpus = Vec::new();
    let mut in_devices = false;

    let mut cur_name: Option<String> = None;
    let mut cur_vid: Option<String> = None;
    let mut cur_did: Option<String> = None;
    let mut cur_type: Option<Option<GpuDeviceType>> = None;
    let mut cur_uuid: Option<String> = None;
    let mut cur_drv_name: Option<String> = None;
    let mut cur_drv_info: Option<String> = None;

    let flush = |gpus: &mut Vec<HostGpu>,
                 cur_name: &mut Option<String>,
                 cur_vid: &mut Option<String>,
                 cur_did: &mut Option<String>,
                 cur_type: &mut Option<Option<GpuDeviceType>>,
                 cur_uuid: &mut Option<String>,
                 cur_drv_name: &mut Option<String>,
                 cur_drv_info: &mut Option<String>| {
        if let (Some(name), Some(vid), Some(did)) =
            (cur_name.take(), cur_vid.take(), cur_did.take())
        {
            let dtype = cur_type.take().unwrap_or(Some(GpuDeviceType::Other));
            if let Some(device_type) = dtype {
                let vendor_id_hex = format!("{:0>4}", strip_hex(&vid));
                let device_id_hex = format!("{:0>4}", strip_hex(&did));
                let vendor = classify_vendor(&vendor_id_hex);
                gpus.push(HostGpu {
                    name,
                    vendor,
                    vendor_id_hex,
                    device_id_hex,
                    device_type,
                    vulkan_uuid: cur_uuid.take(),
                    driver_name: cur_drv_name.take(),
                    driver_info: cur_drv_info.take(),
                    vram_mib: 0,
                    pci_bdf: None,
                });
            }
        }
        *cur_name = None;
        *cur_vid = None;
        *cur_did = None;
        *cur_type = None;
        *cur_uuid = None;
        *cur_drv_name = None;
        *cur_drv_info = None;
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed == "Devices:" {
            in_devices = true;
            continue;
        }
        if !in_devices {
            continue;
        }
        if trimmed.starts_with("GPU") && trimmed.ends_with(':') {
            flush(
                &mut gpus,
                &mut cur_name,
                &mut cur_vid,
                &mut cur_did,
                &mut cur_type,
                &mut cur_uuid,
                &mut cur_drv_name,
                &mut cur_drv_info,
            );
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            let k = key.trim();
            let v = val.trim();
            match k {
                "vendorID" => cur_vid = Some(v.to_string()),
                "deviceID" => cur_did = Some(v.to_string()),
                "deviceType" => cur_type = Some(parse_device_type(v)),
                "deviceName" => cur_name = Some(v.to_string()),
                "driverName" => cur_drv_name = Some(v.to_string()),
                "driverInfo" => cur_drv_info = Some(v.to_string()),
                "deviceUUID" => cur_uuid = Some(v.to_ascii_lowercase()),
                _ => {}
            }
        }
    }
    flush(
        &mut gpus,
        &mut cur_name,
        &mut cur_vid,
        &mut cur_did,
        &mut cur_type,
        &mut cur_uuid,
        &mut cur_drv_name,
        &mut cur_drv_info,
    );

    gpus
}

fn query_nvidia_vram_map() -> Vec<(String, u64)> {
    let Ok(out) = Command::new("nvidia-smi")
        .args([
            "--query-gpu=pci.bus_id,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut res = Vec::new();
    for line in text.lines() {
        if let Some((bdf, mem)) = line.split_once(',') {
            let norm_bdf = bdf
                .trim()
                .trim_start_matches("0000")
                .to_ascii_lowercase();
            let clean_bdf = if norm_bdf.starts_with(':') {
                format!("0000{norm_bdf}")
            } else {
                bdf.trim().to_ascii_lowercase()
            };
            if let Ok(mib) = mem.trim().parse::<u64>() {
                res.push((clean_bdf, mib));
            }
        }
    }
    res
}

fn query_sysfs_pci_vram_by_id() -> BTreeMap<(String, String), (Option<String>, u64)> {
    let mut map = BTreeMap::new();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let bdf = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let cls = fs::read_to_string(p.join("class"))
            .ok()
            .map(|s| strip_hex(&s))
            .unwrap_or_default();
        if !cls.starts_with("0300") && !cls.starts_with("0302") && !cls.starts_with("0380") {
            continue;
        }
        let vid = fs::read_to_string(p.join("vendor"))
            .ok()
            .map(|s| format!("{:0>4}", strip_hex(&s)))
            .unwrap_or_default();
        let did = fs::read_to_string(p.join("device"))
            .ok()
            .map(|s| format!("{:0>4}", strip_hex(&s)))
            .unwrap_or_default();
        let vram_mib = fs::read_to_string(p.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|b| b / (1024 * 1024))
            .unwrap_or(0);
        if !vid.is_empty() && !did.is_empty() {
            map.insert((vid, did), (Some(bdf), vram_mib));
        }
    }
    map
}

fn fallback_sysfs_gpus() -> Vec<HostGpu> {
    let mut lspci_names = BTreeMap::new();
    if let Ok(out) = Command::new("lspci").args(["-D", "-nn"]).output() {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some((bdf, rest)) = line.split_once(' ') {
                    let clean = rest
                        .split_once(':')
                        .map(|(_, d)| d.trim())
                        .unwrap_or(rest.trim());
                    lspci_names.insert(bdf.trim().to_ascii_lowercase(), clean.to_string());
                }
            }
        }
    }

    let mut gpus = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
        return gpus;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let bdf = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let cls = fs::read_to_string(p.join("class"))
            .ok()
            .map(|s| strip_hex(&s))
            .unwrap_or_default();
        if !cls.starts_with("0300") && !cls.starts_with("0302") {
            continue;
        }
        let vid = fs::read_to_string(p.join("vendor"))
            .ok()
            .map(|s| format!("{:0>4}", strip_hex(&s)))
            .unwrap_or_default();
        let did = fs::read_to_string(p.join("device"))
            .ok()
            .map(|s| format!("{:0>4}", strip_hex(&s)))
            .unwrap_or_default();
        let vendor = classify_vendor(&vid);
        let name = lspci_names
            .get(&bdf)
            .cloned()
            .unwrap_or_else(|| format!("PCI {vid}:{did}"));
        let device_type = match vendor {
            GpuVendor::Nvidia => GpuDeviceType::Discrete,
            GpuVendor::Intel => GpuDeviceType::Integrated,
            GpuVendor::Amd => {
                if name.to_ascii_lowercase().contains("radeon graphics") {
                    GpuDeviceType::Integrated
                } else {
                    GpuDeviceType::Discrete
                }
            }
            GpuVendor::Other => GpuDeviceType::Other,
        };
        let vram_mib = fs::read_to_string(p.join("mem_info_vram_total"))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|b| b / (1024 * 1024))
            .unwrap_or(0);
        gpus.push(HostGpu {
            name,
            vendor,
            vendor_id_hex: vid,
            device_id_hex: did,
            device_type,
            vulkan_uuid: None,
            driver_name: None,
            driver_info: None,
            vram_mib,
            pci_bdf: Some(bdf),
        });
    }
    gpus
}

pub fn enumerate_host_gpus() -> Vec<HostGpu> {
    let mut gpus = Command::new("vulkaninfo")
        .arg("--summary")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_vulkaninfo_summary(&String::from_utf8_lossy(&o.stdout)))
        .filter(|list| !list.is_empty())
        .unwrap_or_else(fallback_sysfs_gpus);

    let nv_map = query_nvidia_vram_map();
    let pci_map = query_sysfs_pci_vram_by_id();
    let (host_total_mib, _) = read_host_memory_mib();

    for gpu in &mut gpus {
        if let Some((bdf, vram)) = pci_map.get(&(gpu.vendor_id_hex.clone(), gpu.device_id_hex.clone()))
        {
            if gpu.pci_bdf.is_none() {
                gpu.pci_bdf = bdf.clone();
            }
            if gpu.vram_mib == 0 && *vram > 0 {
                gpu.vram_mib = *vram;
            }
        }
        if gpu.vendor == GpuVendor::Nvidia && gpu.vram_mib == 0 {
            if let Some(ref bdf) = gpu.pci_bdf {
                if let Some((_, mib)) = nv_map.iter().find(|(nb, _)| nb == bdf) {
                    gpu.vram_mib = *mib;
                }
            } else if nv_map.len() == 1 {
                gpu.vram_mib = nv_map[0].1;
            }
        }
        if gpu.vendor == GpuVendor::Intel && gpu.device_type == GpuDeviceType::Integrated && gpu.vram_mib == 0 {
            gpu.vram_mib = (host_total_mib / 2).clamp(1024, 4096);
        }
    }

    gpus.sort_by_key(|g| {
        let type_rank = match g.device_type {
            GpuDeviceType::Discrete => 0,
            GpuDeviceType::Integrated => 1,
            GpuDeviceType::Other => 2,
        };
        let vendor_rank = match g.vendor {
            GpuVendor::Nvidia => 0,
            GpuVendor::Amd => 1,
            GpuVendor::Intel => 2,
            GpuVendor::Other => 3,
        };
        (type_rank, vendor_rank, g.name.clone())
    });

    gpus
}

pub fn select_primary_gpu<'a>(
    gpus: &'a [HostGpu],
    configured_uuid: Option<&str>,
) -> Option<&'a HostGpu> {
    if let Some(uuid) = configured_uuid {
        let norm = uuid.trim().to_ascii_lowercase();
        if !norm.is_empty() && norm != "auto" {
            if let Some(found) = gpus
                .iter()
                .find(|g| g.vulkan_uuid.as_deref() == Some(norm.as_str()))
            {
                return Some(found);
            }
        }
    }
    gpus.first()
}

pub fn resolve_vram_reserve_mib(setting_mib: u32, total_vram_mib: u64) -> u32 {
    if setting_mib > 0 {
        let least = 256_u64;
        let max_allowed = total_vram_mib.saturating_sub(512).max(least);
        return (setting_mib as u64).clamp(least, max_allowed) as u32;
    }
    if total_vram_mib == 0 {
        return 1024;
    }
    let auto_reserve = (total_vram_mib / 8).max(1024);
    auto_reserve.min(total_vram_mib / 2) as u32
}

pub fn resolve_host_window_mib(setting_mib: u32, vram_mib: u64, phys_bits: u32) -> u32 {
    if setting_mib > 0 {
        return setting_mib.clamp(1024, 16384);
    }
    let base = if vram_mib > 0 { vram_mib } else { 4096 };
    let cap = if phys_bits <= 39 { 4096 } else { 8192 };
    base.clamp(2048, cap) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_intel_and_nvidia_vulkaninfo_summary() {
        let sample = r#"
Devices:
========
GPU0:
	apiVersion         = 1.4.363
	driverVersion      = 26.3.2
	vendorID           = 0x8086
	deviceID           = 0xa788
	deviceType         = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU
	deviceName         = Intel(R) Graphics (RPL-S)
	driverID           = DRIVER_ID_INTEL_OPEN_SOURCE_MESA
	driverName         = Intel open-source Mesa driver
	driverInfo         = Mesa 26.3.2-arch3.3
	deviceUUID         = 868088a7-0400-0000-0002-000000000000
GPU1:
	apiVersion         = 1.4.357
	driverVersion      = 620.85.2.0
	vendorID           = 0x10de
	deviceID           = 0x28e0
	deviceType         = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
	deviceName         = NVIDIA GeForce RTX 4060 Laptop GPU
	driverID           = DRIVER_ID_NVIDIA_PROPRIETARY
	driverName         = NVIDIA
	driverInfo         = 620.85.02
	deviceUUID         = 60270462-2264-2a5f-8f5e-06e54db2f04b
GPU2:
	vendorID           = 0x10005
	deviceID           = 0x0000
	deviceType         = PHYSICAL_DEVICE_TYPE_CPU
	deviceName         = llvmpipe
"#;
        let gpus = parse_vulkaninfo_summary(sample);
        assert_eq!(gpus.len(), 2);
        assert_eq!(gpus[0].vendor, GpuVendor::Intel);
        assert_eq!(gpus[0].device_type, GpuDeviceType::Integrated);
        assert_eq!(gpus[1].vendor, GpuVendor::Nvidia);
        assert_eq!(gpus[1].vendor_id_hex, "10de");
        assert_eq!(gpus[1].device_id_hex, "28e0");
        assert_eq!(
            gpus[1].vulkan_uuid.as_deref(),
            Some("60270462-2264-2a5f-8f5e-06e54db2f04b")
        );
    }

    #[test]
    fn resolves_vram_reserve_and_host_window_safely() {
        assert_eq!(resolve_vram_reserve_mib(0, 8188), 1024);
        assert_eq!(resolve_vram_reserve_mib(0, 16384), 2048);
        assert_eq!(resolve_vram_reserve_mib(512, 8188), 512);
        assert_eq!(resolve_host_window_mib(0, 8188, 39), 4096);
        assert_eq!(resolve_host_window_mib(0, 8188, 46), 8188);
    }
}
