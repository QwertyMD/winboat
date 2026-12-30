pub mod args;
pub mod install;
pub mod iso;
pub mod qmp;

use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::config::{log_line, AppConfig, GpuMode, VmConfig};
use crate::constants::{
    drivers_iso_path, gpupv_control_dir, gpupv_daemon_log_path, gpupv_daemon_pid_path,
    gpupv_notes_dir, gpupv_project_dir, gpupv_run_dir, guesthouse_store_dir, oem_iso_path,
    qemu_log_path, qemu_pid_path, qmp_sock_path, swtpm_pid_path, winboat_dir, winboat_log_path,
    SYSTEMD_VM_SCOPE_UNIT,
};
use crate::gpu::runtime::{
    build_guest_drivers_iso, detect_shared_gpu_runtime, ensure_nvidia_guest_driver,
    probe_host_display_mode, window_base_for, write_guesthouse_machine_json,
    write_nvidia_setup_json, GPUPV_WINDOW_GIB,
};
use crate::gpu::vulkan::{enumerate_host_gpus, select_primary_gpu, GpuVendor};
use crate::guest::guest_extend_storage_sync;
use crate::qemu::args::{build_qemu_args, GpuPvLaunchSpec, QemuLaunchSpec};
use crate::qemu::qmp::QmpClient;
use crate::resources::cpu::{
    detect_core_groups, detect_phys_address_bits, place_vcpu_threads, resolve_vm_cpu_count,
    systemd_user_scope_available, CoreGroups,
};
use crate::resources::memory::{read_host_memory_mib, resolve_vm_ram_ceiling_mib};
use crate::resources::storage::{
    bytes_to_gb_ceil, expand_disk_offline, read_disk_image_info, resolve_disk_bus,
};
use crate::specs::find_ovmf_paths;

const GPUPV_WINDOW_FD: RawFd = 12;
const GPUPV_RAM_FD: RawFd = 13;

struct MemfdPair {
    window_fd: RawFd,
    ram_fd: RawFd,
}

impl Drop for MemfdPair {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.window_fd);
            libc::close(self.ram_fd);
        }
    }
}

fn create_high_memfd(name: &str, size_bytes: u64) -> Result<RawFd, String> {
    let cname = CString::new(name).map_err(|e| format!("Invalid memfd name: {e}"))?;
    let raw = unsafe { libc::memfd_create(cname.as_ptr(), 0) };
    if raw < 0 {
        return Err(format!(
            "memfd_create({name}) failed: {}",
            io::Error::last_os_error()
        ));
    }
    let tr = unsafe { libc::ftruncate(raw, size_bytes as libc::off_t) };
    if tr < 0 {
        let err = io::Error::last_os_error();
        unsafe { libc::close(raw) };
        return Err(format!("ftruncate({name}, {size_bytes}) failed: {err}"));
    }
    // Keep parent's copy above fd 64 with CLOEXEC so child dup2 to 12/13 never clobbers the other
    let high = unsafe { libc::fcntl(raw, libc::F_DUPFD_CLOEXEC, 64) };
    let dup_err = io::Error::last_os_error();
    unsafe { libc::close(raw) };
    if high < 0 {
        return Err(format!("fcntl(F_DUPFD_CLOEXEC, 64) for {name} failed: {dup_err}"));
    }
    Ok(high)
}

