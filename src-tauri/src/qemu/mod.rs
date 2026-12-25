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

use crate::config::{log_line, save_config, AppConfig, GpuMode};
use crate::constants::{
    avgpu_log_path, drivers_iso_path, oem_iso_path, qemu_log_path, qemu_pid_path, qmp_sock_path,
    shader_cache_dir, swtpm_pid_path, winboat_dir, winboat_log_path, SYSTEMD_VM_SCOPE_UNIT,
};
use crate::gpu::runtime::{build_guest_drivers_iso, detect_shared_gpu_runtime};
use crate::gpu::vulkan::{
    enumerate_host_gpus, resolve_host_window_mib, resolve_vram_reserve_mib, select_primary_gpu,
    GpuDeviceType,
};
use crate::guest::guest_extend_storage_sync;
use crate::qemu::args::{build_qemu_args, QemuLaunchSpec, SharedGpuLaunchSpec};
use crate::qemu::qmp::QmpClient;
use crate::resources::cpu::{
    detect_phys_address_bits, resolve_vm_cpu_count, systemd_user_scope_available,
};
use crate::resources::memory::{read_host_memory_mib, resolve_vm_ram_ceiling_mib};
use crate::resources::storage::{expand_disk_offline, resolve_disk_bus};
use crate::specs::{find_non_secboot_ovmf_paths, find_ovmf_paths};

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
    shared_gpu_active: bool,
    active_cpu_threads: u32,
    ram_ceiling_mb: u64,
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

    pub async fn active_qemu_pid(&self) -> Option<i32> {
        let guard = self.handles.lock().await;
        if let Some(ref child) = guard.qemu {
            if let Some(id) = child.id() {
                return Some(id as i32);
            }
        }
        drop(guard);
        Self::read_pid_alive(&qemu_pid_path())
    }

    pub async fn runtime_flags(&self) -> (bool, u32, u64) {
        let guard = self.handles.lock().await;
        (
            guard.shared_gpu_active,
            guard.active_cpu_threads,
            guard.ram_ceiling_mb,
        )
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
                    guard.shared_gpu_active = false;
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

        let install_dir = PathBuf::from(&config.vm.install_folder);
        fs::create_dir_all(&install_dir)
            .map_err(|e| format!("Failed creating install dir: {e}"))?;

        let (host_total_mib, _) = read_host_memory_mib();
        let ram_ceiling_mib = resolve_vm_ram_ceiling_mib(&config.vm, host_total_mib);
        let cpu_count = resolve_vm_cpu_count(&config.vm);
        let disk_bus = resolve_disk_bus(&config.vm);

        // Shared Dynamic GPU (accel-virt) setup
        let mut qemu_bin = "qemu-system-x86_64".to_string();
        let mut qemu_envs: Vec<(String, String)> = Vec::new();
        let mut shared_gpu_spec: Option<SharedGpuLaunchSpec> = None;
        let mut drivers_iso: Option<String> = None;
        let mut notes: Vec<String> = Vec::new();

        if config.gpu.mode == GpuMode::Shared {
            let runtime = detect_shared_gpu_runtime();
            if runtime.installed {
                let gpus = enumerate_host_gpus();
                let selected = select_primary_gpu(&gpus, config.gpu.host_gpu_uuid.as_deref());
                let (host_gpu_arg, render_only_gpu_arg, vram_mib) = if config.gpu.hybrid_mode {
                    let igpu = gpus.iter().find(|g| g.device_type == GpuDeviceType::Integrated);
                    let dgpu = gpus.iter().find(|g| g.device_type == GpuDeviceType::Discrete);
                    if let (Some(i), Some(d)) = (igpu, dgpu) {
                        (
                            i.vulkan_uuid.clone().unwrap_or_else(|| "auto".to_string()),
                            d.vulkan_uuid.clone(),
                            d.vram_mib.max(i.vram_mib),
                        )
                    } else {
                        let s = selected;
                        (
                            s.and_then(|g| g.vulkan_uuid.clone())
                                .unwrap_or_else(|| "auto".to_string()),
                            None,
                            s.map(|g| g.vram_mib).unwrap_or(4096),
                        )
                    }
                } else {
                    (
                        selected
                            .and_then(|g| g.vulkan_uuid.clone())
                            .unwrap_or_else(|| "auto".to_string()),
                        None,
                        selected.map(|g| g.vram_mib).unwrap_or(4096),
                    )
                };

                let phys_bits = detect_phys_address_bits();
                let vram_reserve_mib = resolve_vram_reserve_mib(config.gpu.vram_reserve_mib, vram_mib);
                let host_window_mib =
                    resolve_host_window_mib(config.gpu.host_window_mib, vram_mib, phys_bits);

                if config.gpu.attach_drivers_iso || !config.gpu.driver_installed {
                    let iso_path = drivers_iso_path();
                    if let Err(err) = build_guest_drivers_iso(&runtime, &gpus, &iso_path) {
                        log_line(
                            &winboat_log_path(),
                            "WARN",
                            &format!("Failed building guest drivers ISO: {err}"),
                        );
                    } else {
                        drivers_iso = Some(iso_path.to_string_lossy().to_string());
                    }
                }

                if let (Some(ref bin), Some(ref exec)) =
                    (runtime.qemu_binary, runtime.executor_path)
                {
                    qemu_bin = bin.clone();
                    if let Some(ref mod_dir) = runtime.qemu_module_dir {
                        qemu_envs.push(("QEMU_MODULE_DIR".to_string(), mod_dir.clone()));
                    }
                    if let Some(ref d3d) = runtime.d3d_lib_dir {
                        qemu_envs.push(("AV_D3D_PATH".to_string(), d3d.clone()));
                    }
                    let scache = shader_cache_dir();
                    let _ = fs::create_dir_all(&scache);
                    let scache_str = scache.to_string_lossy().to_string();
                    for k in [
                        "MESA_SHADER_CACHE_DIR",
                        "__GL_SHADER_DISK_CACHE_PATH",
                        "DXVK_SHADER_CACHE_PATH",
                        "VKD3D_SHADER_CACHE_PATH",
                        "NEO_CACHE_DIR",
                        "AMD_COMGR_CACHE_DIR",
                    ] {
                        qemu_envs.push((k.to_string(), scache_str.clone()));
                    }
                    qemu_envs.push(("NEO_CACHE_PERSISTENT".to_string(), "1".to_string()));
                    qemu_envs.push(("MESA_SHADER_CACHE_MAX_SIZE".to_string(), "4G".to_string()));
                    qemu_envs.push((
                        "__GL_SHADER_DISK_CACHE_SKIP_CLEANUP".to_string(),
                        "1".to_string(),
                    ));

                    shared_gpu_spec = Some(SharedGpuLaunchSpec {
                        host_gpu_arg,
                        executor_path: exec.clone(),
                        qemu_data_dir: runtime.qemu_data_dir.clone(),
                        vram_reserve_mib,
                        host_window_mib,
                        display_active: config.gpu.driver_installed,
                        render_only_gpu_arg,
                        avgpu_log_path: Some(avgpu_log_path().to_string_lossy().to_string()),
                    });

                    if config.gpu.driver_installed {
                        notes.push(format!(
                            "Shared GPU active ({}).",
                            selected.map(|g| g.name.as_str()).unwrap_or("Auto")
                        ));
                    } else {
                        notes.push(
                            "Shared GPU attached in safe mode (run D:\\install-drivers.bat inside Windows, then enable 'Shared GPU Display Active')."
                                .to_string(),
                        );
                    }
                }
            } else {
                notes.push(
                    "Shared GPU runtime not installed yet — starting with virtual display. Install it from Home or Configuration."
                        .to_string(),
                );
            }
        }

        let (ovmf_code, ovmf_vars_tmpl) = if shared_gpu_spec.is_some() {
            let ns = find_non_secboot_ovmf_paths();
            if ns.0.is_none() {
                return Err(
                    "Shared Dynamic GPU (accel-virt) requires non-Secure-Boot OVMF firmware (OVMF_CODE.4m.fd / OVMF_CODE.fd) because avgpu.sys uses Windows test signing."
                        .to_string(),
                );
            }
            ns
        } else {
            find_ovmf_paths()
        };

        let ovmf_code_path =
            ovmf_code.ok_or_else(|| "OVMF_CODE firmware not found. Install edk2-ovmf.".to_string())?;
        let ovmf_vars_path = install_dir.join("OVMF_VARS.fd");
        if !ovmf_vars_path.exists() {
            let tmpl = ovmf_vars_tmpl
                .ok_or_else(|| "OVMF_VARS template not found. Install edk2-ovmf.".to_string())?;
            fs::copy(&tmpl, &ovmf_vars_path)
                .map_err(|e| format!("Failed copying OVMF_VARS: {e}"))?;
        }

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

        let shared_gpu_active = shared_gpu_spec.is_some();
        let spec = QemuLaunchSpec {
            config: config.clone(),
            ovmf_code_path,
            ovmf_vars_path: ovmf_vars_path.to_string_lossy().to_string(),
            swtpm_sock_path: swtpm_sock,
            qmp_sock_path: qmp_sock.to_string_lossy().to_string(),
            oem_iso_path: oem_iso,
            drivers_iso_path: drivers_iso,
            install_mode,
            ram_ceiling_mib,
            cpu_count,
            disk_bus,
            shared_gpu: shared_gpu_spec,
        };

        let args = build_qemu_args(&spec)?;
        log_line(
            &winboat_log_path(),
            "INFO",
            &format!("Launching {qemu_bin} {}", args.join(" ")),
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

        let use_scope = systemd_user_scope_available();
        let mut qemu_cmd = if use_scope {
            let mut c = Command::new("systemd-run");
            c.args([
                "--user",
                "--scope",
                "--quiet",
                &format!("--unit={SYSTEMD_VM_SCOPE_UNIT}"),
                "-p",
                &format!("CPUWeight={}", config.vm.cpu_priority.systemd_weight()),
                "-p",
                "CollectMode=inactive-or-failed",
                "--",
                &qemu_bin,
            ]);
            c
        } else {
            Command::new(&qemu_bin)
        };

        qemu_cmd
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(err_file));
        for (k, v) in qemu_envs {
            qemu_cmd.env(k, v);
        }

        let mut child = qemu_cmd
            .spawn()
            .map_err(|e| format!("Failed spawning {qemu_bin}: {e}"))?;

        if let Some(pid) = child.id() {
            let _ = fs::write(qemu_pid_path(), pid.to_string());
        }

        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(Some(status)) = child.try_wait() {
            let tail = Self::tail_qemu_log();
            let err_msg = format!("QEMU exited immediately ({status}):\n{tail}");
            let mut guard = self.handles.lock().await;
            guard.last_error = Some(err_msg.clone());
            guard.shared_gpu_active = false;
            if let Some(mut tpm) = guard.swtpm.take() {
                let _ = tpm.kill().await;
            }
            let _ = fs::remove_file(qemu_pid_path());
            let _ = fs::remove_file(swtpm_pid_path());
            return Err(err_msg);
        }

        let mut guard = self.handles.lock().await;
        guard.last_error = None;
        guard.shared_gpu_active = shared_gpu_active;
        guard.active_cpu_threads = cpu_count;
        guard.ram_ceiling_mb = ram_ceiling_mib;
        guard.qemu = Some(child);

        Ok(if notes.is_empty() {
            "QEMU VM started.".to_string()
        } else {
            notes.join(" ")
        })
    }

    pub async fn stop_vm(&self, _config: &AppConfig, force: bool) -> Result<String, String> {
        if !force {
            let sock = qmp_sock_path();
            if sock.exists() {
                if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                    let _ = qmp.system_powerdown().await;
                    for _ in 0..45 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        if self.get_status().await == VmStatus::Stopped {
                            self.cleanup_tpm_and_pids().await;
                            return Ok("VM shut down cleanly.".to_string());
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
            guard.shared_gpu_active = false;
        }
        if let Some(pid) = Self::read_pid_alive(&qemu_pid_path()) {
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
        let _ = Command::new("systemctl")
            .args(["--user", "stop", SYSTEMD_VM_SCOPE_UNIT])
            .status()
            .await;
        self.cleanup_tpm_and_pids().await;
        Ok("VM stopped.".to_string())
    }

    async fn cleanup_tpm_and_pids(&self) {
        let mut guard = self.handles.lock().await;
        if let Some(ref mut tpm) = guard.swtpm {
            let _ = tpm.kill().await;
        }
        guard.swtpm = None;
        guard.shared_gpu_active = false;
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

    pub async fn expand_disk(&self, cfg: &mut AppConfig, add_gb: u32) -> Result<u32, String> {
        let new_gb = cfg.vm.disk_space_gb.saturating_add(add_gb);
        let status = self.get_status().await;
        if matches!(status, VmStatus::Running | VmStatus::Paused) {
            let size_bytes = (new_gb as u64) * 1024 * 1024 * 1024;
            let mut qmp = QmpClient::connect(&qmp_sock_path()).await?;
            qmp.block_resize("disk0", size_bytes).await?;
            let _ = tokio::task::spawn_blocking(guest_extend_storage_sync).await;
        } else {
            let disk = cfg.vm.disk_path.clone();
            tokio::task::spawn_blocking(move || expand_disk_offline(&disk, new_gb))
                .await
                .map_err(|e| e.to_string())??;
        }
        cfg.vm.disk_space_gb = new_gb;
        save_config(cfg)?;
        Ok(new_gb)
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
