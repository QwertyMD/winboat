pub mod args;
pub mod install;
pub mod iso;
pub mod qmp;

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::config::{log_line, AppConfig};
use crate::constants::{
    oem_iso_path, qemu_log_path, qemu_pid_path, qmp_sock_path, swtpm_pid_path, winboat_dir,
    winboat_log_path,
};
use crate::gpu::{prepare_gpu_for_vm_start, release_gpu_after_vm_stop, GpuPrepareOutcome};
use crate::qemu::args::{build_qemu_args, QemuLaunchSpec};
use crate::qemu::qmp::QmpClient;
use crate::specs::find_ovmf_paths;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum VmStatus {
    Stopped,
    Starting,
    Running,
    Paused,
    Error,
}

#[derive(Default)]
struct ProcHandles {
    qemu: Option<Child>,
    swtpm: Option<Child>,
    last_error: Option<String>,
}

pub struct QemuManager {
    handles: Mutex<ProcHandles>,
}

impl QemuManager {
    pub fn new() -> Self {
        Self {
            handles: Mutex::new(ProcHandles::default()),
        }
    }

    fn read_pid_alive(pid_file: &Path) -> Option<i32> {
        let raw = fs::read_to_string(pid_file).ok()?;
        let pid = raw.trim().parse::<i32>().ok()?;
        if pid <= 0 {
            return None;
        }
        let rc = unsafe { libc::kill(pid, 0) };
        if rc == 0 {
            Some(pid)
        } else {
            None
        }
    }

    fn tail_qemu_log() -> String {
        let Ok(raw) = fs::read_to_string(qemu_log_path()) else {
            return String::new();
        };
        let lines: Vec<&str> = raw.lines().collect();
        let start = lines.len().saturating_sub(15);
        lines[start..].join("\n")
    }

