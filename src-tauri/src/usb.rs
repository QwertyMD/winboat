use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

use crate::constants::{qmp_sock_path, USB_VID_BLACKLIST};
use crate::qemu::qmp::QmpClient;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostUsbDevice {
    pub vendor_id: u16,
    pub product_id: u16,
    pub vendor_id_hex: String,
    pub product_id_hex: String,
    pub bus_number: u8,
    pub device_address: u8,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub is_mtp: bool,
    pub display_name: String,
}

type UsbIdDb = HashMap<String, (String, HashMap<String, String>)>;

pub fn parse_usb_ids(content: &str) -> UsbIdDb {
    let mut db: UsbIdDb = HashMap::new();
    let mut current_vid: Option<String> = None;

    for line in content.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with('\t') {
            if line.len() >= 6 && line.as_bytes()[4] == b' ' {
                let vid = line[0..4].to_ascii_lowercase();
                if vid.chars().all(|c| c.is_ascii_hexdigit()) {
                    let name = line[4..].trim().to_string();
                    db.entry(vid.clone()).or_insert((name, HashMap::new()));
                    current_vid = Some(vid);
                }
            }
        } else if !line.starts_with("\t\t") {
            let rest = &line[1..];
            if rest.len() >= 6 && rest.as_bytes()[4] == b' ' {
                let pid = rest[0..4].to_ascii_lowercase();
                if pid.chars().all(|c| c.is_ascii_hexdigit()) {
                    if let Some(ref vid) = current_vid {
                        if let Some((_, products)) = db.get_mut(vid) {
                            products.insert(pid, rest[4..].trim().to_string());
                        }
                    }
                }
            }
        }
    }
    db
}

fn load_usb_ids_db(app: Option<&AppHandle>) -> &'static UsbIdDb {
    static USB_IDS_DB: OnceLock<UsbIdDb> = OnceLock::new();
    USB_IDS_DB.get_or_init(|| {
        let mut candidates = vec![PathBuf::from("/usr/share/hwdata/usb.ids")];
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                candidates.push(exe_dir.join("data/usb.ids"));
            }
        }
        let data_home = std::env::var("XDG_DATA_HOME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("/tmp"))
                    .join(".local")
                    .join("share")
            });
        candidates.push(data_home.join("winboat/data/usb.ids"));
        if let Some(h) = app {
            if let Ok(res) = h.path().resource_dir() {
                candidates.push(res.join("data/usb.ids"));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("data/usb.ids"));
            candidates.push(cwd.join("../data/usb.ids"));
        }

        for p in candidates {
            if let Ok(text) = fs::read_to_string(p) {
                return parse_usb_ids(&text);
            }
        }
        HashMap::new()
    })
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn detect_mtp(dev_path: &Path) -> bool {
    if let Ok(entries) = fs::read_dir(dev_path) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.contains(':') {
                continue;
            }
            let ipath = entry.path();
            if let Some(iface) = read_trimmed(&ipath.join("interface")) {
                if iface.to_ascii_uppercase().contains("MTP") {
                    return true;
                }
            }
            let cls = read_trimmed(&ipath.join("bInterfaceClass")).unwrap_or_default();
            let sub = read_trimmed(&ipath.join("bInterfaceSubClass")).unwrap_or_default();
            let proto = read_trimmed(&ipath.join("bInterfaceProtocol")).unwrap_or_default();
            if cls == "06" && sub == "01" && proto == "01" {
                return true;
            }
        }
    }
    false
}

pub fn list_host_usb_devices(app: Option<&AppHandle>) -> Vec<HostUsbDevice> {
    let db = load_usb_ids_db(app);
    let mut devices = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
        return devices;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.contains(':') || name.starts_with("usb") {
            continue;
        }
        let path = entry.path();
        let Some(vid_hex) = read_trimmed(&path.join("idVendor")).map(|s| s.to_ascii_lowercase()) else {
            continue;
        };
        let Some(pid_hex) = read_trimmed(&path.join("idProduct")).map(|s| s.to_ascii_lowercase()) else {
            continue;
        };
        let vid_prefix = format!("{vid_hex}:");
        if USB_VID_BLACKLIST.iter().any(|b| *b == vid_prefix) {
            continue;
        }

        let Ok(vendor_id) = u16::from_str_radix(&vid_hex, 16) else {
            continue;
        };
        let Ok(product_id) = u16::from_str_radix(&pid_hex, 16) else {
            continue;
        };
        let bus_number = read_trimmed(&path.join("busnum"))
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        let device_address = read_trimmed(&path.join("devnum"))
            .and_then(|s| s.parse::<u8>().ok())
            .unwrap_or(0);
        if bus_number == 0 || device_address == 0 {
            continue;
        }

        let db_entry = db.get(&vid_hex);
        let manufacturer = read_trimmed(&path.join("manufacturer"))
            .or_else(|| db_entry.map(|(v, _)| v.clone()));
        let product = read_trimmed(&path.join("product"))
            .or_else(|| db_entry.and_then(|(_, p)| p.get(&pid_hex).cloned()));
        let is_mtp = detect_mtp(&path);

        let display_name = format!(
            "[{vid_hex}:{pid_hex}] {} | {}",
            manufacturer.as_deref().unwrap_or("Unknown Vendor"),
            product.as_deref().unwrap_or("Unknown Product")
        );

        devices.push(HostUsbDevice {
            vendor_id,
            product_id,
            vendor_id_hex: vid_hex,
            product_id_hex: pid_hex,
            bus_number,
            device_address,
            manufacturer,
            product,
            is_mtp,
            display_name,
        });
    }

    devices.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    devices
}

pub async fn qmp_attach_usb(dev: &HostUsbDevice) -> Result<(), String> {
    let sock = qmp_sock_path();
    if !sock.exists() {
        return Ok(());
    }
    if dev.is_mtp {
        let bus_path = format!("/dev/bus/usb/{:03}/{:03}", dev.bus_number, dev.device_address);
        let _ = Command::new("fuser").args(["-k", &bus_path]).output();
    }
    let mut qmp = QmpClient::connect(&sock).await?;
    let id = format!("usb-{}-{}", dev.vendor_id, dev.product_id);
    let qtree = qmp.human_monitor_command("info qtree").await.unwrap_or_default();
    if qtree.contains(&id) {
        return Ok(());
    }
    qmp.device_add_usb(
        &id,
        dev.vendor_id,
        dev.product_id,
        dev.bus_number,
        dev.device_address,
    )
    .await
}

pub async fn qmp_detach_usb(vendor_id: u16, product_id: u16) -> Result<(), String> {
    let sock = qmp_sock_path();
    if !sock.exists() {
        return Ok(());
    }
    let mut qmp = QmpClient::connect(&sock).await?;
    let id = format!("usb-{vendor_id}-{product_id}");
    let _ = qmp.device_del(&id).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_ids_database() {
        let sample = "# comment\n046d  Logitech, Inc.\n\tc52b  Unifying Receiver\n";
        let db = parse_usb_ids(sample);
        let (vname, prods) = db.get("046d").unwrap();
        assert_eq!(vname, "Logitech, Inc.");
        assert_eq!(prods.get("c52b").unwrap(), "Unifying Receiver");
    }
}
