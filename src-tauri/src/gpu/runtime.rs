use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter};

use crate::constants::{
    drivers_iso_root_dir, gpu_runtime_dir, guesthouse_machine_json_path, guesthouse_store_dir,
};
use crate::gpu::vulkan::{GpuVendor, HostGpu};
use crate::guest_tools::{clipboard_guest_files, missing_clipboard_files};
use crate::qemu::iso::build_iso_from_dir;

const GUESTHOUSE_RELEASES_API: &str =
    "https://api.github.com/repos/ruxnlabs/guesthouse/releases/latest";
const GUESTHOUSE_FALLBACK_TAG: &str = "v0.25.0";
const GUESTHOUSE_FALLBACK_URL: &str =
    "https://github.com/ruxnlabs/guesthouse/releases/download/v0.25.0/guesthouse-0.25.0-x86_64.tar.xz";
const GUESTHOUSE_FALLBACK_SUMS_URL: &str =
    "https://github.com/ruxnlabs/guesthouse/releases/download/v0.25.0/SHA256SUMS";

pub const NVIDIA_GUEST_DRIVER_VERSION: &str = "617.42";
const NVIDIA_GUEST_DRIVER_URL: &str =
    "https://us.download.nvidia.com/Windows/617.42/617.42-desktop-win10-win11-64bit-international-dch-whql.exe";

pub const GPUPV_GLOBAL_INSTANCE: &str = "711dad3a-73ce-468b-90a9-ede6906841b2";
pub const GPUPV_VGPU_INSTANCE: &str = "7a1e2f30-4c55-4d6e-9f10-0123456789ab";
pub const GPUPV_WINDOW_GIB: u64 = 64;
pub const GPUPV_NVIDIA_VENDOR_ID: u16 = 0x10DE;
pub const GPUPV_NVIDIA_DEVICE_ID: u16 = 0x2BFE;

const RUNTIME_KEEP_TOP: &[&str] = &[
    "guesthouse-daemon",
    "guesthouse-screen",
    "qemu",
    "display-driver",
    "guest",
    "VERSION",
    "LICENSE",
    "THIRD-PARTY.md",
    "RELEASE",
    "LIBRARIES.txt",
];

/// What the driver ISO takes from the runtime's `guest` folder. The files the desktop clipboard needs
/// are kept as well.
const RUNTIME_KEEP_GUEST: &[&str] = &[
    "nv-files.ps1",
    "nv-profiles.ps1",
    "nv-media-foundation.ps1",
    "nvapi64.dll",
    "guesthouse-guest.exe",
    "console.ps1",
    "setmode.ps1",
    "gpu-identity.ps1",
];

