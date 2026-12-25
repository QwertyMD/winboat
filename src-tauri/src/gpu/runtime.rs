use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter};

use crate::constants::{drivers_iso_root_dir, gpu_runtime_dir};
use crate::gpu::vulkan::HostGpu;
use crate::qemu::iso::build_iso_from_dir;

const LSW_RELEASES_API: &str =
    "https://api.github.com/repos/acceleration3/linux-subsystem-windows/releases/latest";
const LSW_FALLBACK_TAG: &str = "v0.3.5";
const LSW_FALLBACK_URL: &str =
    "https://github.com/acceleration3/linux-subsystem-windows/releases/download/v0.3.5/lsw-0.3.5-x86_64.tar.zst";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SharedGpuRuntime {
    pub installed: bool,
    pub source: Option<String>,
    pub version: Option<String>,
    pub qemu_binary: Option<String>,
    pub qemu_module_dir: Option<String>,
    pub qemu_data_dir: Option<String>,
    pub executor_path: Option<String>,
    pub d3d_lib_dir: Option<String>,
    pub av_drivers_dir: Option<String>,
    pub balloon_driver_dir: Option<String>,
    pub vulkan_loaders_dir: Option<String>,
    pub missing_items: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuRuntimeProgressEvent {
    pub stage: String,
    pub message: String,
}

fn emit_progress(app: Option<&AppHandle>, stage: &str, message: &str) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "gpu-runtime-progress",
            GpuRuntimeProgressEvent {
                stage: stage.to_string(),
                message: message.to_string(),
            },
        );
    }
}