fn attach_memfds(cmd: &mut Command, window_fd: RawFd, ram_fd: RawFd) {
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(window_fd, GPUPV_WINDOW_FD) < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::dup2(ram_fd, GPUPV_RAM_FD) < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::fcntl(GPUPV_WINDOW_FD, libc::F_SETFD, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::fcntl(GPUPV_RAM_FD, libc::F_SETFD, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum VmStatus {
    Stopped,
    Starting,
    Running,
    Paused,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskExpansion {
    pub new_gb: u32,
    /// Why Windows doesn't use the new space yet.
    pub warning: Option<String>,
}

#[derive(Default)]
struct ProcHandles {
    qemu: Option<Child>,
    swtpm: Option<Child>,
    gpupv_daemon: Option<Child>,
    last_qemu_pid: Option<i32>,
    shutting_down: bool,
    last_error: Option<String>,
    shared_gpu_active: bool,
    /// Whether this start gave Windows NVIDIA's PCI number. Unknown for a VM from an earlier run.
    gpu_identity: Option<bool>,
    active_cpu_threads: u32,
    ram_ceiling_mb: u64,
}

async fn terminate_pid_gracefully(pid: i32, grace: Duration) {
    if pid <= 0 || unsafe { libc::kill(pid, 0) } != 0 {
        return;
    }
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let deadline = tokio::time::Instant::now() + grace;
    while tokio::time::Instant::now() < deadline {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if unsafe { libc::kill(pid, 0) } == 0 {
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
        let kill_deadline = tokio::time::Instant::now() + Duration::from_millis(200);
        while tokio::time::Instant::now() < kill_deadline {
            if unsafe { libc::kill(pid, 0) } != 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

async fn terminate_child_gracefully(mut child: Child, grace: Duration) {
    if let Some(pid) = child.id() {
        let rc = unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        if rc == 0 && tokio::time::timeout(grace, child.wait()).await.is_ok() {
            return;
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

pub(crate) fn is_qemu_smb_cmdline(cmdline: &[u8], qemu_pid: i32) -> bool {
    let args: Vec<&str> = cmdline
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| std::str::from_utf8(s).ok())
        .collect();
    let Some(exe) = args.first() else {
        return false;
    };
    let is_smbd = Path::new(exe)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "smbd");
    if !is_smbd {
        return false;
    }
    let marker = format!("/tmp/qemu-smb.{qemu_pid}-");
    args.iter().skip(1).any(|arg| arg.contains(&marker))
}

async fn stop_qemu_samba_helpers(qemu_pid: Option<i32>) {
    let Some(qpid) = qemu_pid else {
        return;
    };
    let mut smbd_pids = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(pid) = name.parse::<i32>() else {
                continue;
            };
            if let Ok(cmdline) = fs::read(entry.path().join("cmdline")) {
                if is_qemu_smb_cmdline(&cmdline, qpid) {
                    smbd_pids.push(pid);
                }
            }
        }
    }
    for pid in smbd_pids {
        terminate_pid_gracefully(pid, Duration::from_secs(2)).await;
    }

    let prefix = format!("qemu-smb.{qpid}-");
    if let Ok(entries) = fs::read_dir("/tmp") {
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with(&prefix) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

struct TakenAux {
    gpupv_daemon: Option<Child>,
    swtpm: Option<Child>,
    daemon_pid: Option<i32>,
    swtpm_pid: Option<i32>,
    last_qemu_pid: Option<i32>,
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
        let inferred_gpupv = guard.shared_gpu_active
            || (Self::read_pid_alive(&gpupv_daemon_pid_path()).is_some()
                && gpupv_run_dir().join("display.sock").exists());
        (
            inferred_gpupv,
            guard.active_cpu_threads,
            guard.ram_ceiling_mb,
        )
    }

    pub async fn started_without_gpu_identity(&self) -> bool {
        self.handles.lock().await.gpu_identity == Some(false)
    }

    fn tail_file(path: &Path, lines_count: usize) -> String {
        let Ok(raw) = fs::read_to_string(path) else {
            return String::new();
        };
        let lines: Vec<&str> = raw.lines().collect();
        let start = lines.len().saturating_sub(lines_count);
        lines[start..].join("\n")
    }

    fn tail_qemu_log() -> String {
        Self::tail_file(&qemu_log_path(), 15)
    }

    fn tail_daemon_log() -> String {
        Self::tail_file(&gpupv_daemon_log_path(), 20)
    }

    fn stop_stale_vm_scope() {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", SYSTEMD_VM_SCOPE_UNIT])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "reset-failed", SYSTEMD_VM_SCOPE_UNIT])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn take_aux_handles(guard: &mut ProcHandles) -> TakenAux {
        let daemon_pid = Self::read_pid_alive(&gpupv_daemon_pid_path());
        let swtpm_pid = Self::read_pid_alive(&swtpm_pid_path());
        let gpupv_daemon = guard.gpupv_daemon.take();
        let swtpm = guard.swtpm.take();
        let last_qemu_pid = guard.last_qemu_pid.take();
        guard.shared_gpu_active = false;
        guard.gpu_identity = None;
        guard.active_cpu_threads = 0;
        guard.ram_ceiling_mb = 0;
        TakenAux {
            gpupv_daemon,
            swtpm,
            daemon_pid,
            swtpm_pid,
            last_qemu_pid,
        }
    }

    async fn finish_aux_cleanup(aux: TakenAux, install_folder: Option<&str>) {
        if let Some(daemon) = aux.gpupv_daemon {
            terminate_child_gracefully(daemon, Duration::from_secs(2)).await;
        } else if let Some(pid) = aux.daemon_pid {
            terminate_pid_gracefully(pid, Duration::from_secs(2)).await;
        }
        if let Some(tpm) = aux.swtpm {
            terminate_child_gracefully(tpm, Duration::from_secs(1)).await;
        } else if let Some(pid) = aux.swtpm_pid {
            terminate_pid_gracefully(pid, Duration::from_secs(1)).await;
        }
        Self::stop_stale_vm_scope();
        stop_qemu_samba_helpers(aux.last_qemu_pid).await;
        let run_dir = gpupv_run_dir();
        for sock in [
            "global.sock",
            "vgpu.sock",
            "frames.sock",
            "qmp.sock",
            "watch.sock",
            "input.sock",
            "display.sock",
        ] {
            let _ = fs::remove_file(run_dir.join(sock));
        }
        if let Some(folder) = install_folder.filter(|s| !s.trim().is_empty()) {
            let _ = fs::remove_file(PathBuf::from(folder).join("tpm").join("swtpm.sock"));
        }
        let _ = fs::remove_file(qemu_pid_path());
        let _ = fs::remove_file(swtpm_pid_path());
        let _ = fs::remove_file(gpupv_daemon_pid_path());
        let _ = fs::remove_file(qmp_sock_path());
    }

    async fn cleanup_runtime(&self, install_folder: &str) {
        let aux = {
            let mut guard = self.handles.lock().await;
            Self::take_aux_handles(&mut guard)
        };
        let folder = (!install_folder.trim().is_empty()).then_some(install_folder);
        Self::finish_aux_cleanup(aux, folder).await;
    }

    pub async fn get_status(&self) -> VmStatus {
        let mut taken_aux = None;
        let (alive, has_err) = {
            let mut guard = self.handles.lock().await;
            if let Some(ref mut child) = guard.qemu {
                match child.try_wait() {
                    Ok(None) => {}
                    Ok(Some(_)) | Err(_) => {
                        guard.qemu = None;
                        taken_aux = Some(Self::take_aux_handles(&mut guard));
                    }
                }
            }
            let alive = guard.qemu.is_some() || Self::read_pid_alive(&qemu_pid_path()).is_some();
            (alive, guard.last_error.is_some())
        };
        if let Some(aux) = taken_aux {
            Self::finish_aux_cleanup(aux, None).await;
        }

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
        if self.handles.lock().await.shutting_down {
            return Err("WinBoat is shutting down.".to_string());
        }
        if matches!(self.get_status().await, VmStatus::Running | VmStatus::Paused) {
            return Ok("VM is already running.".to_string());
        }
        let started = self.launch_vm(config, install_mode).await;
        if started.is_err() {
            // The GPU daemon and swtpm start before QEMU, and hold the card and the TPM without it
            self.cleanup_runtime(&config.vm.install_folder).await;
        }
        started
    }

    /// Only affects speed, so a failure is logged and the VM keeps running
    async fn place_vcpus(groups: &CoreGroups) {
        let mut outcome = Err("QMP was not ready".to_string());
        for _ in 0..10 {
            let threads = match QmpClient::connect(&qmp_sock_path()).await {
                Ok(mut qmp) => qmp.query_vcpu_threads().await,
                Err(err) => Err(err),
            };
            match threads {
                Ok(ids) => {
                    outcome = place_vcpu_threads(&ids, groups).map(|()| ids.len());
                    break;
                }
                Err(err) => outcome = Err(err),
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let (level, message) = match outcome {
            Ok(count) => (
                "INFO",
                format!(
                    "Placed {count} vCPUs on a hybrid CPU ({} performance, {} efficiency threads)",
                    groups.performance.len(),
                    groups.efficiency.len()
                ),
            ),
            Err(err) => ("WARN", format!("vCPUs stay wherever the host puts them: {err}")),
        };
        log_line(&winboat_log_path(), level, &message);
    }

    async fn launch_vm(&self, config: &AppConfig, install_mode: bool) -> Result<String, String> {
        if self.handles.lock().await.shutting_down {
            return Err("WinBoat is shutting down.".to_string());
        }
        let install_dir = PathBuf::from(&config.vm.install_folder);
        fs::create_dir_all(&install_dir)
            .map_err(|e| format!("Failed creating install dir: {e}"))?;

        let (host_total_mib, host_available_mib) = read_host_memory_mib();
        let ram_ceiling_mib =
            resolve_vm_ram_ceiling_mib(&config.vm, host_total_mib, host_available_mib);
        // Guesthouse GPU-PV recommends <= 7 GiB on 15 GiB hosts so Linux keeps >= 8 GiB headroom
        let host_total_gib = host_total_mib / 1024;
        let gpupv_max_gib = host_total_gib
            .saturating_sub(8)
            .max(4)
            .max(7.min(host_total_gib.saturating_sub(4).max(4)));
        let gpupv_ram_gib = if config.vm.dynamic_memory {
            (ram_ceiling_mib / 1024).clamp(4, gpupv_max_gib)
        } else {
            (config.vm.ram_gb.max(4) as u64).min(host_total_gib.saturating_sub(4).max(4))
        };
        let cpu_count = resolve_vm_cpu_count(&config.vm);
        let disk_bus = resolve_disk_bus(&config.vm);

        let mut qemu_bin = "qemu-system-x86_64".to_string();
        let mut gpupv_spec: Option<GpuPvLaunchSpec> = None;
        let mut memfds: Option<MemfdPair> = None;
        let mut drivers_iso: Option<String> = None;
        let mut notes: Vec<String> = Vec::new();
        let mut effective_ram_mb = ram_ceiling_mib;

        if config.gpu.mode == GpuMode::Shared && !install_mode {
            let runtime = detect_shared_gpu_runtime();
            if runtime.installed {
                let gpus = enumerate_host_gpus();
                let selected = select_primary_gpu(&gpus, config.gpu.host_gpu_uuid.as_deref());
                let nvidia_gpu = selected
                    .filter(|g| g.vendor == GpuVendor::Nvidia && g.pci_bdf.is_some())
                    .or_else(|| {
                        gpus.iter()
                            .find(|g| g.vendor == GpuVendor::Nvidia && g.pci_bdf.is_some())
                    });

                if let (Some(gpu), Some(ref qbin), Some(ref dbin)) =
                    (nvidia_gpu, &runtime.qemu_binary, &runtime.daemon_binary)
                {
                    let bdf = gpu.pci_bdf.as_deref().unwrap();
                    let _ = ensure_nvidia_guest_driver(None)?;
                    write_nvidia_setup_json(bdf)?;

                    if config.gpu.attach_drivers_iso || !config.gpu.guest_drivers_ready() {
                        let iso_path = drivers_iso_path();
                        match build_guest_drivers_iso(&runtime, Some(gpu), &iso_path) {
                            Ok(_) => {
                                drivers_iso = Some(iso_path.to_string_lossy().to_string());
                            }
                            Err(err) => {
                                log_line(
                                    &winboat_log_path(),
                                    "WARN",
                                    &format!("Failed building GPU-PV guest driver ISO: {err}"),
                                );
                            }
                        }
                    }

                    let proj_dir = gpupv_project_dir();
                    let run_dir = gpupv_run_dir();
                    let ctrl_dir = gpupv_control_dir();
                    let notes_dir = gpupv_notes_dir();
                    fs::create_dir_all(&run_dir)
                        .map_err(|e| format!("Failed creating GPU-PV run dir: {e}"))?;
                    fs::create_dir_all(&ctrl_dir)
                        .map_err(|e| format!("Failed creating GPU-PV control dir: {e}"))?;
                    fs::create_dir_all(&notes_dir)
                        .map_err(|e| format!("Failed creating GPU-PV notes dir: {e}"))?;
                    let global_sock = run_dir.join("global.sock");
                    let vgpu_sock = run_dir.join("vgpu.sock");
                    for sock in [
                        "global.sock",
                        "vgpu.sock",
                        "frames.sock",
                        "qmp.sock",
                        "watch.sock",
                        "input.sock",
                        "display.sock",
                    ] {
                        let _ = fs::remove_file(run_dir.join(sock));
                    }

                    let window_fd = create_high_memfd("gpupv-iomem", GPUPV_WINDOW_GIB << 30)?;
                    let ram_fd = match create_high_memfd("gpupv-ram", gpupv_ram_gib << 30) {
                        Ok(fd) => fd,
                        Err(e) => {
                            unsafe { libc::close(window_fd) };
                            return Err(e);
                        }
                    };
                    memfds = Some(MemfdPair { window_fd, ram_fd });

                    let dlog = OpenOptions::new()
                        .create(true)
                        .write(true)
                        .truncate(true)
                        .open(gpupv_daemon_log_path())
                        .map_err(|e| format!("Failed opening gpupv-daemon.log: {e}"))?;
                    let derr = dlog
                        .try_clone()
                        .map_err(|e| format!("Failed cloning daemon log fd: {e}"))?;

                    let mut daemon_cmd = Command::new(dbin);
                    daemon_cmd
                        .arg(&proj_dir)
                        .env("GUESTHOUSE_STORE", guesthouse_store_dir())
                        .env("GUESTHOUSE_RAM", format!("{gpupv_ram_gib}G"))
                        .env("GUESTHOUSE_NVIDIA_CARD", bdf)
                        .env("GUESTHOUSE_CARD_RESERVE_MIB", "1024")
                        .stdin(Stdio::null())
                        .stdout(Stdio::from(dlog))
                        .stderr(Stdio::from(derr));
                    attach_memfds(&mut daemon_cmd, window_fd, ram_fd);

                    let mut daemon_child = daemon_cmd
                        .spawn()
                        .map_err(|e| format!("Failed spawning guesthouse-daemon: {e}"))?;
                    if let Some(pid) = daemon_child.id() {
                        let _ = fs::write(gpupv_daemon_pid_path(), pid.to_string());
                    }

                    let mut socks_ready = false;
                    for _ in 0..100 {
                        if let Ok(Some(st)) = daemon_child.try_wait() {
                            let tail = Self::tail_daemon_log();
                            let _ = fs::remove_file(gpupv_daemon_pid_path());
                            return Err(format!(
                                "Guesthouse GPU-PV daemon exited early ({st}):\n{tail}"
                            ));
                        }
                        if global_sock.exists() && vgpu_sock.exists() {
                            socks_ready = true;
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    if !socks_ready {
                        let _ = daemon_child.kill().await;
                        let _ = daemon_child.wait().await;
                        let tail = Self::tail_daemon_log();
                        return Err(format!(
                            "Timed out waiting for Guesthouse GPU-PV sockets:\n{tail}"
                        ));
                    }

                    {
                        let mut guard = self.handles.lock().await;
                        guard.gpupv_daemon = Some(daemon_child);
                    }

                    let phys_bits = detect_phys_address_bits();
                    qemu_bin = qbin.clone();
                    effective_ram_mb = gpupv_ram_gib * 1024;
                    gpupv_spec = Some(GpuPvLaunchSpec {
                        qemu_data_dir: runtime.qemu_data_dir.clone(),
                        run_dir: run_dir.to_string_lossy().to_string(),
                        global_sock: global_sock.to_string_lossy().to_string(),
                        vgpu_sock: vgpu_sock.to_string_lossy().to_string(),
                        window_base: window_base_for(phys_bits),
                        window_fd: GPUPV_WINDOW_FD,
                        ram_fd: GPUPV_RAM_FD,
                        ram_gib: gpupv_ram_gib,
                        nvidia_pci_identity: config.gpu.vendor_identity_staged,
                    });
                    notes.push(format!(
                        "Shared GPU (Guesthouse GPU-PV) active on {} ({gpupv_ram_gib} GiB RAM, Desktop & VNC both enabled).",
                        gpu.name
                    ));
                } else {
                    notes.push(
                        "No NVIDIA GPU found for Guesthouse GPU-PV — starting with virtual display."
                            .to_string(),
                    );
                }
            } else {
                notes.push(
                    "Guesthouse GPU-PV runtime not installed yet — starting with virtual display. Install it from Home or Configuration."
                        .to_string(),
                );
            }
        }

        let (ovmf_code, ovmf_vars_tmpl) = find_ovmf_paths();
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

        let shared_gpu_active = gpupv_spec.is_some();
        let ovmf_vars_path_str = ovmf_vars_path.to_string_lossy().to_string();
        if shared_gpu_active {
            let runtime = detect_shared_gpu_runtime();
            let (screen, refresh_hz) = probe_host_display_mode(&runtime);
            if let Err(err) = write_guesthouse_machine_json(
                &config.vm.disk_path,
                &ovmf_vars_path_str,
                cpu_count,
                gpupv_ram_gib,
                config.vm.enable_tpm,
                &screen,
                refresh_hz,
            ) {
                log_line(
                    &winboat_log_path(),
                    "WARN",
                    &format!("Failed writing Guesthouse machine.json: {err}"),
                );
            }
        }
        let spec = QemuLaunchSpec {
            config: config.clone(),
            ovmf_code_path,
            ovmf_vars_path: ovmf_vars_path_str,
            swtpm_sock_path: swtpm_sock,
            qmp_sock_path: qmp_sock.to_string_lossy().to_string(),
            oem_iso_path: oem_iso,
            drivers_iso_path: drivers_iso,
            install_mode,
            ram_ceiling_mib: effective_ram_mb,
            cpu_count,
            disk_bus,
            gpupv: gpupv_spec,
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

        // systemd-run --scope execs QEMU in place, so the memfds from pre_exec and the pid carry over
        let use_scope = systemd_user_scope_available();
        if use_scope {
            // Orphaned Samba helpers from a crashed QEMU can keep the previous transient scope active.
            Self::stop_stale_vm_scope();
        }
        let mut qemu_cmd = if use_scope {
            let mut c = Command::new("systemd-run");
            c.args([
                "--user",
                "--scope",
                "--quiet",
                &format!("--unit={SYSTEMD_VM_SCOPE_UNIT}"),
                "-p",
                "CPUWeight=100",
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

        if let Some(ref fds) = memfds {
            attach_memfds(&mut qemu_cmd, fds.window_fd, fds.ram_fd);
        }

        let mut child = qemu_cmd
            .spawn()
            .map_err(|e| format!("Failed spawning {qemu_bin}: {e}"))?;

        // Parent no longer needs memfd handles after both daemon & QEMU spawned
        drop(memfds);

        if let Some(pid) = child.id() {
            let _ = fs::write(qemu_pid_path(), pid.to_string());
            self.handles.lock().await.last_qemu_pid = Some(pid as i32);
        }

        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(Some(status)) = child.try_wait() {
            let tail = Self::tail_qemu_log();
            let err_msg = format!("QEMU exited immediately ({status}):\n{tail}");
            let aux = {
                let mut guard = self.handles.lock().await;
                guard.last_error = Some(err_msg.clone());
                Self::take_aux_handles(&mut guard)
            };
            Self::finish_aux_cleanup(aux, Some(&config.vm.install_folder)).await;
            return Err(err_msg);
        }

        if let Some(groups) = detect_core_groups() {
            Self::place_vcpus(&groups).await;
        }

        let mut guard = self.handles.lock().await;
        guard.last_error = None;
        guard.shared_gpu_active = shared_gpu_active;
        guard.gpu_identity = Some(config.gpu.vendor_identity_staged);
        guard.active_cpu_threads = cpu_count;
        guard.ram_ceiling_mb = effective_ram_mb;
        guard.qemu = Some(child);

        Ok(if notes.is_empty() {
            "QEMU VM started.".to_string()
        } else {
            notes.join(" ")
        })
    }

    pub async fn stop_vm(&self, config: &AppConfig, force: bool) -> Result<String, String> {
        let qemu_pid = self.active_qemu_pid().await;
        if let Some(pid) = qemu_pid {
            let mut guard = self.handles.lock().await;
            if guard.last_qemu_pid.is_none() {
                guard.last_qemu_pid = Some(pid);
            }
        }
        if !force {
            let sock = qmp_sock_path();
            if sock.exists() {
                if let Ok(mut qmp) = QmpClient::connect(&sock).await {
                    if let Ok(false) = qmp.query_status_running().await {
                        let _ = qmp.cont().await;
                    }
                    let _ = qmp.system_powerdown().await;
                    for _ in 0..45 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        if self.get_status().await == VmStatus::Stopped {
                            self.cleanup_runtime(&config.vm.install_folder).await;
                            return Ok("VM shut down cleanly.".to_string());
                        }
                    }
                }
            }
        }

        let qemu_child = {
            let mut guard = self.handles.lock().await;
            guard.last_error = None;
            guard.qemu.take()
        };
        if let Some(child) = qemu_child {
            terminate_child_gracefully(child, Duration::from_secs(3)).await;
        } else if let Some(pid) = Self::read_pid_alive(&qemu_pid_path()).or(qemu_pid) {
            terminate_pid_gracefully(pid, Duration::from_secs(3)).await;
        }
        self.cleanup_runtime(&config.vm.install_folder).await;
        Ok("VM stopped.".to_string())
    }

    pub async fn shutdown_everything(&self, config: &AppConfig) {
        self.handles.lock().await.shutting_down = true;
        let status = self.get_status().await;
        let alive = !matches!(status, VmStatus::Stopped | VmStatus::Error)
            || self.active_qemu_pid().await.is_some();
        if alive {
            log_line(&winboat_log_path(), "INFO", "Shutting down running VM...");
            let _ = self.stop_vm(config, false).await;
        }
        self.cleanup_runtime(&config.vm.install_folder).await;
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

    /// Adds to the disk's own size, which the config can be behind on: a size worked out from a
    /// stale config could be smaller than the disk and cut off its end.
    pub async fn expand_disk(&self, vm: &VmConfig, add_gb: u32) -> Result<DiskExpansion, String> {
        let disk = vm.disk_path.clone();
        let info = tokio::task::spawn_blocking(move || read_disk_image_info(&disk))
            .await
            .map_err(|e| e.to_string())??;
        let new_gb = bytes_to_gb_ceil(info.virtual_bytes).saturating_add(add_gb);
        let status = self.get_status().await;
        let mut warning = None;
        if matches!(status, VmStatus::Running | VmStatus::Paused) {
            let size_bytes = (new_gb as u64) * 1024 * 1024 * 1024;
            let mut qmp = QmpClient::connect(&qmp_sock_path()).await?;
            qmp.block_resize("disk0", size_bytes).await?;
            warning = tokio::task::spawn_blocking(guest_extend_storage_sync)
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
                .err();
        } else {
            let disk = vm.disk_path.clone();
            tokio::task::spawn_blocking(move || expand_disk_offline(&disk, &info.format, new_gb))
                .await
                .map_err(|e| e.to_string())??;
        }
        Ok(DiskExpansion { new_gb, warning })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_target_qemu_samba_cmdline() {
        let matching = b"/usr/sbin/smbd\0-s\0/tmp/qemu-smb.12345-abc/smb.conf\0";
        assert!(is_qemu_smb_cmdline(matching, 12345));
        assert!(!is_qemu_smb_cmdline(matching, 99999));

        let other_bin = b"/usr/bin/cat\0/tmp/qemu-smb.12345-abc/smb.conf\0";
        assert!(!is_qemu_smb_cmdline(other_bin, 12345));

        let system_smbd = b"/usr/sbin/smbd\0--foreground\0--no-process-group\0";
        assert!(!is_qemu_smb_cmdline(system_smbd, 12345));
    }

    #[tokio::test]
    async fn terminate_pid_gracefully_stops_process() {
        let mut child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep should spawn");
        let pid = child.id().expect("child pid") as i32;
        terminate_pid_gracefully(pid, Duration::from_secs(2)).await;
        let status = child.wait().await.expect("child wait");
        assert!(!status.success());
    }
}