/// Removes unused Guesthouse desktop app / CLI binaries and scripts from an extracted runtime
/// directory so WinBoat ships only the minimal GPU-PV daemon, viewer, patched QEMU, and guest helpers.
pub fn prune_guesthouse_runtime(prefix: &Path) {
    if let Ok(entries) = fs::read_dir(prefix) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if RUNTIME_KEEP_TOP.contains(&name_str.as_ref()) {
                continue;
            }
            let path = entry.path();
            if path.is_dir() && !path.is_symlink() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
    let guest_dir = prefix.join("guest");
    if let Ok(entries) = fs::read_dir(&guest_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if RUNTIME_KEEP_GUEST.contains(&name_str.as_ref())
                || clipboard_guest_files().any(|kept| kept == name_str)
            {
                continue;
            }
            let path = entry.path();
            if path.is_dir() && !path.is_symlink() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SharedGpuRuntime {
    pub installed: bool,
    pub source: Option<String>,
    pub version: Option<String>,
    pub backend: String,
    pub qemu_binary: Option<String>,
    pub qemu_data_dir: Option<String>,
    pub daemon_binary: Option<String>,
    pub screen_binary: Option<String>,
    pub display_driver_dir: Option<String>,
    pub guest_scripts_dir: Option<String>,
    /// Whether the runtime has what the desktop viewer's clipboard needs in Windows.
    pub clipboard_ready: bool,
    pub nvidia_driver_ready: bool,
    pub nvidia_driver_version: Option<String>,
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

/// Computes the shared GPU-PV memory window GPA for the host CPU's physical address width.
/// CPUs limited to 39-40 physical bits cannot map memory at 1 TiB (`1 << 40`).
pub fn window_base_for(phys_bits: u32) -> u64 {
    if phys_bits > 40 {
        1u64 << 40
    } else {
        1u64 << (phys_bits.clamp(37, 40) - 1)
    }
}

pub fn nvidia_driver_dir() -> PathBuf {
    guesthouse_store_dir().join("setup").join("driver")
}

pub fn setup_json_path() -> PathBuf {
    guesthouse_store_dir().join("setup").join("setup.json")
}

fn detect_nvidia_driver_status() -> (bool, Option<String>) {
    let inf = nvidia_driver_dir().join("nv_dispi.inf");
    if !inf.is_file() {
        return (false, None);
    }
    let ver = fs::read(&inf)
        .ok()
        .map(|bytes| bytes.iter().map(|&b| char::from(b)).collect::<String>())
        .and_then(|text| {
            text.lines().find_map(|line| {
                let t = line.trim();
                if t.to_ascii_lowercase().starts_with("driverver") {
                    let (_, rhs) = t.split_once('=')?;
                    let (_, v) = rhs.split_once(',')?;
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
        });
    (true, ver)
}

fn check_prefix(prefix: &Path, source_label: &str) -> SharedGpuRuntime {
    let qemu_bin = prefix.join("qemu/build/qemu-system-x86_64");
    let data_dir = prefix.join("qemu/pc-bios");
    let daemon = prefix.join("guesthouse-daemon");
    let screen_bin = prefix.join("guesthouse-screen");
    let display_drv = prefix.join("display-driver");
    let guest_dir = prefix.join("guest");

    let mut missing = Vec::new();
    if !qemu_bin.is_file() {
        missing.push("qemu/build/qemu-system-x86_64".to_string());
    }
    if !daemon.is_file() {
        missing.push("guesthouse-daemon".to_string());
    }
    if !display_drv.is_dir() {
        missing.push("display-driver".to_string());
    }
    if !guest_dir.is_dir() {
        missing.push("guest".to_string());
    }

    let version = fs::read_to_string(prefix.join("VERSION"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let (nvidia_driver_ready, nvidia_driver_version) = detect_nvidia_driver_status();

    let installed = missing.is_empty();
    SharedGpuRuntime {
        installed,
        source: installed.then(|| source_label.to_string()),
        version,
        backend: "guesthouse-gpupv".to_string(),
        qemu_binary: qemu_bin
            .is_file()
            .then(|| qemu_bin.to_string_lossy().to_string()),
        qemu_data_dir: data_dir
            .is_dir()
            .then(|| data_dir.to_string_lossy().to_string()),
        daemon_binary: daemon
            .is_file()
            .then(|| daemon.to_string_lossy().to_string()),
        screen_binary: screen_bin
            .is_file()
            .then(|| screen_bin.to_string_lossy().to_string()),
        display_driver_dir: display_drv
            .is_dir()
            .then(|| display_drv.to_string_lossy().to_string()),
        guest_scripts_dir: guest_dir
            .is_dir()
            .then(|| guest_dir.to_string_lossy().to_string()),
        clipboard_ready: missing_clipboard_files(&guest_dir).is_empty(),
        nvidia_driver_ready,
        nvidia_driver_version,
        missing_items: missing,
    }
}

pub fn detect_shared_gpu_runtime() -> SharedGpuRuntime {
    let local_dir = gpu_runtime_dir();
    let local = check_prefix(&local_dir, "local");
    if local.installed {
        return local;
    }
    if let Some(home) = dirs::home_dir() {
        let gh_current = home.join(".local/lib/guesthouse/current");
        let existing = check_prefix(&gh_current, "guesthouse");
        if existing.installed {
            return existing;
        }
    }
    SharedGpuRuntime {
        installed: false,
        source: None,
        version: None,
        backend: "guesthouse-gpupv".to_string(),
        nvidia_driver_ready: local.nvidia_driver_ready,
        nvidia_driver_version: local.nvidia_driver_version,
        missing_items: local.missing_items,
        ..Default::default()
    }
}

pub fn probe_gpupv_qemu(runtime: &SharedGpuRuntime) -> Result<String, String> {
    let qemu_bin = runtime
        .qemu_binary
        .as_deref()
        .ok_or_else(|| "Guesthouse GPU-PV QEMU binary not found".to_string())?;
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

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning GPU-PV QEMU ({qemu_bin}): {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, r#"{{"execute":"qmp_capabilities"}}"#);
        let _ = writeln!(stdin, r#"{{"execute":"qom-list-types"}}"#);
        let _ = writeln!(stdin, r#"{{"execute":"quit"}}"#);
    }

    let mut has_vmbus = false;
    let mut has_render = false;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains("vmbus-bridge") {
                has_vmbus = true;
            }
            if line.contains("gpupv-render") {
                has_render = true;
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("QEMU probe wait failed: {e}"))?;
    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut err) = child.stderr.take() {
            use std::io::Read;
            let _ = err.read_to_string(&mut stderr);
        }
        return Err(format!("GPU-PV QEMU probe failed ({status}): {stderr}"));
    }
    if !has_vmbus || !has_render {
        return Err(format!(
            "GPU-PV QEMU missing required device types (vmbus-bridge={has_vmbus}, gpupv-render={has_render})."
        ));
    }
    Ok("vmbus-bridge + gpupv-render verified".to_string())
}

fn select_guesthouse_release(
    latest: Option<(String, String, Option<String>)>,
) -> (String, String, Option<String>) {
    if let Some((tag, url, sums)) = latest {
        if !tag.trim().is_empty() && !url.trim().is_empty() {
            return (tag, url, sums);
        }
    }
    (
        GUESTHOUSE_FALLBACK_TAG.to_string(),
        GUESTHOUSE_FALLBACK_URL.to_string(),
        Some(GUESTHOUSE_FALLBACK_SUMS_URL.to_string()),
    )
}

fn resolve_latest_guesthouse_release() -> (String, String, Option<String>) {
    let mut latest = None;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(6))
        .timeout_read(std::time::Duration::from_secs(10))
        .build();
    if let Ok(resp) = agent
        .get(GUESTHOUSE_RELEASES_API)
        .set("User-Agent", "winboat")
        .call()
    {
        if let Ok(json) = resp.into_json::<serde_json::Value>() {
            let tag = json
                .get("tag_name")
                .and_then(|v| v.as_str())
                .unwrap_or(GUESTHOUSE_FALLBACK_TAG)
                .to_string();
            let mut archive_url = None;
            let mut sums_url = None;
            if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
                for a in assets {
                    let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let url = a
                        .get("browser_download_url")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if name.ends_with("-x86_64.tar.xz") && !name.contains("source") {
                        archive_url = Some(url.to_string());
                    } else if name == "SHA256SUMS" {
                        sums_url = Some(url.to_string());
                    }
                }
            }
            if let Some(url) = archive_url {
                latest = Some((tag, url, sums_url));
            }
        }
    }
    select_guesthouse_release(latest)
}

fn verify_sha256_from_sums(archive_path: &Path, archive_name: &str, sums_path: &Path) -> Result<(), String> {
    let sums = fs::read_to_string(sums_path)
        .map_err(|e| format!("Failed reading SHA256SUMS: {e}"))?;
    let expected = sums
        .lines()
        .find(|line| line.trim_end().ends_with(archive_name))
        .and_then(|line| line.split_whitespace().next())
        .map(|h| h.to_ascii_lowercase());
    let Some(exp_hash) = expected else {
        return Ok(());
    };
    let actual_out = Command::new("sha256sum")
        .arg(archive_path)
        .output()
        .map_err(|e| format!("Failed running sha256sum: {e}"))?;
    let actual = String::from_utf8_lossy(&actual_out.stdout)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if actual != exp_hash {
        return Err(format!(
            "SHA-256 mismatch for {archive_name}: expected {exp_hash}, got {actual}"
        ));
    }
    Ok(())
}

pub fn ensure_nvidia_guest_driver(app: Option<&AppHandle>) -> Result<PathBuf, String> {
    let target_dir = nvidia_driver_dir();
    if target_dir.join("nv_dispi.inf").is_file() {
        return Ok(target_dir);
    }
    if !crate::specs::command_exists("7z") {
        return Err("7z is required to unpack the NVIDIA 617.42 Windows driver package.".to_string());
    }

    let tmp_dir = std::env::temp_dir().join(format!("winboat-nv617-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed creating temp dir: {e}"))?;
    let exe_path = tmp_dir.join("nvidia-617.42.exe");

    emit_progress(
        app,
        "Downloading Driver",
        &format!("Downloading official NVIDIA {NVIDIA_GUEST_DRIVER_VERSION} WHQL Windows driver..."),
    );
    let dl = Command::new("curl")
        .args(["-fSL", "--retry", "2", NVIDIA_GUEST_DRIVER_URL, "-o"])
        .arg(&exe_path)
        .status()
        .map_err(|e| format!("Failed running curl: {e}"))?;
    if !dl.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!(
            "Failed downloading NVIDIA {NVIDIA_GUEST_DRIVER_VERSION} Windows driver."
        ));
    }

    emit_progress(
        app,
        "Extracting Driver",
        "Unpacking Display.Driver files with 7z...",
    );
    let stage = tmp_dir.join("stage");
    fs::create_dir_all(&stage).map_err(|e| format!("Failed creating stage dir: {e}"))?;
    let ex = Command::new("7z")
        .args(["x", "-y"])
        .arg(format!("-o{}", stage.display()))
        .arg(&exe_path)
        .arg("Display.Driver/*")
        .stdout(Stdio::null())
        .status()
        .map_err(|e| format!("Failed running 7z: {e}"))?;
    if !ex.success() || !stage.join("Display.Driver/nv_dispi.inf").is_file() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("Failed extracting Display.Driver/nv_dispi.inf from NVIDIA installer.".to_string());
    }

    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating driver store dir: {e}"))?;
    }
    let backup = target_dir.with_extension("old");
    let _ = fs::remove_dir_all(&backup);
    if target_dir.exists() {
        let _ = fs::rename(&target_dir, &backup);
    }
    let src_drv = stage.join("Display.Driver");
    if fs::rename(&src_drv, &target_dir).is_err() {
        let cp = Command::new("cp")
            .args(["-a"])
            .arg(&src_drv)
            .arg(&target_dir)
            .status()
            .map_err(|e| format!("Failed copying NVIDIA driver files: {e}"))?;
        if !cp.success() {
            if backup.exists() {
                let _ = fs::rename(&backup, &target_dir);
            }
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err("Failed installing unpacked NVIDIA driver files.".to_string());
        }
    }
    let _ = fs::remove_dir_all(&backup);
    let _ = fs::remove_dir_all(&tmp_dir);
    Ok(target_dir)
}

pub fn install_shared_gpu_runtime(app: Option<&AppHandle>) -> Result<SharedGpuRuntime, String> {
    emit_progress(
        app,
        "Resolving",
        "Looking up latest Guesthouse GPU-PV runtime release...",
    );
    let (tag, archive_url, sums_url) = resolve_latest_guesthouse_release();
    let archive_name = archive_url
        .rsplit('/')
        .next()
        .unwrap_or("guesthouse-x86_64.tar.xz")
        .to_string();

    let tmp_dir = std::env::temp_dir().join(format!("winboat-gh-rt-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed creating temp dir: {e}"))?;
    let archive_path = tmp_dir.join(&archive_name);
    let sums_path = tmp_dir.join("SHA256SUMS");

    emit_progress(
        app,
        "Downloading",
        &format!("Downloading Guesthouse GPU-PV runtime ({tag})..."),
    );
    let dl = Command::new("curl")
        .args(["-fSL", "--retry", "2", &archive_url, "-o"])
        .arg(&archive_path)
        .status()
        .map_err(|e| format!("Failed running curl: {e}"))?;
    if !dl.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("Failed downloading {archive_url}"));
    }

    if let Some(ref s_url) = sums_url {
        let sha_dl = Command::new("curl")
            .args(["-fsSL", s_url, "-o"])
            .arg(&sums_path)
            .status();
        if matches!(sha_dl, Ok(st) if st.success()) {
            emit_progress(app, "Verifying", "Verifying SHA-256 checksum...");
            if let Err(err) = verify_sha256_from_sums(&archive_path, &archive_name, &sums_path) {
                let _ = fs::remove_dir_all(&tmp_dir);
                return Err(err);
            }
        }
    }

    emit_progress(
        app,
        "Extracting",
        "Extracting Guesthouse GPU-PV daemon, QEMU, and display driver...",
    );
    let stage = tmp_dir.join("stage");
    fs::create_dir_all(&stage).map_err(|e| format!("Failed creating stage dir: {e}"))?;

    let ex_status = Command::new("tar")
        .args(["-xJf"])
        .arg(&archive_path)
        .arg("--strip-components=1")
        .arg("-C")
        .arg(&stage)
        .status()
        .map_err(|e| format!("Failed running tar -xJf: {e}"))?;
    if !ex_status.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err("Failed extracting Guesthouse GPU-PV runtime archive.".to_string());
    }

    prune_guesthouse_runtime(&stage);
    fs::write(stage.join("VERSION"), format!("{tag}\n"))
        .map_err(|e| format!("Failed writing VERSION: {e}"))?;

    let target_dir = gpu_runtime_dir();
    if let Some(parent) = target_dir.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating runtime parent: {e}"))?;
    }
    let backup_dir = target_dir.with_extension("old");
    let _ = fs::remove_dir_all(&backup_dir);
    if target_dir.exists() {
        fs::rename(&target_dir, &backup_dir)
            .map_err(|e| format!("Failed rotating old runtime: {e}"))?;
    }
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
            return Err("Failed installing Guesthouse GPU-PV runtime files.".to_string());
        }
    }
    let _ = fs::remove_dir_all(&backup_dir);
    let _ = fs::remove_dir_all(&tmp_dir);

    let gpus = crate::gpu::vulkan::enumerate_host_gpus();
    if gpus.iter().any(|g| g.vendor == GpuVendor::Nvidia) {
        let _ = ensure_nvidia_guest_driver(app)?;
    }

    emit_progress(
        app,
        "Probing",
        "Verifying vmbus-bridge and gpupv-render in Guesthouse QEMU...",
    );
    let runtime = check_prefix(&target_dir, "local");
    if !runtime.installed {
        return Err(format!(
            "Runtime extraction incomplete; missing: {}",
            runtime.missing_items.join(", ")
        ));
    }
    probe_gpupv_qemu(&runtime)?;
    emit_progress(
        app,
        "Completed",
        &format!("Guesthouse GPU-PV runtime ({tag}) installed and verified."),
    );
    Ok(runtime)
}

