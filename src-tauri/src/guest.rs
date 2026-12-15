use base64::Engine;
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use crate::config::{save_config, AppConfig, WinApp};
use crate::constants::{app_usage_path, guest_api_url, guest_token_path, guest_update_url};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CpuMetrics {
    pub usage: f64,
    pub frequency: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RamMetrics {
    pub used: u64,
    pub total: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskMetrics {
    pub used: u64,
    pub total: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub cpu: CpuMetrics,
    pub ram: RamMetrics,
    pub disk: DiskMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestServerVersion {
    pub version: String,
    pub commit_hash: String,
    pub build_time: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RdpStatusResp {
    #[serde(rename = "rdpConnected")]
    rdp_connected: bool,
}

fn read_token() -> Option<String> {
    fs::read_to_string(guest_token_path())
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(800))
        .timeout_read(Duration::from_millis(1200))
        .timeout_write(Duration::from_millis(1200))
        .build()
}

pub fn guest_health_sync() -> bool {
    let url = format!("{}/health", guest_api_url());
    matches!(agent().get(&url).call(), Ok(resp) if resp.status() == 200)
}

pub fn guest_metrics_sync() -> Result<Metrics, String> {
    let url = format!("{}/metrics", guest_api_url());
    let mut req = agent().get(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("metrics error: {e}"))?;
    resp.into_json::<Metrics>()
        .map_err(|e| format!("metrics parse error: {e}"))
}

pub fn guest_rdp_status_sync() -> Result<bool, String> {
    let url = format!("{}/rdp/status", guest_api_url());
    let mut req = agent().get(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("rdp status error: {e}"))?;
    let parsed = resp
        .into_json::<RdpStatusResp>()
        .map_err(|e| format!("rdp status parse error: {e}"))?;
    Ok(parsed.rdp_connected)
}

pub fn guest_version_sync() -> Result<GuestServerVersion, String> {
    let url = format!("{}/version", guest_api_url());
    let mut req = agent().get(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("version error: {e}"))?;
    resp.into_json::<GuestServerVersion>()
        .map_err(|e| format!("version parse error: {e}"))
}

pub fn push_guest_update_sync(zip_path: &Path) -> Result<(), String> {
    let bytes = fs::read(zip_path).map_err(|e| format!("Failed reading guest zip: {e}"))?;
    let url = format!("{}/update", guest_update_url());
    let mut req = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .build()
        .post(&url)
        .set("Content-Type", "application/zip");
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req
        .send_bytes(&bytes)
        .map_err(|e| format!("Guest update failed: {e}"))?;
    if resp.status() >= 400 {
        return Err(format!("Guest update returned HTTP {}", resp.status()));
    }
    Ok(())
}

pub fn load_app_usage() -> HashMap<String, u64> {
    let path = app_usage_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_app_usage(map: &HashMap<String, u64>) {
    let path = app_usage_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = fs::write(path, json);
    }
}

pub fn increment_app_usage(app_name: &str) {
    let mut usage = load_app_usage();
    let count = usage.entry(app_name.to_string()).or_insert(0);
    *count += 1;
    save_app_usage(&usage);
}

pub fn fetch_guest_apps_sync(config: &AppConfig, presets: Vec<WinApp>) -> Result<Vec<WinApp>, String> {
    let url = format!("{}/apps", guest_api_url());
    let mut req = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .build()
        .get(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req.call().map_err(|e| format!("apps error: {e}"))?;
    let mut apps = resp
        .into_json::<Vec<WinApp>>()
        .map_err(|e| format!("apps parse error: {e}"))?;
    apps.extend(presets);
    apps.extend(config.custom_apps.clone());

    let usage = load_app_usage();
    for app in &mut apps {
        app.usage = Some(*usage.get(&app.name).unwrap_or(&0));
    }
    Ok(apps)
}

pub fn fetch_app_icon_sync(exe_path: &str) -> Result<String, String> {
    let url = format!("{}/get-icon", guest_api_url());
    let mut req = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .build()
        .post(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    let resp = req
        .send_form(&[("path", exe_path)])
        .map_err(|e| format!("get-icon error: {e}"))?;
    resp.into_string()
        .map_err(|e| format!("get-icon read error: {e}"))
}

pub fn resize_icon_to_base64_png(file_path: &str) -> Result<String, String> {
    let img = image::open(file_path).map_err(|e| format!("Failed loading image: {e}"))?;
    let resized = img.resize_exact(128, 128, FilterType::Lanczos3);
    let mut buf = Cursor::new(Vec::new());
    resized
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(|e| format!("Failed encoding PNG: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(buf.into_inner()))
}

pub fn add_custom_app(cfg: &mut AppConfig, app: WinApp) -> Result<(), String> {
    cfg.custom_apps.push(app);
    save_config(cfg)
}

pub fn update_custom_app(cfg: &mut AppConfig, old_name: &str, updated: WinApp) -> Result<(), String> {
    for app in &mut cfg.custom_apps {
        if app.name == old_name {
            app.name = updated.name.clone();
            app.path = updated.path.clone();
            app.args = updated.args.clone();
            app.icon = updated.icon.clone();
        }
    }
    save_config(cfg)
}

pub fn remove_custom_app(cfg: &mut AppConfig, name: &str) -> Result<(), String> {
    cfg.custom_apps.retain(|a| a.name != name);
    save_config(cfg)
}