fn check_prefix(prefix: &Path, source_label: &str) -> SharedGpuRuntime {
    let qemu_bin = prefix.join("bin/lsw-qemu-system-x86_64");
    let mod_dir = prefix.join("lib/lsw/accel-virt/qemu");
    let data_dir = mod_dir.join("share");
    let executor = mod_dir.join("libav_executor.so");
    let d3d_dir = prefix.join("lib/lsw/accel-virt/d3d");
    let av_drv = prefix.join("share/lsw/guest/av-drivers");
    let balloon_drv = prefix.join("share/lsw/guest/balloon");
    let loaders = prefix.join("share/lsw/guest/loaders");

    let mut missing = Vec::new();
    if !qemu_bin.is_file() {
        missing.push("lsw-qemu-system-x86_64".to_string());
    }
    if !executor.is_file() {
        missing.push("libav_executor.so".to_string());
    }
    if !av_drv.is_dir() {
        missing.push("guest/av-drivers".to_string());
    }

    let version = fs::read_to_string(prefix.join("VERSION"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let installed = missing.is_empty();
    SharedGpuRuntime {
        installed,
        source: Some(source_label.to_string()),
        version,
        qemu_binary: qemu_bin.is_file().then(|| qemu_bin.to_string_lossy().to_string()),
        qemu_module_dir: mod_dir.is_dir().then(|| mod_dir.to_string_lossy().to_string()),
        qemu_data_dir: data_dir.is_dir().then(|| data_dir.to_string_lossy().to_string()),
        executor_path: executor.is_file().then(|| executor.to_string_lossy().to_string()),
        d3d_lib_dir: d3d_dir.is_dir().then(|| d3d_dir.to_string_lossy().to_string()),
        av_drivers_dir: av_drv.is_dir().then(|| av_drv.to_string_lossy().to_string()),
        balloon_driver_dir: balloon_drv
            .is_dir()
            .then(|| balloon_drv.to_string_lossy().to_string()),
        vulkan_loaders_dir: loaders.is_dir().then(|| loaders.to_string_lossy().to_string()),
        missing_items: missing,
    }
}

pub fn detect_shared_gpu_runtime() -> SharedGpuRuntime {
    let local_dir = gpu_runtime_dir();
    let local = check_prefix(&local_dir, "local");
    if local.installed {
        return local;
    }
    let system = check_prefix(Path::new("/usr"), "system");
    if system.installed {
        return system;
    }
    SharedGpuRuntime {
        installed: false,
        source: None,
        version: None,
        missing_items: local.missing_items,
        ..Default::default()
    }
}

pub fn probe_accel_virt_qemu(runtime: &SharedGpuRuntime) -> Result<String, String> {
    let qemu_bin = runtime
        .qemu_binary
        .as_deref()
        .ok_or_else(|| "accel-virt QEMU binary not found".to_string())?;
    let mut cmd = Command::new(qemu_bin);
    cmd.args([
        "-S",
        "-no-user-config",
        "-nodefaults",
        "-nographic",
        "-machine",
        "none",
        "-qmp",
        "stdio",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    if let Some(ref mod_dir) = runtime.qemu_module_dir {
        cmd.env("QEMU_MODULE_DIR", mod_dir);
    }
    if let Some(ref d3d) = runtime.d3d_lib_dir {
        cmd.env("AV_D3D_PATH", d3d);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning accel-virt QEMU ({qemu_bin}): {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, r#"{{"execute":"qmp_capabilities"}}"#);
        let _ = writeln!(stdin, r#"{{"execute":"qom-list-types"}}"#);
        let _ = writeln!(stdin, r#"{{"execute":"quit"}}"#);
    }

    let mut has_av_gpu = false;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains("virtio-gpu-av-pci") {
                has_av_gpu = true;
            }
        }
    }

    let status = child.wait().map_err(|e| format!("QEMU probe wait failed: {e}"))?;
    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut err) = child.stderr.take() {
            use std::io::Read;
            let _ = err.read_to_string(&mut stderr);
        }
        return Err(format!("accel-virt QEMU probe failed ({status}): {stderr}"));
    }
    if !has_av_gpu {
        return Err("accel-virt QEMU did not register virtio-gpu-av-pci device type.".to_string());
    }
    Ok("virtio-gpu-av-pci verified".to_string())
}

fn resolve_latest_lsw_release() -> (String, String, Option<String>) {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(6))
        .timeout_read(std::time::Duration::from_secs(10))
        .build();
    if let Ok(resp) = agent
        .get(LSW_RELEASES_API)
        .set("User-Agent", "winboat")
        .call()
    {
        if let Ok(json) = resp.into_json::<serde_json::Value>() {
            let tag = json
                .get("tag_name")
                .and_then(|v| v.as_str())
                .unwrap_or(LSW_FALLBACK_TAG)
                .to_string();
            let mut archive_url = None;
            let mut sha_url = None;
            if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
                for a in assets {
                    let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let url = a
                        .get("browser_download_url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if name.ends_with("-x86_64.tar.zst") {
                        archive_url = Some(url.to_string());
                    } else if name.ends_with("-x86_64.tar.zst.sha256") {
                        sha_url = Some(url.to_string());
                    }
                }
            }
            if let Some(url) = archive_url {
                return (tag, url, sha_url);
            }
        }
    }
    (
        LSW_FALLBACK_TAG.to_string(),
        LSW_FALLBACK_URL.to_string(),
        Some(format!("{LSW_FALLBACK_URL}.sha256")),
    )
}

pub fn install_shared_gpu_runtime(app: Option<&AppHandle>) -> Result<SharedGpuRuntime, String> {
    emit_progress(app, "Resolving", "Looking up latest accel-virt (LSW) runtime release...");
    let (tag, archive_url, sha_url) = resolve_latest_lsw_release();

    let tmp_dir = std::env::temp_dir().join(format!("winboat-av-rt-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed creating temp dir: {e}"))?;
    let archive_path = tmp_dir.join("lsw-runtime.tar.zst");
    let sha_path = tmp_dir.join("lsw-runtime.tar.zst.sha256");

    emit_progress(app, "Downloading", &format!("Downloading accel-virt runtime ({tag})..."));
    let dl = Command::new("curl")
        .args(["-fSL", "--retry", "2", &archive_url, "-o"])
        .arg(&archive_path)
        .status()
        .map_err(|e| format!("Failed running curl: {e}"))?;
    if !dl.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("Failed downloading {archive_url}"));
    }

    if let Some(ref s_url) = sha_url {
        let sha_dl = Command::new("curl")
            .args(["-fsSL", s_url, "-o"])
            .arg(&sha_path)
            .status();
        if matches!(sha_dl, Ok(st) if st.success()) {
            emit_progress(app, "Verifying", "Verifying SHA-256 checksum...");
            let expected = fs::read_to_string(&sha_path)
                .ok()
                .and_then(|s| s.split_whitespace().next().map(|h| h.to_ascii_lowercase()));
            if let Some(exp_hash) = expected {
                let actual_out = Command::new("sha256sum")
                    .arg(&archive_path)
                    .output()
                    .map_err(|e| format!("Failed running sha256sum: {e}"))?;
                let actual = String::from_utf8_lossy(&actual_out.stdout)
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if actual != exp_hash {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return Err(format!("SHA-256 mismatch: expected {exp_hash}, got {actual}"));
                }
            }
        }
    }

    emit_progress(app, "Extracting", "Extracting accel-virt runtime and Windows guest drivers...");
    let stage = tmp_dir.join("stage");
    fs::create_dir_all(&stage).map_err(|e| format!("Failed creating stage dir: {e}"))?;

    let extract_members = [
        "usr/bin/lsw-qemu-system-x86_64",
        "usr/lib/lsw/accel-virt",
        "usr/share/lsw/guest/av-drivers",
        "usr/share/lsw/guest/balloon",
        "usr/share/lsw/guest/loaders",
        "usr/share/licenses/lsw",
    ];
    let mut tar_cmd = Command::new("tar");
    tar_cmd
        .arg("--zstd")
        .arg("-xf")
        .arg(&archive_path)
        .arg("--strip-components=1")
        .arg("-C")
        .arg(&stage)
        .args(extract_members);
    let ex_status = tar_cmd
        .status()
        .map_err(|e| format!("Failed running tar --zstd (install zstd?): {e}"))?;
    if !ex_status.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("Failed extracting accel-virt runtime archive.".to_string());
    }

    fs::write(stage.join("VERSION"), format!("{tag}\n"))
        .map_err(|e| format!("Failed writing VERSION: {e}"))?;

    let target_dir = gpu_runtime_dir();
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating runtime parent: {e}"))?;
    }
    let backup_dir = target_dir.with_extension("old");
    let _ = fs::remove_dir_all(&backup_dir);
    if target_dir.exists() {
        fs::rename(&target_dir, &backup_dir)
            .map_err(|e| format!("Failed rotating old runtime: {e}"))?;
    }
    // Use copy fallback if /tmp is on a different filesystem (EXDEV)
    if fs::rename(&stage, &target_dir).is_err() {
        let cp_status = Command::new("cp")
            .args(["-a"])
            .arg(&stage)
            .arg(&target_dir)
            .status()
            .map_err(|e| format!("Failed copying runtime into place: {e}"))?;
        if !cp_status.success() {
            if backup_dir.exists() {
                let _ = fs::rename(&backup_dir, &target_dir);
            }
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("Failed installing accel-virt runtime files.".to_string());
        }
    }
    let _ = fs::remove_dir_all(&backup_dir);
    let _ = fs::remove_dir_all(&tmp_dir);

    emit_progress(app, "Probing", "Verifying virtio-gpu-av-pci in accel-virt QEMU...");
    let runtime = check_prefix(&target_dir, "local");
    if !runtime.installed {
        return Err(format!(
            "Runtime extraction incomplete; missing: {}",
            runtime.missing_items.join(", ")
        ));
    }
    probe_accel_virt_qemu(&runtime)?;
    emit_progress(app, "Completed", &format!("Shared GPU runtime ({tag}) installed and verified."));
    Ok(runtime)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        if sp.is_dir() {
            copy_dir_recursive(&sp, &dp)?;
        } else {
            fs::copy(&sp, &dp)
                .map_err(|e| format!("Failed copying {}: {e}", sp.display()))?;
        }
    }
    Ok(())
}