pub fn read_pci_device_and_revision(bdf: &str) -> Result<(u32, u32, u32), String> {
    let dir = Path::new("/sys/bus/pci/devices").join(bdf);
    let read_hex = |name: &str| -> Result<u32, String> {
        let raw = fs::read_to_string(dir.join(name))
            .map_err(|e| format!("Failed reading {}/{name}: {e}", dir.display()))?;
        let cleaned = raw
            .trim()
            .trim_start_matches("0x")
            .trim_start_matches("0X");
        u32::from_str_radix(cleaned, 16)
            .map_err(|e| format!("Invalid hex in {name} ({raw}): {e}"))
    };
    let dev = read_hex("device")?;
    let rev = read_hex("revision").unwrap_or(0);
    let sub_ven = read_hex("subsystem_vendor").unwrap_or(0);
    let sub_dev = read_hex("subsystem_device").unwrap_or(0);
    let subsys = (sub_dev << 16) | sub_ven;
    Ok((dev, rev, subsys))
}

pub fn build_setup_json(driver_dir: &Path, bdf: &str, device: u32, revision: u32) -> serde_json::Value {
    serde_json::json!({
        "driver_folder": driver_dir.to_string_lossy(),
        "card": {
            "device": device,
            "revision": revision,
            "pci": bdf,
        }
    })
}

