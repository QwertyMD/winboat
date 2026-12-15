use std::process::{Command, Stdio};

use crate::config::{log_line, AppConfig, MultiMonitorMode, WinApp};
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

pub fn build_freerdp_args(app: &WinApp, config: &AppConfig) -> Vec<String> {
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

    let clean_name: String = app
        .name
        .chars()
        .filter(|c| !matches!(c, ',' | '.' | '\'' | '"'))
        .collect();

    if app.path == "WINDOWS_DESKTOP" {
        args.push("+f".to_string());
        args.push("/dynamic-resolution".to_string());
        if config.rdp.smartcard_enabled {
            args.push("/smartcard".to_string());
        }
        args.push(format!("/scale:{}", config.rdp.scale));
    } else {
        match config.rdp.multi_monitor {
            MultiMonitorMode::Span => args.push("+span".to_string()),
            MultiMonitorMode::MultiMon => args.push("/multimon".to_string()),
            MultiMonitorMode::None => {}
        }
        args.push("-wallpaper".to_string());
        args.push(format!("/scale-desktop:{}", config.rdp.scale_desktop));
        args.push(format!("/wm-class:winboat-{clean_name}"));
        if app.args.trim().is_empty() {
            args.push(format!("/app:program:{},name:{}", app.path, clean_name));
        } else {
            args.push(format!(
                "/app:program:{},name:{},cmd:\"{}\"",
                app.path, clean_name, app.args
            ));
        }
    }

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

pub fn launch_app(app: &WinApp, config: &AppConfig) -> Result<(), String> {
    if app.path == "VM_CONSOLE_VNC" {
        return open_vnc_console();
    }

    let install = find_freerdp()
        .ok_or_else(|| "FreeRDP 3.x (xfreerdp3 / wlfreerdp3) not found on system.".to_string())?;
    let args = build_freerdp_args(app, config);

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
        &format!("Launching FreeRDP: {} {}", install.display(), redacted.join(" ")),
    );

    let mut cmd = Command::new(&install.bin);
    cmd.args(&install.prefix_args)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn()
        .map_err(|e| format!("Failed launching FreeRDP: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freerdp_args_gate_dynamic_resolution_to_desktop() {
        let mut cfg = AppConfig::default();
        cfg.vm.username = "alice".to_string();
        cfg.vm.password = "secret".to_string();

        let desktop = WinApp {
            id: None,
            name: "Windows Desktop".to_string(),
            path: "WINDOWS_DESKTOP".to_string(),
            args: String::new(),
            icon: String::new(),
            source: "internal".to_string(),
            usage: Some(0),
        };
        let d_args = build_freerdp_args(&desktop, &cfg);
        assert!(d_args.contains(&"/gfx:AVC444:on".to_string()));
        assert!(d_args.contains(&"/audio-mode:1".to_string()));
        assert!(!d_args.contains(&"/sound:sys:pulse".to_string()));
        assert!(d_args.contains(&"/dynamic-resolution".to_string()));

        let mut cfg_dup = cfg.clone();
        cfg_dup.rdp.rdp_args.push(crate::config::RdpArg {
            original: None,
            new_arg: "/audio-mode:1".to_string(),
            is_replacement: false,
        });
        let dup_args = build_freerdp_args(&desktop, &cfg_dup);
        assert_eq!(
            dup_args.iter().filter(|a| a.as_str() == "/audio-mode:1").count(),
            1
        );

        let notepad = WinApp {
            id: None,
            name: "Notepad".to_string(),
            path: "C:\\Windows\\notepad.exe".to_string(),
            args: String::new(),
            icon: String::new(),
            source: "system".to_string(),
            usage: Some(0),
        };
        let n_args = build_freerdp_args(&notepad, &cfg);
        assert!(!n_args.contains(&"/dynamic-resolution".to_string()));
        assert!(n_args.iter().any(|a| a.starts_with("/app:program:")));
    }
}