pub fn build_adapters_txt(gpus: &[HostGpu]) -> String {
    let mut lines = Vec::new();
    for gpu in gpus {
        let v = gpu.vendor_id_hex.to_ascii_uppercase();
        let d = gpu.device_id_hex.to_ascii_uppercase();
        let name = gpu.name.replace('\t', " ");
        lines.push(format!("{v}\t{d}\t{name}"));
    }
    lines.join("\n") + if lines.is_empty() { "" } else { "\n" }
}

const INSTALL_DRIVERS_BAT: &str = r#"@echo off
title WinBoat Shared GPU & Dynamic RAM Driver Installer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-drivers.ps1"
pause
"#;

const INSTALL_DRIVERS_PS1: &str = r#"param([switch]$Quiet)
$ErrorActionPreference = 'Continue'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    exit 0
}

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Write-Host "=== WinBoat Shared GPU & Dynamic RAM Driver Setup ===" -ForegroundColor Cyan

# 1. Install Shared GPU (accel-virt) WDDM 3.2 driver
$AvSrc = Join-Path $Root 'av'
if (Test-Path (Join-Path $AvSrc 'provision.ps1')) {
    Write-Host "[1/3] Staging accel-virt GPU driver to C:\av..." -ForegroundColor Yellow
    New-Item -ItemType Directory -Force -Path 'C:\av\package' | Out-Null
    Copy-Item -Recurse -Force (Join-Path $AvSrc '*') 'C:\av\'
    attrib -R 'C:\av\*' /S /D 2>$null

    Write-Host "      Enabling test signing and signing driver package..." -ForegroundColor Yellow
    & powershell -NoProfile -ExecutionPolicy Bypass -File 'C:\av\provision.ps1' -Stage sign -Package 'C:\av\package'
    $signCode = $LASTEXITCODE
    Write-Host "      Installing avgpu.sys driver package..." -ForegroundColor Yellow
    & powershell -NoProfile -ExecutionPolicy Bypass -File 'C:\av\provision.ps1' -Stage install -Package 'C:\av\package' -NoVerifier
    $instCode = $LASTEXITCODE
    if ($signCode -eq 3010 -or $instCode -eq 3010) {
        $script:NeedReboot = $true
    }
}