pub fn write_nvidia_setup_json(gpu_bdf: &str) -> Result<(u32, u32), String> {
    let drv_dir = nvidia_driver_dir();
    if !drv_dir.join("nv_dispi.inf").is_file() {
        return Err(format!(
            "NVIDIA {NVIDIA_GUEST_DRIVER_VERSION} Windows driver not unpacked yet. Click 'Install Shared GPU Runtime' first."
        ));
    }
    let (dev, rev, subsys) = read_pci_device_and_revision(gpu_bdf)?;
    let path = setup_json_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    let json = build_setup_json(&drv_dir, gpu_bdf, dev, rev);
    fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&json).unwrap()))
        .map_err(|e| format!("Failed writing setup.json: {e}"))?;
    Ok((dev, subsys))
}

fn parse_inf_sections(text: &str) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((sec_name, _)) = rest.split_once(']') {
                let name = sec_name.trim().to_ascii_lowercase();
                if let Some(idx) = found.iter().position(|(n, _)| n == &name) {
                    current = Some(idx);
                } else {
                    found.push((name, Vec::new()));
                    current = Some(found.len() - 1);
                }
                continue;
            }
        }
        if let Some(idx) = current {
            found[idx].1.push(line.to_string());
        }
    }
    found
}

fn section_lines<'a>(sections: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    sections
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, lines)| lines.as_slice())
        .unwrap_or(&[])
}

fn inf_destination_folder(sections: &[(String, Vec<String>)], copy_section: &str) -> Option<&'static str> {
    let dest_lines = section_lines(sections, "destinationdirs");
    let lookup = |wanted: &str| -> Option<String> {
        dest_lines.iter().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            if k.trim().eq_ignore_ascii_case(wanted) {
                let v = v.split(';').next().unwrap_or("");
                let compact: String = v.split_whitespace().collect();
                Some(compact.to_ascii_lowercase())
            } else {
                None
            }
        })
    };
    let code = lookup(copy_section).or_else(|| lookup("defaultdestdir"))?;
    match code.as_str() {
        "11" => Some("System32"),
        "10,syswow64" => Some("SysWOW64"),
        _ => None,
    }
}

pub fn generate_nv_file_list_from_infs(infs: &[String], device_id: u32, subsystem_id: u32) -> String {
    let wanted = format!("pci\\ven_10de&dev_{device_id:04x}");
    let mut best: Option<(u8, String, &[String], Vec<(String, Vec<String>)>)> = None;
    let mut parsed_all = Vec::new();
    for text in infs {
        parsed_all.push(parse_inf_sections(text));
    }

    for sections in &parsed_all {
        let mut candidate: Option<(u8, String)> = None;
        for (sec_name, lines) in sections {
            if !sec_name.starts_with("nvidia_devices.") {
                continue;
            }
            for line in lines {
                let Some((_, rhs)) = line.split_once('=') else {
                    continue;
                };
                let mut parts = rhs.split(',').map(str::trim);
                let Some(install_sec) = parts.next() else {
                    continue;
                };
                let Some(id_raw) = parts.next() else {
                    continue;
                };
                let id = id_raw.to_ascii_lowercase();
                let Some(rest) = id.strip_prefix(&wanted) else {
                    continue;
                };
                let fit = if let Some(after) = rest.strip_prefix("&subsys_") {
                    let sub_hex = after.get(..8).and_then(|d| u32::from_str_radix(d, 16).ok());
                    if sub_hex == Some(subsystem_id) {
                        2
                    } else {
                        0
                    }
                } else if rest.is_empty() || rest.starts_with('&') {
                    1
                } else {
                    continue;
                };
                if candidate
                    .as_ref()
                    .map(|(bf, _)| fit >= *bf)
                    .unwrap_or(true)
                {
                    candidate = Some((fit, install_sec.to_ascii_lowercase()));
                }
            }
        }
        if let Some((fit, sec)) = candidate {
            if best.as_ref().map(|(bf, _, _, _)| fit > *bf).unwrap_or(true) {
                best = Some((fit, sec, &[], sections.clone()));
            }
        }
    }

    let Some((_, install_sec, _, sections)) = best else {
        return String::new();
    };
    let copy_names: Vec<String> = section_lines(&sections, &install_sec)
        .iter()
        .filter_map(|line| {
            let (k, v) = line.split_once('=')?;
            if k.trim().eq_ignore_ascii_case("copyfiles") {
                Some(
                    v.split(',')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty() && !s.starts_with('@'))
                        .collect::<Vec<_>>(),
                )
            } else {
                None
            }
        })
        .flatten()
        .collect();

    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    for cname in copy_names {
        let Some(folder) = inf_destination_folder(&sections, &cname) else {
            continue;
        };
        for line in section_lines(&sections, &cname) {
            let mut cols = line.split(',').map(str::trim);
            let Some(dst_raw) = cols.next() else {
                continue;
            };
            if dst_raw.is_empty() {
                continue;
            }
            let src_raw = cols.next().filter(|s| !s.is_empty()).unwrap_or(dst_raw);
            let key = format!("{folder}\t{src_raw}\t{dst_raw}").to_ascii_lowercase();
            if seen.insert(key) {
                out.push_str(&format!("{folder}\t{src_raw}\t{dst_raw}\n"));
            }
        }
    }
    out
}

