use std::process::{Command, Stdio};

use crate::config::{log_line, AppConfig, MultiMonitorMode};
use crate::constants::{winboat_log_path, HOST_RDP_PORT, HOST_VNC_PORT};

#[derive(Debug, Clone)]
pub struct FreeRdpInstallation {
    pub bin: String,
    pub prefix_args: Vec<String>,
}

impl FreeRdpInstallation {
    pub fn display(&self) -> String {
        if self.prefix_args.is_empty() {
            self.bin.clone()
        } else {
            format!("{} {}", self.bin, self.prefix_args.join(" "))
        }
    }
}

pub fn find_freerdp() -> Option<FreeRdpInstallation> {
    let candidates: &[(&str, &[&str])] = &[
        ("xfreerdp3", &[]),
        ("xfreerdp", &[]),
        ("wlfreerdp3", &[]),
        ("wlfreerdp", &[]),
        ("flatpak", &["run", "--command=xfreerdp", "com.freerdp.FreeRDP"]),
    ];

    for (bin, prefix) in candidates {
        let mut cmd = Command::new(bin);
        cmd.args(*prefix).arg("--version");
        if let Ok(out) = cmd.output() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stdout.contains("version 3.") || stderr.contains("version 3.") {
                return Some(FreeRdpInstallation {
                    bin: (*bin).to_string(),
                    prefix_args: prefix.iter().map(|s| (*s).to_string()).collect(),
                });
            }
        }
    }
    None
}

pub fn build_desktop_freerdp_args(config: &AppConfig) -> Vec<String> {
    let stock = [
        "/cert:ignore",
        "+clipboard",
        "/audio-mode:1",
        "/microphone:sys:pulse",
        "/floatbar",
        "/gfx:AVC444:on",
        "/rfx",
        "/network:auto",
        "/compression",
        "/sec:tls",
    ];

    let replacements: Vec<_> = config
        .rdp
        .rdp_args
        .iter()
        .filter(|a| a.is_replacement)
        .collect();
    let additions: Vec<String> = config
        .rdp
        .rdp_args
        .iter()
        .filter(|a| !a.is_replacement && !a.new_arg.trim().is_empty())
        .map(|a| a.new_arg.clone())
        .collect();

    let mut combined: Vec<String> = stock
        .iter()
        .map(|orig| {
            if let Some(rep) = replacements
                .iter()
                .find(|r| r.original.as_deref().map(str::trim) == Some(*orig))
            {
                rep.new_arg.clone()
            } else {
                (*orig).to_string()
            }
        })
        .collect();
    for arg in additions {
        if !combined.contains(&arg) {
            combined.push(arg);
        }
    }

    let mut args = vec![
        format!("/u:{}", config.vm.username),
        format!("/p:{}", config.vm.password),
        "/v:127.0.0.1".to_string(),
        format!("/port:{HOST_RDP_PORT}"),
    ];
    args.extend(combined);
    args.push("+f".to_string());
    args.push("/dynamic-resolution".to_string());

    match config.rdp.multi_monitor {
        MultiMonitorMode::Span => args.push("+span".to_string()),
        MultiMonitorMode::MultiMon => args.push("/multimon".to_string()),
        MultiMonitorMode::None => {}
    }
    if config.rdp.smartcard_enabled {
        args.push("/smartcard".to_string());
    }
    args.push(format!("/scale:{}", config.rdp.scale));

    args.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

pub fn open_vnc_console() -> Result<(), String> {
    let target = format!("127.0.0.1:{HOST_VNC_PORT}");
    let vnc_url = format!("vnc://{target}");
    let viewers: &[(&str, Vec<String>)] = &[
        ("vncviewer", vec!["-Maximize=1".to_string(), target.clone()]),
        ("remote-viewer", vec![vnc_url.clone()]),
        ("remmina", vec!["-c".to_string(), vnc_url.clone()]),
        (
            "wlvncc",
            vec!["127.0.0.1".to_string(), HOST_VNC_PORT.to_string()],
        ),
    ];
    for (viewer, viewer_args) in viewers {
        if crate::specs::command_exists(viewer) {
            Command::new(viewer)
                .args(viewer_args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Failed launching {viewer}: {e}"))?;
            return Ok(());
        }
    }

    Command::new("xdg-open")
        .arg(vnc_url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening VNC URL: {e}"))?;
    Ok(())
}

pub fn open_windows_desktop(config: &AppConfig) -> Result<(), String> {
    let install = find_freerdp()
        .ok_or_else(|| "FreeRDP 3.x (xfreerdp3 / wlfreerdp3) not found on system.".to_string())?;
    let args = build_desktop_freerdp_args(config);

    let redacted: Vec<String> = args
        .iter()
        .map(|a| {
            if a.starts_with("/p:") {
                "/p:********".to_string()
            } else {
                a.clone()
            }
        })
        .collect();
    log_line(
        &winboat_log_path(),
        "INFO",
        &format!(
            "Launching Windows Desktop via FreeRDP: {} {}",
            install.display(),
            redacted.join(" ")
        ),
    );

    Command::new(&install.bin)
        .args(&install.prefix_args)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed launching FreeRDP: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_desktop_freerdp_args_with_hw_gfx_and_no_duplicates() {
        let mut cfg = AppConfig::default();
        cfg.vm.username = "alice".to_string();
        cfg.vm.password = "secret".to_string();
        cfg.rdp.multi_monitor = MultiMonitorMode::MultiMon;
        cfg.rdp.rdp_args.push(crate::config::RdpArg {
            original: None,
            new_arg: "/audio-mode:1".to_string(),
            is_replacement: false,
        });

        let args = build_desktop_freerdp_args(&cfg);
        assert!(args.contains(&"/gfx:AVC444:on".to_string()));
        assert!(args.contains(&"/audio-mode:1".to_string()));
        assert!(args.contains(&"+f".to_string()));
        assert!(args.contains(&"/dynamic-resolution".to_string()));
        assert!(args.contains(&"/multimon".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("/app:")));
        assert_eq!(
            args.iter().filter(|a| a.as_str() == "/audio-mode:1").count(),
            1
        );
    }
}
