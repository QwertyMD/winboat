use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::config::{log_line, AppConfig, MultiMonitorMode};
use crate::constants::{
    gpupv_run_dir, gpupv_xdg_data_dir, guesthouse_machine_json_path, guesthouse_store_dir,
    winboat_log_path, HOST_RDP_PORT, HOST_VNC_PORT,
};
use crate::gpu::runtime::detect_shared_gpu_runtime;

#[derive(Default)]
pub(crate) struct ViewerRegistry {
    pids: Mutex<Vec<u32>>,
    shutting_down: AtomicBool,
}

impl ViewerRegistry {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn register(&self, pid: u32) {
        if let Ok(mut guard) = self.pids.lock() {
            if !guard.contains(&pid) {
                guard.push(pid);
            }
        }
    }

    pub(crate) fn unregister(&self, pid: u32) {
        if let Ok(mut guard) = self.pids.lock() {
            guard.retain(|&p| p != pid);
        }
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    fn pid_alive(pid: u32) -> bool {
        pid > 0 && unsafe { libc::kill(pid as i32, 0) } == 0
    }

    pub(crate) fn close_all(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        let pids = self
            .pids
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();

        let mut live = Vec::new();
        for pid in pids {
            if Self::pid_alive(pid) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
                live.push(pid);
            }
        }

        let deadline = Instant::now() + Duration::from_millis(1500);
        while !live.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            live.retain(|&pid| Self::pid_alive(pid));
        }

        for pid in live {
            if Self::pid_alive(pid) {
                unsafe {
                    libc::kill(pid as i32, libc::SIGKILL);
                }
            }
        }
    }
}

fn viewers() -> &'static ViewerRegistry {
    static VIEWERS: OnceLock<ViewerRegistry> = OnceLock::new();
    VIEWERS.get_or_init(ViewerRegistry::new)
}

pub fn is_viewer_shutdown_active() -> bool {
    viewers().is_shutting_down()
}

pub fn close_all_viewers() {
    viewers().close_all();
}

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

pub(crate) fn freerdp_candidates(is_wayland: bool) -> &'static [(&'static str, &'static [&'static str])] {
    if is_wayland {
        &[
            ("sdl-freerdp3", &[]),
            ("xfreerdp3", &[]),
            ("xfreerdp", &[]),
            ("wlfreerdp3", &[]),
            ("wlfreerdp", &[]),
            ("flatpak", &["run", "--command=xfreerdp", "com.freerdp.FreeRDP"]),
        ]
    } else {
        &[
            ("xfreerdp3", &[]),
            ("xfreerdp", &[]),
            ("sdl-freerdp3", &[]),
            ("wlfreerdp3", &[]),
            ("wlfreerdp", &[]),
            ("flatpak", &["run", "--command=xfreerdp", "com.freerdp.FreeRDP"]),
        ]
    }
}

pub fn find_freerdp() -> Option<FreeRdpInstallation> {
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);

    for (bin, prefix) in freerdp_candidates(is_wayland) {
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
    build_desktop_freerdp_args_for_client(config, "xfreerdp3")
}

pub fn build_desktop_freerdp_args_for_client(config: &AppConfig, bin: &str) -> Vec<String> {
    let stock = [
        "/cert:ignore",
        "+clipboard",
        "/audio-mode:1",
        "/microphone:sys:pulse",
        "/floatbar",
        "/gfx:RFX",
        "/network:auto",
        "/compression",
        "/sec:tls",
        "/tls:enforce:1.2",
        "-multitransport",
    ];

    let mut args = vec![
        format!("/u:{}", config.vm.username),
        format!("/p:{}", config.vm.password),
        "/v:127.0.0.1".to_string(),
        format!("/port:{HOST_RDP_PORT}"),
    ];
    args.extend(stock.iter().map(|arg| arg.to_string()));
    args.push("+f".to_string());
    args.push("/dynamic-resolution".to_string());

    match config.rdp.multi_monitor {
        MultiMonitorMode::Span => args.push("+span".to_string()),
        MultiMonitorMode::MultiMon => args.push("/multimon".to_string()),
        MultiMonitorMode::None => {}
    }
    args.push(format!("/scale:{}", config.rdp.scale));
    if bin.ends_with("sdl-freerdp3")
        && !args.iter().any(|a| a.contains("sdl-connection-dialog"))
    {
        args.push("-sdl-connection-dialog".to_string());
    }

    args
}