pub fn generate_nv_file_list(driver_dir: &Path, device_id: u32, subsystem_id: u32) -> Result<String, String> {
    let mut inf_paths: Vec<PathBuf> = fs::read_dir(driver_dir)
        .map_err(|e| format!("Failed reading {}: {e}", driver_dir.display()))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("inf"))
                .unwrap_or(false)
        })
        .collect();
    inf_paths.sort_by_key(|p| {
        let is_main = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("nv_dispi.inf"))
            .unwrap_or(false);
        (!is_main, p.clone())
    });

    let mut infs = Vec::new();
    for path in inf_paths {
        if let Ok(bytes) = fs::read(&path) {
            infs.push(bytes.iter().map(|&b| char::from(b)).collect::<String>());
        }
    }
    Ok(generate_nv_file_list_from_infs(&infs, device_id, subsystem_id))
}

pub fn probe_host_display_mode(runtime: &SharedGpuRuntime) -> (String, u32) {
    let default_screen = "1920x1080".to_string();
    let default_hz = 144_u32;
    let Some(ref screen_bin) = runtime.screen_binary else {
        return (default_screen, default_hz);
    };
    let Ok(out) = Command::new(screen_bin).arg("--probe-monitors").output() else {
        return (default_screen, default_hz);
    };
    if !out.status.success() {
        return (default_screen, default_hz);
    }
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return (default_screen, default_hz);
    };
    let Some(mon) = json
        .get("monitors")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
    else {
        return (default_screen, default_hz);
    };
    let width = mon.get("width").and_then(|v| v.as_u64()).unwrap_or(1920);
    let height = mon.get("height").and_then(|v| v.as_u64()).unwrap_or(1080);
    let mhz = mon.get("millihertz").and_then(|v| v.as_u64()).unwrap_or(144_000);
    let screen = match (width, height) {
        (w, h) if w >= 3840 && h >= 2160 => "3840x2160",
        (w, h) if w >= 2560 && h >= 1440 => "2560x1440",
        _ => "1920x1080",
    }
    .to_string();
    let hz_raw = ((mhz + 500) / 1000) as u32;
    const RATES: [u32; 6] = [60, 90, 120, 144, 165, 240];
    let refresh_hz = RATES
        .into_iter()
        .min_by_key(|r| r.abs_diff(hz_raw))
        .unwrap_or(default_hz);
    (screen, refresh_hz)
}

pub fn build_guesthouse_machine_json(
    disk_path: &str,
    vars_path: &str,
    cores: u32,
    ram_gib: u64,
    tpm: bool,
    screen: &str,
    refresh_hz: u32,
) -> serde_json::Value {
    serde_json::json!({
        "name": "WinBoat",
        "disk": disk_path,
        "vars": vars_path,
        "cores": cores.max(2),
        "ram_gib": ram_gib.max(4),
        "screen": screen,
        "refresh_hz": refresh_hz.max(30),
        "kind": "windows",
        "tpm": tpm,
        // Off unless asked for: the viewer leaves the clipboard alone without it
        "clipboard": true,
        // Windows keeps its configured size and refresh rate instead of taking the window's
        "window_size_off": true,
    })
}

pub fn write_guesthouse_machine_json(
    disk_path: &str,
    vars_path: &str,
    cores: u32,
    ram_gib: u64,
    tpm: bool,
    screen: &str,
    refresh_hz: u32,
) -> Result<PathBuf, String> {
    let path = guesthouse_machine_json_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    let json =
        build_guesthouse_machine_json(disk_path, vars_path, cores, ram_gib, tpm, screen, refresh_hz);
    let body = serde_json::to_string_pretty(&json)
        .map_err(|e| format!("Failed serializing machine.json: {e}"))?;
    fs::write(&path, format!("{body}\n"))
        .map_err(|e| format!("Failed writing {}: {e}", path.display()))?;
    Ok(path)
}

const INSTALL_DRIVERS_BAT: &str = r#"@echo off
title WinBoat Shared GPU (GPU-PV) Driver Installer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-drivers.ps1"
pause
"#;

const INSTALL_DRIVERS_PS1: &str = r#"param([switch]$Quiet, [switch]$Force)
$ErrorActionPreference = 'Continue'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    exit 0
}

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$GuestDir = Join-Path $Root 'guest'
Write-Host "=== WinBoat Shared GPU Setup (NVIDIA 617.42 + 144Hz Display + PCI Identity) ===" -ForegroundColor Cyan

# 1. Remove any legacy LSW avgpu.sys driver packages so Windows uses native NVIDIA GPU-PV cleanly
Write-Host "[1/6] Checking for legacy avgpu.sys drivers..." -ForegroundColor Yellow
$pnp = (& pnputil.exe /enum-drivers 2>&1) -join "`n"
foreach ($block in ($pnp -split "`n\s*`n")) {
    if ($block -match '(?im):\s*avgpu\.inf\s*$') {
        $m = [regex]::Match($block, '(?im):\s*(oem\d+\.inf)\s*$')
        if ($m.Success) {
            $oem = $m.Groups[1].Value
            Write-Host "      Removing legacy $oem (avgpu.inf)..." -ForegroundColor Yellow
            & pnputil.exe /delete-driver $oem /uninstall /force | Out-Host
        }
    }
}

# 2. Populate HostDriverStore with stock NVIDIA 617.42 Display.Driver files (skip if already installed)
$NvSrc = Join-Path $Root 'nvidia'
$StoreDir = 'C:\Windows\System32\HostDriverStore\FileRepository\nv_dispi.inf_amd64_gpupv'
$NvReady = (Test-Path (Join-Path $StoreDir 'nv_dispi.inf')) -and -not $Force
if ($NvReady) {
    Write-Host "[2/6] NVIDIA 617.42 HostDriverStore already installed (skipping copy)." -ForegroundColor Green
    Write-Host "[3/6] NVIDIA System32/SysWOW64 files already staged (skipping overwrite)." -ForegroundColor Green
} else {
    if (Test-Path (Join-Path $NvSrc 'nv_dispi.inf')) {
        Write-Host "[2/6] Syncing stock NVIDIA 617.42 driver into HostDriverStore..." -ForegroundColor Yellow
        New-Item -ItemType Directory -Force -Path $StoreDir | Out-Null
        & robocopy $NvSrc $StoreDir /E /XO /R:2 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
        attrib -R "$StoreDir\*" /S /D 2>$null
        Write-Host "      HostDriverStore ready." -ForegroundColor Green
    } else {
        Write-Host "      ERROR: nvidia\nv_dispi.inf not found on driver ISO." -ForegroundColor Red
    }

    # 3. Place System32/SysWOW64 files and NVIDIA DRS profile database
    $ListPath = Join-Path $Root 'nv-file-list.txt'
    if ((Test-Path (Join-Path $GuestDir 'nv-files.ps1')) -and (Test-Path $ListPath)) {
        Write-Host "[3/6] Placing NVIDIA System32/SysWOW64 runtime files and DRS profile store..." -ForegroundColor Yellow
        & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $GuestDir 'nv-files.ps1') $ListPath
    }
    if (Test-Path (Join-Path $GuestDir 'nv-profiles.ps1')) {
        & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $GuestDir 'nv-profiles.ps1')
    }
}

