//! Keeps the programs inside Windows current: WinBoat's own guest server, and for the shared GPU
//! desktop Guesthouse's guest tools. The desktop viewer reaches Windows through the agent in those
//! tools, so without them its clipboard does nothing.

use base64::Engine;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::constants::{guesthouse_agent_token_path, guest_api_url};
use crate::gpu::runtime::{detect_shared_gpu_runtime, SharedGpuRuntime};
use crate::guest::{
    guest_gpu_drivers_sync, guest_health_sync, guest_version_sync, push_guest_update_sync, read_token,
};

/// Kept in the guest. Guesthouse's own app sends the same list at each start.
const INSTALLED_FILES: &[&str] = &[
    "guesthouse-guest.exe",
    "session.ps1",
    "helper-link.ps1",
    "console.ps1",
    "handover.ps1",
    "uninstall.ps1",
];
/// Run once by the install.
const INSTALL_SCRIPTS: &[&str] = &["guest-rights.ps1", "guest-tools.ps1"];
/// Read by the viewer on the host, which sends them to the agent.
const VIEWER_SCRIPTS: &[&str] = &["helper-start.ps1", "helper-stop.ps1", "clipboard-ask.ps1"];

/// The files of the runtime's `guest` folder that the desktop clipboard needs.
pub fn clipboard_guest_files() -> impl Iterator<Item = &'static str> {
    INSTALLED_FILES
        .iter()
        .chain(INSTALL_SCRIPTS)
        .chain(VIEWER_SCRIPTS)
        .copied()
}

/// Which of them a runtime lacks. WinBoat v0.11.0 pruned them when it first installed a runtime.
pub fn missing_clipboard_files(guest_dir: &Path) -> Vec<String> {
    clipboard_guest_files()
        .filter(|name| !guest_dir.join(name).is_file())
        .map(|name| format!("guest/{name}"))
        .collect()
}

/// The secret shared by the viewer and the agent, made the first time.
pub fn ensure_agent_token(path: &Path) -> Result<String, String> {
    let describe = |e: std::io::Error| format!("Failed preparing {}: {e}", path.display());
    let existing = fs::read_to_string(path).unwrap_or_default();
    if !existing.trim().is_empty() {
        return Ok(existing.trim().to_string());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(describe)?;
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    let _ = fs::remove_file(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(describe)?;
    writeln!(file, "{token}").map_err(describe)?;
    Ok(token)
}

/// The request body of the guest server's `/guest-tools`.
pub fn build_tools_bundle(
    guest_dir: &Path,
    display_driver_dir: Option<&Path>,
    version: &str,
    token: &str,
) -> Result<serde_json::Value, String> {
    let encode = |path: &Path| -> Result<String, String> {
        fs::read(path)
            .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes))
            .map_err(|e| format!("Failed reading {}: {e}", path.display()))
    };
    let group = |names: &[&str]| -> Result<BTreeMap<String, String>, String> {
        names
            .iter()
            .map(|name| Ok((name.to_string(), encode(&guest_dir.join(name))?)))
            .collect()
    };
    let mut refresh = BTreeMap::new();
    let refreshed = [
        ("setmode.ps1", Some(guest_dir.join("setmode.ps1"))),
        (
            "idd/take-over-display.ps1",
            display_driver_dir.map(|dir| dir.join("take-over-display.ps1")),
        ),
    ];
    for (name, path) in refreshed {
        if let Some(path) = path.filter(|p| p.is_file()) {
            refresh.insert(name.to_string(), encode(&path)?);
        }
    }
    Ok(serde_json::json!({
        "version": version.trim().trim_start_matches('v'),
        "token": token,
        "scripts": group(INSTALL_SCRIPTS)?,
        "files": group(INSTALLED_FILES)?,
        "refresh": refresh,
    }))
}

#[derive(Debug, PartialEq, Eq)]
pub enum ToolsAnswer {
    Ready,
    /// Windows is moving the agent to a new program, after which the tools are sent once more.
    HandingOver,
    Failed,
}

/// Reads the first words of what Guesthouse's `guest-tools.ps1` said.
pub fn read_tools_answer(line: &str) -> ToolsAnswer {
    let begins = |words: &[&str]| words.iter().any(|w| line.trim_start().starts_with(w));
    if begins(&["tools installed", "tools current", "tools newer", "agent updated"]) {
        ToolsAnswer::Ready
    } else if begins(&["handing over", "handover running"]) {
        ToolsAnswer::HandingOver
    } else {
        ToolsAnswer::Failed
    }
}

/// Whether version `a.b.c` comes before the other. Anything else is never older.
pub fn is_older_version(version: &str, than: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> {
        let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
        let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
        parts.filter(|p| p.len() == 3)
    };
    matches!((parse(version), parse(than)), (Some(a), Some(b)) if a < b)
}

enum SendError {
    /// The guest server is from before it could install the tools.
    Unsupported,
    Other(String),
}

#[derive(Deserialize)]
struct ToolsResponse {
    result: String,
}

fn send_tools(bundle: &serde_json::Value) -> Result<String, SendError> {
    let mut req = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(2))
        .timeout(Duration::from_secs(200))
        .build()
        .post(&format!("{}/guest-tools", guest_api_url()));
    if let Some(tok) = read_token() {
        req = req.set("Authorization", &format!("Bearer {tok}"));
    }
    match req.send_json(bundle) {
        Ok(resp) => resp
            .into_json::<ToolsResponse>()
            .map(|r| r.result)
            .map_err(|e| SendError::Other(format!("guest tools answer: {e}"))),
        Err(ureq::Error::Status(404 | 405, _)) => Err(SendError::Unsupported),
        Err(ureq::Error::Status(code, resp)) => Err(SendError::Other(format!(
            "guest server said {code}: {}",
            resp.into_string().unwrap_or_default().trim()
        ))),
        Err(e) => Err(SendError::Other(e.to_string())),
    }
}