pub fn open_vnc_console() -> Result<(), String> {
    if is_viewer_shutdown_active() {
        return Err("WinBoat is shutting down.".to_string());
    }
    let target = format!("127.0.0.1:{HOST_VNC_PORT}");
    let vnc_url = format!("vnc://{target}");
    let viewers_list: &[(&str, Vec<String>)] = &[
        ("vncviewer", vec!["-Maximize=1".to_string(), target.clone()]),
        ("remote-viewer", vec![vnc_url.clone()]),
        ("remmina", vec!["-c".to_string(), vnc_url.clone()]),
        (
            "wlvncc",
            vec!["127.0.0.1".to_string(), HOST_VNC_PORT.to_string()],
        ),
    ];
    for (viewer, viewer_args) in viewers_list {
        if crate::specs::command_exists(viewer) {
            let mut child = Command::new(viewer)
                .args(viewer_args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Failed launching {viewer}: {e}"))?;
            let pid = child.id();
            viewers().register(pid);
            std::thread::spawn(move || {
                let _ = child.wait();
                viewers().unregister(pid);
            });
            return Ok(());
        }
    }

    let mut child = Command::new("xdg-open")
        .arg(vnc_url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed opening VNC URL: {e}"))?;
    let pid = child.id();
    viewers().register(pid);
    std::thread::spawn(move || {
        let _ = child.wait();
        viewers().unregister(pid);
    });
    Ok(())
}

pub(crate) fn should_retry_early_rdp_drop(
    elapsed: Duration,
    success: bool,
    stderr: &str,
) -> bool {
    if success || elapsed >= Duration::from_secs(4) {
        return false;
    }
    if stderr.contains("ERRCONNECT_CONNECT_CANCELLED")
        || stderr.contains("ERRCONNECT_LOGON_FAILURE")
        || stderr.contains("ERRCONNECT_AUTHENTICATION_FAILED")
        || stderr.contains("ERRCONNECT_PASSWORD_EXPIRED")
        || stderr.contains("ERRCONNECT_ACCOUNT_LOCKED_OUT")
    {
        return false;
    }
    stderr.contains("ERRCONNECT_CONNECT_TRANSPORT_FAILED")
        || stderr.contains("rdpgfx_read_header")
        || stderr.contains("BIO_read retries exceeded")
        || stderr.contains("ERRCONNECT_ACTIVATION_TIMEOUT")
}

pub fn open_guesthouse_screen() -> Result<(), String> {
    if is_viewer_shutdown_active() {
        return Err("WinBoat is shutting down.".to_string());
    }
    let runtime = detect_shared_gpu_runtime();
    let screen_bin = runtime
        .screen_binary
        .as_deref()
        .ok_or_else(|| "guesthouse-screen binary not found in Guesthouse runtime.".to_string())?;
    let machine_json = guesthouse_machine_json_path();
    if !machine_json.is_file() {
        return Err(format!(
            "Guesthouse machine definition missing ({}). Restart the VM first.",
            machine_json.display()
        ));
    }
    let run_dir = gpupv_run_dir();
    if !run_dir.join("display.sock").exists() && !run_dir.join("frames.sock").exists() {
        return Err(
            "Native GPU display sockets are not active yet. Restart the VM to enable zero-copy desktop."
                .to_string(),
        );
    }
    let program_dir = Path::new(screen_bin)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| crate::constants::gpu_runtime_dir());

    log_line(
        &winboat_log_path(),
        "INFO",
        &format!(
            "Launching native zero-copy GPU viewer: {} winboat (RUN_DIR={})",
            screen_bin,
            run_dir.display()
        ),
    );

    let xdg_data_dir = gpupv_xdg_data_dir();
    let _ = std::fs::create_dir_all(&xdg_data_dir);

    let child = Command::new(screen_bin)
        .arg("winboat")
        .env("GUESTHOUSE_STORE", guesthouse_store_dir())
        .env("GUESTHOUSE_PROGRAM", program_dir)
        .env("RUN_DIR", &run_dir)
        .env("XDG_DATA_HOME", xdg_data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed launching guesthouse-screen: {e}"))?;

    let pid = child.id();
    viewers().register(pid);
    std::thread::spawn(move || {
        let output = child.wait_with_output();
        viewers().unregister(pid);
        match output {
            Ok(output) => {
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let combined = format!("{stdout}\n{stderr}");
                    let lines: Vec<&str> = combined
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .collect();
                    let start = lines.len().saturating_sub(10);
                    let tail = lines[start..].join("\n");
                    log_line(
                        &winboat_log_path(),
                        "WARN",
                        &format!("guesthouse-screen exited with {}: {tail}", output.status),
                    );
                }
            }
            Err(e) => {
                log_line(
                    &winboat_log_path(),
                    "WARN",
                    &format!("Failed waiting on guesthouse-screen: {e}"),
                );
            }
        }
    });
    Ok(())
}

pub fn open_windows_desktop(config: &AppConfig) -> Result<(), String> {
    if is_viewer_shutdown_active() {
        return Err("WinBoat is shutting down.".to_string());
    }
    let install = find_freerdp()
        .ok_or_else(|| "FreeRDP 3.x (xfreerdp3 / wlfreerdp3) not found on system.".to_string())?;
    let args = build_desktop_freerdp_args_for_client(config, &install.bin);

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

    let mut started = Instant::now();
    let child = Command::new(&install.bin)
        .args(&install.prefix_args)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed launching FreeRDP: {e}"))?;
    let initial_pid = child.id();
    viewers().register(initial_pid);
    let viewer_label = install.display();
    std::thread::spawn(move || {
        const MAX_ATTEMPTS: u8 = 3;
        let mut current_child = child;
        let mut current_pid = initial_pid;
        for attempt in 1..=MAX_ATTEMPTS {
            let output = current_child.wait_with_output();
            viewers().unregister(current_pid);
            match output {
                Ok(output) => {
                    let elapsed = started.elapsed();
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    if attempt < MAX_ATTEMPTS
                        && !is_viewer_shutdown_active()
                        && should_retry_early_rdp_drop(elapsed, output.status.success(), &stderr)
                    {
                        log_line(
                            &winboat_log_path(),
                            "INFO",
                            &format!(
                                "FreeRDP ({viewer_label}) dropped during initial Windows RDP/WDDM handshake ({:.2}s); retrying automatically ({}/{})...",
                                elapsed.as_secs_f32(),
                                attempt + 1,
                                MAX_ATTEMPTS
                            ),
                        );
                        std::thread::sleep(Duration::from_millis(700));
                        if is_viewer_shutdown_active() {
                            break;
                        }
                        started = Instant::now();
                        match Command::new(&install.bin)
                            .args(&install.prefix_args)
                            .args(&args)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::piped())
                            .spawn()
                        {
                            Ok(next) => {
                                current_pid = next.id();
                                viewers().register(current_pid);
                                current_child = next;
                                continue;
                            }
                            Err(e) => {
                                log_line(
                                    &winboat_log_path(),
                                    "WARN",
                                    &format!("Failed respawning FreeRDP ({viewer_label}): {e}"),
                                );
                                break;
                            }
                        }
                    }
                    if !output.status.success() {
                        let lines: Vec<&str> = stderr
                            .lines()
                            .filter(|l| !l.contains("winpr_log_backtrace_ex"))
                            .collect();
                        let start = lines.len().saturating_sub(10);
                        let tail = lines[start..].join("\n");
                        log_line(
                            &winboat_log_path(),
                            "WARN",
                            &format!(
                                "FreeRDP ({viewer_label}) exited with {}: {tail}",
                                output.status
                            ),
                        );
                    }
                    break;
                }
                Err(e) => {
                    log_line(
                        &winboat_log_path(),
                        "WARN",
                        &format!("Failed waiting on FreeRDP ({viewer_label}): {e}"),
                    );
                    break;
                }
            }
        }
    });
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

        let args = build_desktop_freerdp_args(&cfg);
        assert!(args.contains(&"/gfx:RFX".to_string()));
        assert!(args.contains(&"/tls:enforce:1.2".to_string()));
        assert!(args.contains(&"-multitransport".to_string()));
        assert!(!args.contains(&"/rfx".to_string()));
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

    #[test]
    fn prefers_sdl_freerdp3_on_wayland() {
        assert_eq!(freerdp_candidates(true)[0].0, "sdl-freerdp3");
        assert_eq!(freerdp_candidates(false)[0].0, "xfreerdp3");
    }

    #[test]
    fn disables_sdl_connection_dialog_only_for_sdl_client() {
        let cfg = AppConfig::default();
        let sdl_args = build_desktop_freerdp_args_for_client(&cfg, "sdl-freerdp3");
        assert!(sdl_args.contains(&"-sdl-connection-dialog".to_string()));
        let x11_args = build_desktop_freerdp_args_for_client(&cfg, "xfreerdp3");
        assert!(!x11_args.contains(&"-sdl-connection-dialog".to_string()));
    }

    #[test]
    fn retries_only_early_transient_rdp_transport_drops() {
        assert!(should_retry_early_rdp_drop(
            Duration::from_millis(400),
            false,
            "ERRCONNECT_CONNECT_TRANSPORT_FAILED [0x0002000D]"
        ));
        assert!(should_retry_early_rdp_drop(
            Duration::from_millis(400),
            false,
            "rdpgfx_read_header failed with error 13!"
        ));
        assert!(!should_retry_early_rdp_drop(
            Duration::from_millis(400),
            true,
            "ERRCONNECT_CONNECT_TRANSPORT_FAILED"
        ));
        assert!(!should_retry_early_rdp_drop(
            Duration::from_secs(5),
            false,
            "ERRCONNECT_CONNECT_TRANSPORT_FAILED"
        ));
        assert!(!should_retry_early_rdp_drop(
            Duration::from_millis(400),
            false,
            "ERRCONNECT_CONNECT_CANCELLED"
        ));
        assert!(!should_retry_early_rdp_drop(
            Duration::from_millis(400),
            false,
            "ERRCONNECT_LOGON_FAILURE"
        ));
    }

    #[test]
    fn viewer_registry_tracks_and_terminates_live_child() {
        let mut child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep should spawn");
        let pid = child.id();
        let reg = ViewerRegistry::new();
        reg.register(pid);
        assert!(!reg.is_shutting_down());
        reg.close_all();
        assert!(reg.is_shutting_down());
        let status = child.wait().expect("child should reap after SIGTERM");
        assert!(!status.success());
    }
}