# 2. Install Vulkan loaders if missing
$LoadersSrc = Join-Path $Root 'loaders'
if (Test-Path (Join-Path $LoadersSrc 'x64\vulkan-1.dll')) {
    Write-Host "[2/3] Ensuring Vulkan loaders are present..." -ForegroundColor Yellow
    if (-not (Test-Path 'C:\Windows\System32\vulkan-1.dll')) {
        Copy-Item -Force (Join-Path $LoadersSrc 'x64\vulkan-1.dll') 'C:\Windows\System32\vulkan-1.dll'
    }
    if ((Test-Path (Join-Path $LoadersSrc 'x86\vulkan-1.dll')) -and -not (Test-Path 'C:\Windows\SysWOW64\vulkan-1.dll')) {
        Copy-Item -Force (Join-Path $LoadersSrc 'x86\vulkan-1.dll') 'C:\Windows\SysWOW64\vulkan-1.dll'
    }
}

# 3. Install Dynamic RAM (VirtIO Balloon) driver
$BalloonSrc = Join-Path $Root 'balloon'
if (Test-Path (Join-Path $BalloonSrc 'balloon.inf')) {
    Write-Host "[3/3] Installing Dynamic Memory (virtio-balloon) driver..." -ForegroundColor Yellow
    New-Item -ItemType Directory -Force -Path 'C:\WinBoatBalloon' | Out-Null
    Copy-Item -Recurse -Force (Join-Path $BalloonSrc '*') 'C:\WinBoatBalloon\'
    attrib -R 'C:\WinBoatBalloon\*' /S /D 2>$null
    if (-not (Test-Path 'C:\WinBoatBalloon\balloon.cat')) {
        $cert = Get-ChildItem Cert:\LocalMachine\My | Where-Object { $_.Subject -eq 'CN=accel-virt test signing' } | Select-Object -First 1
        if ($cert) {
            Set-AuthenticodeSignature -FilePath 'C:\WinBoatBalloon\balloon.sys' -Certificate $cert -HashAlgorithm SHA256 | Out-Null
        }
    }
    & pnputil /add-driver 'C:\WinBoatBalloon\balloon.inf' /install
    if (Test-Path 'C:\WinBoatBalloon\blnsvr.exe') {
        & 'C:\WinBoatBalloon\blnsvr.exe' -i 2>$null
        Start-Service BalloonService -ErrorAction SilentlyContinue
    }
}