fn update_guest_server(zip: &Path) -> Result<(), String> {
    push_guest_update_sync(zip)?;
    let end = Instant::now() + Duration::from_secs(30);
    while !guest_health_sync() {
        if Instant::now() >= end {
            return Err("The guest server did not come back after its update.".to_string());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

/// How one round of [`keep_guest_current`] went.
#[derive(Debug, Default)]
pub struct Upkeep {
    /// For the log.
    pub notes: Vec<String>,
    /// Another round is needed.
    pub again: bool,
}

/// Brings the guest server to this app's version and, with the shared GPU, Guesthouse's guest tools
/// to the runtime's. `update_zip` is the guest server this app came with, if it has one.
pub fn keep_guest_current(update_zip: Option<&Path>, shared_gpu: bool) -> Result<Upkeep, String> {
    let app_version = env!("CARGO_PKG_VERSION");
    let mut upkeep = Upkeep::default();
    let mut updated = false;

    let guest = guest_version_sync()?;
    if let Some(zip) = update_zip.filter(|_| is_older_version(&guest.version, app_version)) {
        update_guest_server(zip)?;
        updated = true;
        upkeep
            .notes
            .push(format!("Guest server updated from {} to {app_version}.", guest.version));
    }
    // The same version number can be an earlier build that lacks the newest call
    if let Some(zip) = update_zip.filter(|_| !updated) {
        if matches!(guest_gpu_drivers_sync(), Ok(None)) {
            update_guest_server(zip)?;
            upkeep.notes.push("Guest server replaced by this app's.".to_string());
        }
    }
    if !shared_gpu {
        return Ok(upkeep);
    }

    let runtime: SharedGpuRuntime = detect_shared_gpu_runtime();
    let guest_dir = runtime
        .guest_scripts_dir
        .as_deref()
        .map(Path::new)
        .ok_or_else(|| "The shared GPU runtime has no guest folder.".to_string())?;
    let missing = missing_clipboard_files(guest_dir);
    if !missing.is_empty() {
        return Err(format!(
            "Desktop clipboard is off: the shared GPU runtime lacks {}. Reinstall the runtime in Configuration.",
            missing.join(", ")
        ));
    }
    let token = ensure_agent_token(&guesthouse_agent_token_path())?;
    let bundle = build_tools_bundle(
        guest_dir,
        runtime.display_driver_dir.as_deref().map(Path::new),
        runtime.version.as_deref().unwrap_or_default(),
        &token,
    )?;

    let said = send_tools(&bundle).map_err(|e| match e {
        SendError::Unsupported => {
            "Desktop clipboard is off: the guest server is too old and this app has no newer one to send."
                .to_string()
        }
        SendError::Other(why) => format!("Guest tools were not installed: {why}"),
    })?;
    match read_tools_answer(&said) {
        ToolsAnswer::Ready => {}
        ToolsAnswer::HandingOver => upkeep.again = true,
        ToolsAnswer::Failed => return Err(format!("Guest tools were not installed: {said}")),
    }
    upkeep.notes.push(format!("Guest tools: {said}"));
    Ok(upkeep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("winboat-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn agent_token_is_private_and_kept() {
        let dir = scratch("agent-token");
        let path = dir.join("machine/guest.token");
        let token = ensure_agent_token(&path).unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(ensure_agent_token(&path).unwrap(), token);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_has_every_installed_file_and_only_refreshes_what_exists() {
        let dir = scratch("tools-bundle");
        assert_eq!(missing_clipboard_files(&dir).len(), clipboard_guest_files().count());
        for name in clipboard_guest_files() {
            fs::write(dir.join(name), name).unwrap();
        }
        assert!(missing_clipboard_files(&dir).is_empty());

        let bundle = build_tools_bundle(&dir, Some(&dir), "v0.25.0\n", "t").unwrap();
        assert_eq!(bundle["version"], "0.25.0");
        assert_eq!(bundle["files"].as_object().unwrap().len(), INSTALLED_FILES.len());
        assert_eq!(bundle["scripts"].as_object().unwrap().len(), INSTALL_SCRIPTS.len());
        assert!(bundle["refresh"].as_object().unwrap().is_empty());
        assert_eq!(bundle["files"]["session.ps1"], "c2Vzc2lvbi5wczE=");

        fs::write(dir.join("take-over-display.ps1"), "x").unwrap();
        let bundle = build_tools_bundle(&dir, Some(&dir), "0.25.0", "t").unwrap();
        assert!(bundle["refresh"]["idd/take-over-display.ps1"].is_string());

        fs::remove_file(dir.join("session.ps1")).unwrap();
        assert!(build_tools_bundle(&dir, None, "0.25.0", "t").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_what_the_tools_said() {
        assert_eq!(read_tools_answer("tools installed; notes (agent 12)"), ToolsAnswer::Ready);
        assert_eq!(read_tools_answer("agent updated (agent 12)"), ToolsAnswer::Ready);
        assert_eq!(read_tools_answer("handing over (agent 12)"), ToolsAnswer::HandingOver);
        assert_eq!(read_tools_answer("FAILED: disk full (agent 12)"), ToolsAnswer::Failed);
        assert_eq!(read_tools_answer(""), ToolsAnswer::Failed);
    }

    #[test]
    fn only_older_guest_servers_are_updated() {
        assert!(is_older_version("0.9.5", "0.11.0"));
        assert!(is_older_version("0.11.0", "0.11.1"));
        assert!(!is_older_version("0.11.0", "0.11.0"));
        assert!(!is_older_version("0.12.0", "0.11.0"));
        assert!(!is_older_version("dev", "0.11.0"));
    }
}
