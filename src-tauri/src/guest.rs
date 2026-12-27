use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::constants::{guest_api_url, guest_token_path, guest_update_url};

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

/// Which parts of `install-drivers.ps1` are in Windows
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub struct GuestGpuDrivers {
    pub nvidia: bool,
    pub display: bool,
    pub identity: bool,
}

pub(crate) fn read_token() -> Option<String> {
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

/// `None` if the guest server is from before it could tell
pub fn guest_gpu_drivers_sync() -> Result<Option<GuestGpuDrivers>, String> {
    let mut req = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(2))
        .timeout_read(Duration::from_secs(25))
        .build()
        .get(&format!("{}/gpu-drivers", guest_api_url()));
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    match req.call() {
        Ok(resp) => resp
            .into_json::<GuestGpuDrivers>()
            .map(Some)
            .map_err(|e| format!("gpu drivers parse error: {e}")),
        Err(ureq::Error::Status(404 | 405, _)) => Ok(None),
        Err(e) => Err(format!("gpu drivers error: {e}")),
    }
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

fn post_storage_action(endpoint: &str, action_label: &str) -> Result<String, String> {
    let url = format!("{}{}", guest_api_url(), endpoint);
    let mut req = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(2))
        .timeout_read(Duration::from_secs(60))
        .build()
        .post(&url);
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    match req.call() {
        Ok(resp) => Ok(resp
            .into_string()
            .unwrap_or_else(|_| format!("{action_label} completed."))),
        Err(ureq::Error::Status(404, _)) | Err(ureq::Error::Status(405, _)) => Err(format!(
            "Guest server in VM predates {endpoint}. Run inside Windows Admin PowerShell: {}",
            if endpoint.contains("trim") {
                "Optimize-Volume -DriveLetter C -ReTrim"
            } else {
                "Resize-Partition -DriveLetter C -Size (Get-PartitionSupportedSize -DriveLetter C).SizeMax"
            }
        )),
        Err(e) => Err(format!("{action_label} failed: {e}")),
    }
}

pub fn guest_trim_storage_sync() -> Result<String, String> {
    post_storage_action("/storage/trim", "TRIM / Reclaim space")
}

pub fn guest_extend_storage_sync() -> Result<String, String> {
    post_storage_action("/storage/extend", "Extend C: partition")
}

pub fn push_guest_update_sync(zip_path: &Path) -> Result<(), String> {
    let bytes = fs::read(zip_path).map_err(|e| format!("Failed reading guest zip: {e}"))?;
    let url = format!("{}/update", guest_update_url());
    let mut req = ureq::AgentBuilder::new()
        // The updater waits up to 60 s for the old server to stop and 45 s for the new one to answer
        .timeout(Duration::from_secs(150))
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