    pub async fn get_status(&self) -> VmStatus {
        let mut guard = self.handles.lock().await;
        if let Some(ref mut child) = guard.qemu {
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(_)) | Err(_) => {
                    guard.qemu = None;
                    let _ = fs::remove_file(qemu_pid_path());
                }
            }
        }
        let alive = guard.qemu.is_some() || Self::read_pid_alive(&qemu_pid_path()).is_some();
        let has_err = guard.last_error.is_some();
        drop(guard);

        if !alive {
            return if has_err {
                VmStatus::Error
            } else {
                VmStatus::Stopped
            };
        }

        let sock = qmp_sock_path();
        if sock.exists() {
            if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                if let Ok(running) = qmp.query_status_running().await {
                    return if running {
                        VmStatus::Running
                    } else {
                        VmStatus::Paused
                    };
                }
            }
        }
        VmStatus::Running
    }

    pub async fn start_vm(&self, config: &AppConfig, install_mode: bool) -> Result<String, String> {
        if matches!(self.get_status().await, VmStatus::Running | VmStatus::Paused) {
            return Ok("VM is already running.".to_string());
        }

        let (ovmf_code, ovmf_vars_tmpl) = find_ovmf_paths();
        let ovmf_code_path =
            ovmf_code.ok_or_else(|| "OVMF_CODE firmware not found. Install edk2-ovmf.".to_string())?;
        let install_dir = PathBuf::from(&config.vm.install_folder);
        fs::create_dir_all(&install_dir)
            .map_err(|e| format!("Failed creating install dir: {e}"))?;
        let ovmf_vars_path = install_dir.join("OVMF_VARS.fd");
        if !ovmf_vars_path.exists() {
            let tmpl = ovmf_vars_tmpl
                .ok_or_else(|| "OVMF_VARS template not found. Install edk2-ovmf.".to_string())?;
            fs::copy(&tmpl, &ovmf_vars_path)
                .map_err(|e| format!("Failed copying OVMF_VARS: {e}"))?;
        }

        let (vfio_gpu, acpi_table_path, gpu_note) = if install_mode {
            (None, None, "GPU passthrough deferred until Windows install completes.".to_string())
        } else {
            match prepare_gpu_for_vm_start(config)? {
                GpuPrepareOutcome::Disabled => (None, None, String::new()),
                GpuPrepareOutcome::RequiresUserAction { message } => {
                    let mut guard = self.handles.lock().await;
                    guard.last_error = Some(message.clone());
                    return Err(message);
                }
                GpuPrepareOutcome::Ready {
                    gpu,
                    acpi_table_path,
                    switched_to_vfio,
                } => {
                    let note = if switched_to_vfio {
                        format!("Switched GPU {} to VFIO mode via supergfxctl.", gpu.primary.bdf)
                    } else {
                        format!("VFIO GPU {} ready.", gpu.primary.bdf)
                    };
                    (Some(gpu), acpi_table_path, note)
                }
            }
        };

        let swtpm_sock = if config.vm.enable_tpm {
            if !crate::specs::command_exists("swtpm") {
                log_line(
                    &winboat_log_path(),
                    "WARN",
                    "swtpm not found in PATH; starting VM without TPM 2.0 emulator.",
                );
                None
            } else {
                let tpm_dir = install_dir.join("tpm");
                fs::create_dir_all(&tpm_dir).map_err(|e| format!("Failed creating tpm dir: {e}"))?;
                let sock = tpm_dir.join("swtpm.sock");
                let _ = fs::remove_file(&sock);
                let child = Command::new("swtpm")
                    .args([
                        "socket",
                        "--tpm2",
                        "--tpmstate",
                        &format!("dir={}", tpm_dir.display()),
                        "--ctrl",
                        &format!("type=unixio,path={}", sock.display()),
                    ])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed starting swtpm: {e}"))?;
                if let Some(pid) = child.id() {
                    let _ = fs::write(swtpm_pid_path(), pid.to_string());
                }
                let mut guard = self.handles.lock().await;
                guard.swtpm = Some(child);
                drop(guard);
                for _ in 0..40 {
                    if sock.exists() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Some(sock.to_string_lossy().to_string())
            }
        } else {
            None
        };

        let qmp_sock = qmp_sock_path();
        let _ = fs::remove_file(&qmp_sock);
        let oem_iso = if oem_iso_path().exists() {
            Some(oem_iso_path().to_string_lossy().to_string())
        } else {
            None
        };

        let spec = QemuLaunchSpec {
            config: config.clone(),
            ovmf_code_path,
            ovmf_vars_path: ovmf_vars_path.to_string_lossy().to_string(),
            swtpm_sock_path: swtpm_sock,
            qmp_sock_path: qmp_sock.to_string_lossy().to_string(),
            oem_iso_path: oem_iso,
            install_mode,
            vfio_gpu,
            acpi_table_path,
        };

        let args = build_qemu_args(&spec)?;
        log_line(
            &winboat_log_path(),
            "INFO",
            &format!("Launching qemu-system-x86_64 {}", args.join(" ")),
        );

        let log_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(qemu_log_path())
            .map_err(|e| format!("Failed opening qemu.log: {e}"))?;
        let err_file = log_file
            .try_clone()
            .map_err(|e| format!("Failed cloning log fd: {e}"))?;

        let mut qemu_cmd = Command::new("qemu-system-x86_64");
        qemu_cmd
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(err_file));

        let mut child = qemu_cmd
            .spawn()
            .map_err(|e| format!("Failed spawning qemu-system-x86_64: {e}"))?;

        if let Some(pid) = child.id() {
            let _ = fs::write(qemu_pid_path(), pid.to_string());
        }

        tokio::time::sleep(Duration::from_millis(450)).await;
        if let Ok(Some(status)) = child.try_wait() {
            let tail = Self::tail_qemu_log();
            let err_msg = format!("QEMU exited immediately ({status}):\n{tail}");
            let mut guard = self.handles.lock().await;
            guard.last_error = Some(err_msg.clone());
            if let Some(mut tpm) = guard.swtpm.take() {
                let _ = tpm.kill().await;
            }
            let _ = fs::remove_file(qemu_pid_path());
            let _ = fs::remove_file(swtpm_pid_path());
            return Err(err_msg);
        }

        let mut guard = self.handles.lock().await;
        guard.last_error = None;
        guard.qemu = Some(child);

        Ok(if gpu_note.is_empty() {
            "QEMU VM started.".to_string()
        } else {
            gpu_note
        })
    }

    pub async fn stop_vm(&self, config: &AppConfig, force: bool) -> Result<String, String> {
        if !force {
            let sock = qmp_sock_path();
            if sock.exists() {
                if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                    let _ = qmp.system_powerdown().await;
                    for _ in 0..45 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        if self.get_status().await == VmStatus::Stopped {
                            self.cleanup_tpm_and_pids().await;
                            let note = release_gpu_after_vm_stop(config).unwrap_or_default();
                            return Ok(if note.is_empty() {
                                "VM shut down cleanly.".to_string()
                            } else {
                                note
                            });
                        }
                    }
                }
            }
        }

        {
            let mut guard = self.handles.lock().await;
            if let Some(ref mut child) = guard.qemu {
                let _ = child.kill().await;
            }
            guard.qemu = None;
            guard.last_error = None;
        }
        if let Some(pid) = Self::read_pid_alive(&qemu_pid_path()) {
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
        self.cleanup_tpm_and_pids().await;
        let note = release_gpu_after_vm_stop(config).unwrap_or_default();
        Ok(if note.is_empty() {
            "VM stopped.".to_string()
        } else {
            note
        })
    }

    async fn cleanup_tpm_and_pids(&self) {
        let mut guard = self.handles.lock().await;
        if let Some(ref mut tpm) = guard.swtpm {
            let _ = tpm.kill().await;
        }
        guard.swtpm = None;
        if let Some(pid) = Self::read_pid_alive(&swtpm_pid_path()) {
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
        let _ = fs::remove_file(qemu_pid_path());
        let _ = fs::remove_file(swtpm_pid_path());
        let _ = fs::remove_file(qmp_sock_path());
    }

    pub async fn restart_vm(&self, config: &AppConfig) -> Result<String, String> {
        if !config.vm.install_completed {
            let sock = qmp_sock_path();
            if sock.exists() {
                if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                    if qmp.system_reset().await.is_ok() {
                        return Ok("VM reset sent via QMP.".to_string());
                    }
                }
            }
        }
        self.stop_vm(config, false).await?;
        self.start_vm(config, !config.vm.install_completed).await
    }

    pub async fn pause_vm(&self) -> Result<(), String> {
        let mut qmp = QmpClient::connect(&qmp_sock_path()).await?;
        qmp.stop().await
    }

    pub async fn unpause_vm(&self) -> Result<(), String> {
        let mut qmp = QmpClient::connect(&qmp_sock_path()).await?;
        qmp.cont().await
    }

    pub async fn reset_winboat(&self, config: &AppConfig) -> Result<(), String> {
        let _ = self.stop_vm(config, true).await;
        if !config.vm.install_folder.trim().is_empty() {
            let install_dir = PathBuf::from(&config.vm.install_folder);
            if install_dir.exists() {
                let _ = fs::remove_dir_all(&install_dir);
            }
        }
        let wb = winboat_dir();
        if wb.exists() {
            let _ = fs::remove_dir_all(&wb);
        }
        Ok(())
    }
}