Write-Host ""
if ($script:NeedReboot) {
    Write-Host "DONE! Reboot Windows now so test signing and the Shared GPU driver activate." -ForegroundColor Green
    Write-Host "After reboot, enable 'Shared GPU Display Active' in WinBoat Configuration." -ForegroundColor Green
} else {
    Write-Host "DONE! Drivers installed." -ForegroundColor Green
}
"#;

pub fn build_guest_drivers_iso(
    runtime: &SharedGpuRuntime,
    gpus: &[HostGpu],
    out_iso: &Path,
) -> Result<PathBuf, String> {
    let av_dir = runtime
        .av_drivers_dir
        .as_deref()
        .ok_or_else(|| "Shared GPU av-drivers directory not found in runtime.".to_string())?;
    let root = drivers_iso_root_dir();
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("av")).map_err(|e| format!("Failed creating ISO root: {e}"))?;

    copy_dir_recursive(Path::new(av_dir), &root.join("av"))?;
    let adapters = build_adapters_txt(gpus);
    fs::write(root.join("av/adapters.txt"), adapters)
        .map_err(|e| format!("Failed writing adapters.txt: {e}"))?;

    if let Some(ref balloon_dir) = runtime.balloon_driver_dir {
        copy_dir_recursive(Path::new(balloon_dir), &root.join("balloon"))?;
    }
    if let Some(ref loaders_dir) = runtime.vulkan_loaders_dir {
        copy_dir_recursive(Path::new(loaders_dir), &root.join("loaders"))?;
    }

    fs::write(root.join("install-drivers.bat"), INSTALL_DRIVERS_BAT)
        .map_err(|e| format!("Failed writing install-drivers.bat: {e}"))?;
    fs::write(root.join("install-drivers.ps1"), INSTALL_DRIVERS_PS1)
        .map_err(|e| format!("Failed writing install-drivers.ps1: {e}"))?;

    build_iso_from_dir(&root, out_iso, "WINBOAT_DRV")?;
    Ok(out_iso.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::vulkan::{GpuDeviceType, GpuVendor};

    #[test]
    fn generates_adapters_txt_uppercase_tab_separated() {
        let gpus = vec![HostGpu {
            name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_string(),
            vendor: GpuVendor::Nvidia,
            vendor_id_hex: "10de".to_string(),
            device_id_hex: "28e0".to_string(),
            device_type: GpuDeviceType::Discrete,
            vulkan_uuid: None,
            driver_name: None,
            driver_info: None,
            vram_mib: 8188,
            pci_bdf: None,
        }];
        let txt = build_adapters_txt(&gpus);
        assert_eq!(txt, "10DE\t28E0\tNVIDIA GeForce RTX 4060 Laptop GPU\n");
    }
}
