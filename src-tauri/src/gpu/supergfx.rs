use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::specs::command_exists;

const SUPERGFXD_CONF_PATH: &str = "/etc/supergfxd.conf";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum GfxMode {
    Hybrid,
    Integrated,
    Vfio,
    AsusMuxDgpu,
    AsusEgpu,
    NvidiaNoModeset,
    None,
    Unknown(String),
}

impl GfxMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hybrid" => Self::Hybrid,
            "integrated" => Self::Integrated,
            "vfio" => Self::Vfio,
            "asusmuxdgpu" | "asus_mux_dgpu" => Self::AsusMuxDgpu,
            "asusegpu" | "asus_egpu" => Self::AsusEgpu,
            "nvidianomodeset" | "nvidia_no_modeset" => Self::NvidiaNoModeset,
            "none" => Self::None,
            other => Self::Unknown(other.to_string()),
        }
    }

    pub fn cli_name(&self) -> &str {
        match self {
            Self::Hybrid => "Hybrid",
            Self::Integrated => "Integrated",
            Self::Vfio => "Vfio",
            Self::AsusMuxDgpu => "AsusMuxDgpu",
            Self::AsusEgpu => "AsusEgpu",
            Self::NvidiaNoModeset => "NvidiaNoModeset",
            Self::None => "None",
            Self::Unknown(s) => s.as_str(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupergfxConfigAudit {
    pub exists: bool,
    pub vfio_enable: bool,
    pub vfio_save: bool,
    pub hotplug_type: Option<String>,
    pub always_reboot: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SupergfxStatus {
    pub installed: bool,
    pub daemon_running: bool,
    pub current_mode: GfxMode,
    pub supported_modes: Vec<GfxMode>,
    pub pending_mode: Option<GfxMode>,
    pub pending_action: Option<String>,
    pub power_status: Option<String>,
    pub logout_required: bool,
    pub config_audit: SupergfxConfigAudit,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SwitchModeResult {
    pub ok: bool,
    pub outcome: String,
    pub message: String,
    pub logout_required: bool,
    pub reboot_required: bool,
}

pub fn recommended_supergfxd_conf() -> String {
    r#"{
  "mode": "Vfio",
  "vfio_enable": true,
  "vfio_save": true,
  "always_reboot": false,
  "no_logind": false,
  "logout_timeout_s": 180,
  "hotplug_type": "None"
}"#
    .to_string()
}

pub fn audit_supergfxd_conf(path: &Path, is_asus_host: bool) -> SupergfxConfigAudit {
    if !path.exists() {
        return SupergfxConfigAudit {
            exists: false,
            vfio_enable: false,
            vfio_save: false,
            hotplug_type: None,
            always_reboot: false,
            warnings: vec![format!(
                "{} not found. Create it with \"mode\": \"Vfio\", \"vfio_enable\": true, and \"hotplug_type\": \"None\".",
                path.display()
            )],
        };
    }

    let Ok(raw) = fs::read_to_string(path) else {
        return SupergfxConfigAudit {
            exists: true,
            vfio_enable: false,
            vfio_save: false,
            hotplug_type: None,
            always_reboot: false,
            warnings: vec![format!("Unable to read {}", path.display())],
        };
    };

    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return SupergfxConfigAudit {
            exists: true,
            vfio_enable: false,
            vfio_save: false,
            hotplug_type: None,
            always_reboot: false,
            warnings: vec![format!("Invalid JSON in {}", path.display())],
        };
    };

    let vfio_enable = val
        .get("vfio_enable")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let vfio_save = val
        .get("vfio_save")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let always_reboot = val
        .get("always_reboot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let hotplug_type = val
        .get("hotplug_type")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let mut warnings = Vec::new();
    if !vfio_enable {
        warnings.push("vfio_enable is false in /etc/supergfxd.conf; supergfxctl will refuse VFIO mode.".to_string());
    }
    if always_reboot {
        warnings.push("always_reboot is true; switching modes will require a full reboot instead of instant switch.".to_string());
    }
    if !is_asus_host {
        if let Some(ref hp) = hotplug_type {
            if hp.eq_ignore_ascii_case("asus") {
                warnings.push("Non-ASUS laptop detected with hotplug_type=\"Asus\"; set \"hotplug_type\": \"None\" in /etc/supergfxd.conf.".to_string());
            } else if hp.eq_ignore_ascii_case("std") {
                warnings.push("Non-ASUS laptop with hotplug_type=\"Std\" may bounce PCIe slot power or black-screen Wayland on live switch; prefer \"hotplug_type\": \"None\" with boot-time VFIO.".to_string());
            }
        }
    }

    SupergfxConfigAudit {
        exists: true,
        vfio_enable,
        vfio_save,
        hotplug_type,
        always_reboot,
        warnings,
    }
}

pub fn is_asus_dmi() -> bool {
    fs::read_to_string("/sys/class/dmi/id/sys_vendor")
        .ok()
        .map(|v| v.to_ascii_lowercase().contains("asus"))
        .unwrap_or(false)
}

pub fn parse_supported_modes(raw: &str) -> Vec<GfxMode> {
    let trimmed = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    trimmed
        .split([',', ' ', '\n'])
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .map(GfxMode::parse)
        .collect()
}

fn run_supergfxctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("supergfxctl")
        .args(args)
        .output()
        .map_err(|e| format!("Failed to run supergfxctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() { stderr } else { stdout })
    } else {
        let combined = [stdout, stderr]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        Err(if combined.is_empty() {
            format!("supergfxctl exited with status {}", out.status)
        } else {
            combined
        })
    }
}

pub fn query_supergfx_status() -> SupergfxStatus {
    let config_audit = audit_supergfxd_conf(Path::new(SUPERGFXD_CONF_PATH), is_asus_dmi());
    if !command_exists("supergfxctl") {
        return SupergfxStatus {
            installed: false,
            daemon_running: false,
            current_mode: GfxMode::None,
            supported_modes: Vec::new(),
            pending_mode: None,
            pending_action: None,
            power_status: None,
            logout_required: false,
            config_audit,
            error: Some("supergfxctl is not installed on this system.".to_string()),
        };
    }

    let current_res = run_supergfxctl(&["-g"]);
    let (daemon_running, current_mode, error) = match current_res {
        Ok(out) => (true, GfxMode::parse(&out), None),
        Err(err) => (false, GfxMode::Unknown("Unavailable".to_string()), Some(err)),
    };

    let supported_modes = if daemon_running {
        run_supergfxctl(&["-s"])
            .map(|s| parse_supported_modes(&s))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let pending_mode = if daemon_running {
        run_supergfxctl(&["--pend-mode"])
            .ok()
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown") && !s.eq_ignore_ascii_case("none"))
            .map(|s| GfxMode::parse(&s))
    } else {
        None
    };

    let pending_action = if daemon_running {
        run_supergfxctl(&["--pend-action"])
            .ok()
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("no action required"))
    } else {
        None
    };

    let logout_required = pending_action
        .as_deref()
        .map(|a| a.to_ascii_lowercase().contains("logout"))
        .unwrap_or(false);

    let power_status = if daemon_running {
        run_supergfxctl(&["-S"]).ok().filter(|s| !s.is_empty())
    } else {
        None
    };

    SupergfxStatus {
        installed: true,
        daemon_running,
        current_mode,
        supported_modes,
        pending_mode,
        pending_action,
        power_status,
        logout_required,
        config_audit,
        error,
    }
}

pub fn parse_switch_output(raw: &str, ok: bool) -> SwitchModeResult {
    let lower = raw.to_ascii_lowercase();
    let logout_required = lower.contains("logout required");
    let reboot_required = lower.contains("reboot required");

    if !ok {
        let outcome = if lower.contains("integrated") && lower.contains("first") {
            "integrated_required_first"
        } else if lower.contains("disabled in config") {
            "config_vfio_disabled"
        } else {
            "error"
        };
        return SwitchModeResult {
            ok: false,
            outcome: outcome.to_string(),
            message: raw.to_string(),
            logout_required,
            reboot_required,
        };
    }

    let outcome = if logout_required {
        "logout_required"
    } else if reboot_required {
        "reboot_required"
    } else {
        "switched"
    };

    SwitchModeResult {
        ok: true,
        outcome: outcome.to_string(),
        message: if raw.is_empty() {
            "Mode switched successfully.".to_string()
        } else {
            raw.to_string()
        },
        logout_required,
        reboot_required,
    }
}

pub fn switch_mode(target: GfxMode) -> SwitchModeResult {
    if !command_exists("supergfxctl") {
        return SwitchModeResult {
            ok: false,
            outcome: "not_installed".to_string(),
            message: "supergfxctl is not installed.".to_string(),
            logout_required: false,
            reboot_required: false,
        };
    }
    match run_supergfxctl(&["-m", target.cli_name()]) {
        Ok(out) => parse_switch_output(&out, true),
        Err(err) => parse_switch_output(&err, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parse_modes_and_switch_output() {
        let modes = parse_supported_modes("[Integrated, Hybrid, Vfio]");
        assert_eq!(
            modes,
            vec![GfxMode::Integrated, GfxMode::Hybrid, GfxMode::Vfio]
        );

        let logout = parse_switch_output("Required user action is: Logout required to complete mode change", true);
        assert!(logout.ok);
        assert!(logout.logout_required);
        assert_eq!(logout.outcome, "logout_required");

        let disabled = parse_switch_output("GFX fail: Can not switch to vfio mode if disabled in config file", false);
        assert!(!disabled.ok);
        assert_eq!(disabled.outcome, "config_vfio_disabled");
    }

    #[test]
    fn audit_supergfxd_conf_catches_non_asus_warnings() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("winboat-sgfx-{nonce}.conf"));
        fs::write(
            &path,
            r#"{"mode":"Hybrid","vfio_enable":false,"vfio_save":false,"always_reboot":true,"hotplug_type":"Asus"}"#,
        )
        .unwrap();

        let audit = audit_supergfxd_conf(&path, false);
        assert!(audit.exists);
        assert!(!audit.vfio_enable);
        assert_eq!(audit.warnings.len(), 3);

        fs::write(
            &path,
            r#"{"mode":"Vfio","vfio_enable":true,"vfio_save":true,"always_reboot":false,"hotplug_type":"None"}"#,
        )
        .unwrap();
        let clean = audit_supergfxd_conf(&path, false);
        assert!(clean.warnings.is_empty());

        fs::write(
            &path,
            r#"{"mode":"Integrated","vfio_enable":true,"vfio_save":true,"always_reboot":false,"hotplug_type":"Std"}"#,
        )
        .unwrap();
        let std_warn = audit_supergfxd_conf(&path, false);
        assert_eq!(std_warn.warnings.len(), 1);

        let _ = fs::remove_file(&path);
    }
}