# Install Guesthouse's nvapi64.dll shim (replacing any leftover LSW avgpu stub) and repair SysWOW64\nvapi.dll
$NvapiShim = Join-Path $GuestDir 'nvapi64.dll'
$SysNvapi64 = 'C:\Windows\System32\nvapi64.dll'
if (Test-Path -LiteralPath $NvapiShim) {
    $srcLen = (Get-Item -LiteralPath $NvapiShim).Length
    $dstLen = if (Test-Path -LiteralPath $SysNvapi64) { (Get-Item -LiteralPath $SysNvapi64).Length } else { 0 }
    if ($dstLen -ne $srcLen) {
        Get-ChildItem 'C:\Windows\System32' -Filter 'nvapi64.dll.*.old' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $SysNvapi64) {
            Move-Item -LiteralPath $SysNvapi64 -Destination "$SysNvapi64.$([DateTime]::UtcNow.Ticks).old" -Force -ErrorAction SilentlyContinue
        }
        Copy-Item -LiteralPath $NvapiShim -Destination $SysNvapi64 -Force
        Write-Host "      Installed Guesthouse nvapi64.dll shim." -ForegroundColor Green
    }
}
$StoreNvapi32 = Join-Path $StoreDir 'nvapi.dll'
$WowNvapi32 = 'C:\Windows\SysWOW64\nvapi.dll'
if (Test-Path -LiteralPath $StoreNvapi32) {
    $wowVer = if (Test-Path -LiteralPath $WowNvapi32) { (Get-Item -LiteralPath $WowNvapi32).VersionInfo.FileVersion } else { '' }
    if (-not $wowVer) {
        Get-ChildItem 'C:\Windows\SysWOW64' -Filter 'nvapi.dll.*.old' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $WowNvapi32) {
            Move-Item -LiteralPath $WowNvapi32 -Destination "$WowNvapi32.$([DateTime]::UtcNow.Ticks).old" -Force -ErrorAction SilentlyContinue
        }
        Copy-Item -LiteralPath $StoreNvapi32 -Destination $WowNvapi32 -Force
        Write-Host "      Repaired SysWOW64\nvapi.dll from HostDriverStore." -ForegroundColor Green
    }
}

# 4. Install and instantiate root-enumerated GuesthouseDisplay virtual monitor (zero-copy frames.sock)
$DispDir = Join-Path $Root 'display-driver'
$SignScript = Join-Path $DispDir 'sign-and-install.ps1'
if (Test-Path $SignScript) {
    $ExistingDisp = Get-PnpDevice -Class Display -ea 0 | Where-Object {
        $_.Status -eq 'OK' -and ((Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName DEVPKEY_Device_HardwareIds -ea 0).Data -contains 'Root\GuesthouseDisplay')
    }
    if ($ExistingDisp -and -not $Force) {
        Write-Host "[4/6] GuesthouseDisplay virtual monitor already OK (skipping reinstall)." -ForegroundColor Green
    } else {
        Write-Host "[4/6] Installing zero-copy GuesthouseDisplay virtual monitor (1920x1080 @ 144 Hz)..." -ForegroundColor Yellow
        $StageDir = 'C:\ProgramData\WinBoat\idd-install'
        $PkgDir = Join-Path $StageDir 'pkg'
        if (Test-Path $StageDir) { Remove-Item -LiteralPath $StageDir -Recurse -Force -ErrorAction SilentlyContinue }
        New-Item -ItemType Directory -Force -Path $PkgDir | Out-Null
        foreach ($f in 'vdd_settings.xml') {
            $src = Join-Path $DispDir $f
            if (Test-Path $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $StageDir $f) -Force }
        }
        foreach ($f in 'GuesthouseDisplay.dll', 'GuesthouseDisplay.inf', 'GuesthouseDisplay.cat') {
            $src = Join-Path $DispDir $f
            if (Test-Path $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $PkgDir $f) -Force }
        }
        & powershell -NoProfile -ExecutionPolicy Bypass -File $SignScript -Folder $StageDir
    }

    $GhDir = Join-Path $env:ProgramFiles 'Guesthouse'
    $GhIddDir = Join-Path $GhDir 'idd'
    New-Item -ItemType Directory -Force -Path $GhIddDir | Out-Null
    foreach ($f in 'guesthouse-guest.exe', 'console.ps1', 'setmode.ps1') {
        $src = Join-Path $GuestDir $f
        if (Test-Path $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $GhDir $f) -Force }
    }
    foreach ($f in 'take-over-display.ps1', 'install-take-over.ps1') {
        $src = Join-Path $DispDir $f
        if (Test-Path $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $GhIddDir $f) -Force }
    }

    $InstallTakeOver = Join-Path $GhIddDir 'install-take-over.ps1'
    if (Test-Path $InstallTakeOver) {
        & powershell -NoProfile -ExecutionPolicy Bypass -File $InstallTakeOver -Width 1920 -Height 1080 -Hz 144
    }

    # Ensure every console sign-in automatically switches to GuesthouseDisplay @ 1920x1080 144 Hz
    $ConsoleScript = Join-Path $GhDir 'console.ps1'
    if (Test-Path $ConsoleScript) {
        try {
            $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$ConsoleScript`""
            $trigger = New-ScheduledTaskTrigger -AtLogOn
            $principal = New-ScheduledTaskPrincipal -GroupId 'S-1-5-4' -RunLevel Limited
            $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
            Register-ScheduledTask -TaskName 'WinBoat-DisplayTakeOver' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
            Write-Host "      AtLogOn display takeover task ready." -ForegroundColor Green
        } catch {
            Write-Host "      Warning: could not register scheduled task: $($_.Exception.Message)" -ForegroundColor DarkYellow
        }
    }
} else {
    Write-Host "      Warning: display-driver\sign-and-install.ps1 not found on ISO." -ForegroundColor DarkYellow
}

# 5. Stage NVIDIA PCI render identity (10DE:2BFE) so Chromium/Edge/WebGL/games use the RTX GPU instead of CPU
$IdScript = Join-Path $GuestDir 'gpu-identity.ps1'
if (Test-Path $IdScript) {
    Write-Host "[5/6] Staging NVIDIA PCI vendor identity (10DE:2BFE) so browsers & games use GPU..." -ForegroundColor Yellow
    $idOut = & { $vendor = '10DE'; $device = '2BFE'; . $IdScript } 2>&1
    $idOut | Out-Host
} else {
    Write-Host "      Warning: guest\gpu-identity.ps1 not found on ISO." -ForegroundColor DarkYellow
}

# 6. Enable Media Foundation NVENC/NVDEC & RDP policies
Write-Host "[6/6] Optimizing Media Foundation video codecs & RDP policies..." -ForegroundColor Yellow
$CardIdPath = Join-Path $Root 'nv-card-id.txt'
$MfScript = Join-Path $GuestDir 'nv-media-foundation.ps1'
if ((Test-Path $CardIdPath) -and (Test-Path $MfScript)) {
    $cardHex = (Get-Content -LiteralPath $CardIdPath -TotalCount 1 -ErrorAction SilentlyContinue | Out-String).Trim()
    if ($cardHex -match '^[0-9A-Fa-f]{4}$') {
        Write-Host "      Registering NVIDIA Media Foundation hardware video transforms ($cardHex)..." -ForegroundColor Yellow
        & { $card = $cardHex; . $MfScript } 2>&1 | Out-Host
    }
}
$RdpPolicy = 'HKLM:\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services'
New-Item -Path $RdpPolicy -Force | Out-Null
New-ItemProperty -LiteralPath $RdpPolicy -Name 'bEnumerateHWBeforeSW' -PropertyType DWord -Value 1 -Force | Out-Null
New-ItemProperty -LiteralPath $RdpPolicy -Name 'fEnableVirtualizedGraphics' -PropertyType DWord -Value 1 -Force | Out-Null
New-ItemProperty -LiteralPath $RdpPolicy -Name 'AVC444ModePreferred' -PropertyType DWord -Value 1 -Force | Out-Null
New-ItemProperty -LiteralPath $RdpPolicy -Name 'AVCHardwareEncodePreferred' -PropertyType DWord -Value 1 -Force | Out-Null

Write-Host ""
Write-Host "DONE! WinBoat notices this within a minute. Click 'Restart VM' there to finish." -ForegroundColor Green
"#;

fn symlink_or_copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    if dst.exists() {
        let _ = fs::remove_dir_all(dst);
    }
    #[cfg(unix)]
    {
        if std::os::unix::fs::symlink(src, dst).is_ok() {
            return Ok(());
        }
    }
    copy_dir_recursive(src, dst)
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

pub fn build_guest_drivers_iso(
    runtime: &SharedGpuRuntime,
    primary_gpu: Option<&HostGpu>,
    out_iso: &Path,
) -> Result<PathBuf, String> {
    let drv_dir = nvidia_driver_dir();
    if !drv_dir.join("nv_dispi.inf").is_file() {
        return Err(format!(
            "NVIDIA {NVIDIA_GUEST_DRIVER_VERSION} driver files not unpacked yet. Install Shared GPU runtime first."
        ));
    }

    let root = drivers_iso_root_dir();
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).map_err(|e| format!("Failed creating ISO root: {e}"))?;

    // Symlink the 2.8 GB Display.Driver tree and use genisoimage -f (follow symlinks) to avoid duplicating on disk
    symlink_or_copy_dir(&drv_dir, &root.join("nvidia"))?;

    if let Some(ref disp_dir) = runtime.display_driver_dir {
        copy_dir_recursive(Path::new(disp_dir), &root.join("display-driver"))?;
    }
    if let Some(ref guest_dir) = runtime.guest_scripts_dir {
        let gdst = root.join("guest");
        fs::create_dir_all(&gdst).map_err(|e| format!("Failed creating guest dir: {e}"))?;
        for fname in RUNTIME_KEEP_GUEST {
            let src = Path::new(guest_dir).join(fname);
            if src.is_file() {
                let _ = fs::copy(&src, gdst.join(fname));
            }
        }
    }

    if let Some(gpu) = primary_gpu {
        if let Some(ref bdf) = gpu.pci_bdf {
            if let Ok((dev, _rev, subsys)) = read_pci_device_and_revision(bdf) {
                let _ = fs::write(root.join("nv-card-id.txt"), format!("{dev:04X}\n"));
                if let Ok(list) = generate_nv_file_list(&drv_dir, dev, subsys) {
                    let _ = fs::write(root.join("nv-file-list.txt"), list);
                }
            }
        }
    }

    fs::write(root.join("install-drivers.bat"), INSTALL_DRIVERS_BAT)
        .map_err(|e| format!("Failed writing install-drivers.bat: {e}"))?;
    fs::write(root.join("install-drivers.ps1"), INSTALL_DRIVERS_PS1)
        .map_err(|e| format!("Failed writing install-drivers.ps1: {e}"))?;

    let tmp_iso = out_iso.with_extension("iso.tmp");
    let _ = fs::remove_file(&tmp_iso);
    let iso_tool = if crate::specs::command_exists("genisoimage") {
        Some("genisoimage")
    } else if crate::specs::command_exists("mkisofs") {
        Some("mkisofs")
    } else {
        None
    };

    if let Some(tool) = iso_tool {
        let out = Command::new(tool)
            .args([
                "-iso-level",
                "3",
                "-J",
                "-r",
                "-f",
                "-V",
                "WINBOAT_DRV",
                "-o",
            ])
            .arg(&tmp_iso)
            .arg(&root)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Failed running {tool}: {e}"))?;
        if !out.status.success() {
            let _ = fs::remove_file(&tmp_iso);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let tail = stderr.lines().rev().take(6).collect::<Vec<_>>();
            let tail_msg = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
            return Err(format!(
                "{tool} failed building driver ISO ({}): {tail_msg}",
                out.status
            ));
        }
        fs::rename(&tmp_iso, out_iso)
            .map_err(|e| format!("Failed moving driver ISO into place: {e}"))?;
    } else {
        build_iso_from_dir(&root, out_iso, "WINBOAT_DRV")?;
    }

    Ok(out_iso.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_window_base_for_39_and_48_bit_hosts() {
        assert_eq!(window_base_for(39), 0x40_0000_0000);
        assert_eq!(window_base_for(40), 0x80_0000_0000);
        assert_eq!(window_base_for(46), 0x100_0000_0000);
        assert_eq!(window_base_for(48), 0x100_0000_0000);
    }

    #[test]
    fn install_drivers_bat_title_has_no_unescaped_ampersand() {
        let title_line = INSTALL_DRIVERS_BAT
            .lines()
            .find(|l| l.starts_with("title "))
            .expect("title line missing");
        assert!(!title_line.contains('&'));
    }

    #[test]
    fn selects_latest_guesthouse_release_or_falls_back() {
        let (tag, url, sums) = select_guesthouse_release(None);
        assert_eq!(tag, GUESTHOUSE_FALLBACK_TAG);
        assert_eq!(url, GUESTHOUSE_FALLBACK_URL);
        assert_eq!(sums.as_deref(), Some(GUESTHOUSE_FALLBACK_SUMS_URL));

        let (tag2, url2, _) = select_guesthouse_release(Some((
            "v0.26.0".to_string(),
            "https://example.invalid/guesthouse-0.26.0-x86_64.tar.xz".to_string(),
            Some("https://example.invalid/SHA256SUMS".to_string()),
        )));
        assert_eq!(tag2, "v0.26.0");
        assert!(url2.contains("0.26.0"));
    }

    #[test]
    fn builds_setup_json_matching_guesthouse_schema() {
        let val = build_setup_json(Path::new("/store/driver"), "0000:01:00.0", 0x28e0, 0xa1);
        assert_eq!(val["driver_folder"], "/store/driver");
        assert_eq!(val["card"]["device"], 0x28e0);
        assert_eq!(val["card"]["revision"], 0xa1);
        assert_eq!(val["card"]["pci"], "0000:01:00.0");
    }

    #[test]
    fn parses_nv_file_list_from_inf_for_matching_device() {
        let inf = r#"[DestinationDirs]
DefaultDestDir = 11
NVWMI_InstallDir = 13
sys_files = 11
wow_files = 10, SysWOW64

[NVIDIA_Devices.NTamd64.10.0...26200]
%DEV% = SectionA, PCI\VEN_10DE&DEV_28E0

[SectionA]
CopyFiles = NVWMI_InstallDir
CopyFiles = sys_files
CopyFiles = wow_files

[NVWMI_InstallDir]
nvWmi64.dll

[sys_files]
nvapi64.dll
nvcuda64.dll,nvcuda_loader64.dll

[wow_files]
nvapi.dll
"#;
        let out = generate_nv_file_list_from_infs(&[inf.to_string()], 0x28e0, 0);
        assert!(out.contains("System32\tnvapi64.dll\tnvapi64.dll\n"));
        assert!(out.contains("System32\tnvcuda_loader64.dll\tnvcuda64.dll\n"));
        assert!(out.contains("SysWOW64\tnvapi.dll\tnvapi.dll\n"));
        assert!(!out.contains("nvWmi64.dll"));
    }

    #[test]
    fn builds_machine_json_matching_guesthouse_schema() {
        let val = build_guesthouse_machine_json(
            "/home/user/win.qcow2",
            "/home/user/OVMF_VARS.fd",
            16,
            7,
            true,
            "1920x1080",
            144,
        );
        assert_eq!(val["name"], "WinBoat");
        assert_eq!(val["disk"], "/home/user/win.qcow2");
        assert_eq!(val["vars"], "/home/user/OVMF_VARS.fd");
        assert_eq!(val["cores"], 16);
        assert_eq!(val["ram_gib"], 7);
        assert_eq!(val["screen"], "1920x1080");
        assert_eq!(val["refresh_hz"], 144);
        assert_eq!(val["kind"], "windows");
        assert_eq!(val["tpm"], true);
        assert_eq!(val["clipboard"], true);
        assert_eq!(val["window_size_off"], true);
        assert_eq!(val.as_object().unwrap().len(), 11);
    }

    #[test]
    fn install_drivers_ps1_sets_up_zero_copy_display_and_policies() {
        assert!(INSTALL_DRIVERS_PS1.contains("sign-and-install.ps1"));
        assert!(INSTALL_DRIVERS_PS1.contains("pkg"));
        assert!(INSTALL_DRIVERS_PS1.contains("take-over"));
        assert!(INSTALL_DRIVERS_PS1.contains("gpu-identity.ps1"));
        assert!(INSTALL_DRIVERS_PS1.contains("10DE"));
        assert!(INSTALL_DRIVERS_PS1.contains("2BFE"));
        // It forces the flip model on every program, which turns transparent windows black
        assert!(!INSTALL_DRIVERS_PS1.contains("window-speed.ps1"));
        assert!(INSTALL_DRIVERS_PS1.contains("nv-media-foundation.ps1"));
        assert!(INSTALL_DRIVERS_PS1.contains("nv-card-id.txt"));
        assert!(INSTALL_DRIVERS_PS1.contains("nvapi64.dll"));
        assert!(INSTALL_DRIVERS_PS1.contains("bEnumerateHWBeforeSW"));
    }

    #[test]
    fn prune_guesthouse_runtime_keeps_only_minimal_engine() {
        let dir = std::env::temp_dir().join(format!("winboat-prune-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("qemu")).unwrap();
        fs::create_dir_all(dir.join("display-driver")).unwrap();
        fs::create_dir_all(dir.join("guest/extra-dir")).unwrap();
        fs::create_dir_all(dir.join("recipes")).unwrap();
        fs::write(dir.join("guesthouse-daemon"), b"d").unwrap();
        fs::write(dir.join("guesthouse-screen"), b"s").unwrap();
        fs::write(dir.join("guesthouse"), b"app").unwrap();
        fs::write(dir.join("guest/gpu-identity.ps1"), b"id").unwrap();
        fs::write(dir.join("guest/unused.ps1"), b"x").unwrap();
        for name in clipboard_guest_files() {
            fs::write(dir.join("guest").join(name), b"c").unwrap();
        }

        prune_guesthouse_runtime(&dir);

        assert!(missing_clipboard_files(&dir.join("guest")).is_empty());
        assert!(dir.join("guesthouse-daemon").exists());
        assert!(dir.join("guesthouse-screen").exists());
        assert!(dir.join("qemu").exists());
        assert!(dir.join("display-driver").exists());
        assert!(dir.join("guest/gpu-identity.ps1").exists());
        assert!(!dir.join("guesthouse").exists());
        assert!(!dir.join("recipes").exists());
        assert!(!dir.join("guest/unused.ps1").exists());
        assert!(!dir.join("guest/extra-dir").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
