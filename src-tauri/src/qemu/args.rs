use crate::config::{AppConfig, DiskBus, DisplayAdapter};
use crate::constants::{
    GUEST_API_PORT, GUEST_RDP_PORT, GUEST_UPDATE_PORT, HOST_API_PORT, HOST_RDP_PORT,
    HOST_UPDATE_PORT, HOST_VNC_DISPLAY,
};

#[derive(Debug, Clone)]
pub struct SharedGpuLaunchSpec {
    pub host_gpu_arg: String,
    pub executor_path: String,
    pub qemu_data_dir: Option<String>,
    pub vram_reserve_mib: u32,
    pub host_window_mib: u32,
    pub display_active: bool,
    pub render_only_gpu_arg: Option<String>,
    pub avgpu_log_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct QemuLaunchSpec {
    pub config: AppConfig,
    pub ovmf_code_path: String,
    pub ovmf_vars_path: String,
    pub swtpm_sock_path: Option<String>,
    pub qmp_sock_path: String,
    pub oem_iso_path: Option<String>,
    pub drivers_iso_path: Option<String>,
    pub install_mode: bool,
    pub ram_ceiling_mib: u64,
    pub cpu_count: u32,
    pub disk_bus: DiskBus,
    pub shared_gpu: Option<SharedGpuLaunchSpec>,
}

fn escape_qemu_opt(value: &str) -> String {
    value.replace(',', ",,")
}

pub fn build_qemu_args(spec: &QemuLaunchSpec) -> Result<Vec<String>, String> {
    let vm = &spec.config.vm;

    if vm.disk_path.trim().is_empty() {
        return Err("VM disk path is not configured".to_string());
    }

    let ram_mib = spec.ram_ceiling_mib.max(2048);
    let cpu_count = spec.cpu_count.max(2);
    let is_secboot = spec.ovmf_code_path.contains("secboot") && spec.shared_gpu.is_none();

    let machine_arg = if is_secboot {
        "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on,smm=on,memory-backend=mem0"
            .to_string()
    } else {
        "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on,memory-backend=mem0".to_string()
    };

    let mut args = vec![
        "-name".to_string(),
        "WinBoat,process=winboat-qemu".to_string(),
        "-machine".to_string(),
        machine_arg,
        "-m".to_string(),
        format!("{ram_mib}M"),
        "-object".to_string(),
        format!("memory-backend-memfd,id=mem0,size={ram_mib}M,share=on"),
        "-smp".to_string(),
        format!("{cpu_count},sockets=1,dies=1,cores={cpu_count},threads=1"),
    ];

    // Full Hyper-V enlightenments for low-overhead Windows scheduling on KVM
    let cpu_flags = [
        "host",
        "hv_relaxed",
        "hv_vapic",
        "hv_spinlocks=0x1fff",
        "hv_time",
        "hv_vpindex",
        "hv_runtime",
        "hv_synic",
        "hv_stimer",
        "hv_reset",
        "hv_frequencies",
        "hv_tlbflush",
        "hv_ipi",
        "hv_reenlightenment",
    ];
    args.push("-cpu".to_string());
    args.push(cpu_flags.join(","));

    args.extend([
        "-rtc".to_string(),
        "base=localtime,clock=host,driftfix=slew".to_string(),
        "-drive".to_string(),
        format!(
            "if=pflash,format=raw,readonly=on,file={}",
            spec.ovmf_code_path
        ),
        "-drive".to_string(),
        format!("if=pflash,format=raw,file={}", spec.ovmf_vars_path),
    ]);
    if is_secboot {
        args.extend([
            "-global".to_string(),
            "driver=cfi.pflash01,property=secure,value=on".to_string(),
        ]);
    }

    if let Some(ref tpm_sock) = spec.swtpm_sock_path {
        args.extend([
            "-chardev".to_string(),
            format!("socket,id=chrtpm,path={tpm_sock}"),
            "-tpmdev".to_string(),
            "emulator,id=tpm0,chardev=chrtpm".to_string(),
            "-device".to_string(),
            "tpm-crb,tpmdev=tpm0".to_string(),
        ]);
    }

    // Thin-provisioned storage with TRIM/unmap & zero detection
    let fmt = if vm.disk_format.is_empty() {
        "qcow2"
    } else {
        vm.disk_format.as_str()
    };
    let disk_drive_arg = format!(
        "file={},format={},if=none,id=disk0,cache=writeback,discard=unmap,detect-zeroes=unmap",
        escape_qemu_opt(&vm.disk_path),
        fmt
    );
    match spec.disk_bus {
        DiskBus::Nvme | DiskBus::Auto => {
            args.extend([
                "-drive".to_string(),
                disk_drive_arg,
                "-device".to_string(),
                "nvme,drive=disk0,serial=WINBOAT-SYSTEM,bootindex=1".to_string(),
            ]);
        }
        DiskBus::VirtioBlk => {
            args.extend([
                "-drive".to_string(),
                disk_drive_arg,
                "-device".to_string(),
                "virtio-blk-pci,drive=disk0,discard=on,write-zeroes=on,bootindex=1".to_string(),
            ]);
        }
        DiskBus::Ahci => {
            args.extend([
                "-device".to_string(),
                "ich9-ahci,id=ahci".to_string(),
                "-drive".to_string(),
                disk_drive_arg,
                "-device".to_string(),
                "ide-hd,drive=disk0,bus=ahci.0,bootindex=1".to_string(),
            ]);
        }
    }

    // Dynamic host-shared memory balloon with free-page reporting
    args.extend([
        "-device".to_string(),
        "virtio-balloon-pci,id=balloon0,deflate-on-oom=on,free-page-reporting=on,guest-stats-polling-interval=5".to_string(),
    ]);

    // Install CD-ROMs on distinct q35 IDE buses
    if spec.install_mode {
        if let Some(ref win_iso) = vm.windows_iso_path {
            if !win_iso.trim().is_empty() {
                args.extend([
                    "-drive".to_string(),
                    format!("file={},media=cdrom,if=none,id=cdwin", escape_qemu_opt(win_iso)),
                    "-device".to_string(),
                    "ide-cd,drive=cdwin,bus=ide.0,bootindex=2".to_string(),
                ]);
            }
        }
        if let Some(ref oem_iso) = spec.oem_iso_path {
            args.extend([
                "-drive".to_string(),
                format!("file={},media=cdrom,if=none,id=cdoem", escape_qemu_opt(oem_iso)),
                "-device".to_string(),
                "ide-cd,drive=cdoem,bus=ide.1".to_string(),
            ]);
        }
        if let Some(ref virtio_iso) = vm.virtio_iso_path {
            if !virtio_iso.trim().is_empty() {
                args.extend([
                    "-drive".to_string(),
                    format!(
                        "file={},media=cdrom,if=none,id=cdvirtio",
                        escape_qemu_opt(virtio_iso)
                    ),
                    "-device".to_string(),
                    "ide-cd,drive=cdvirtio,bus=ide.2".to_string(),
                ]);
            }
        }
    }

    // Shared GPU & Balloon driver CD-ROM (can stay attached post-install until drivers are installed)
    if let Some(ref drv_iso) = spec.drivers_iso_path {
        if !drv_iso.trim().is_empty() {
            args.extend([
                "-drive".to_string(),
                format!("file={},media=cdrom,if=none,id=cddrv", escape_qemu_opt(drv_iso)),
                "-device".to_string(),
                "ide-cd,drive=cddrv,bus=ide.3".to_string(),
            ]);
        }
    }

    let mut netdev = format!(
        "user,id=net0,\
         hostfwd=tcp:127.0.0.1:{HOST_RDP_PORT}-:{GUEST_RDP_PORT},\
         hostfwd=udp:127.0.0.1:{HOST_RDP_PORT}-:{GUEST_RDP_PORT},\
         hostfwd=tcp:127.0.0.1:{HOST_API_PORT}-:{GUEST_API_PORT},\
         hostfwd=tcp:127.0.0.1:{HOST_UPDATE_PORT}-:{GUEST_UPDATE_PORT}"
    );
    if vm.shared_folder_enabled && !vm.shared_folder_path.trim().is_empty() {
        if !crate::specs::command_exists("smbd") {
            return Err(
                "Samba (smbd) is required for Shared Folder. Install samba or disable Shared Folder in Configuration."
                    .to_string(),
            );
        }
        netdev.push_str(&format!(",smb={}", vm.shared_folder_path));
    }
    args.extend([
        "-netdev".to_string(),
        netdev,
        "-device".to_string(),
        if vm.use_virtio {
            "virtio-net-pci,netdev=net0".to_string()
        } else {
            "e1000e,netdev=net0".to_string()
        },
    ]);

    args.extend([
        "-device".to_string(),
        "qemu-xhci,id=xhci".to_string(),
        "-device".to_string(),
        "usb-tablet,bus=xhci.0".to_string(),
        "-device".to_string(),
        "ich9-intel-hda".to_string(),
        "-device".to_string(),
        "hda-duplex".to_string(),
    ]);

    // Display + Shared Dynamic GPU (accel-virt)
    if let Some(ref gpu) = spec.shared_gpu {
        if let Some(ref data_dir) = gpu.qemu_data_dir {
            args.extend(["-L".to_string(), data_dir.clone()]);
        }

        let use_av_display = gpu.display_active && !spec.install_mode;
        if use_av_display {
            args.extend(["-vga".to_string(), "none".to_string()]);
        } else {
            // Safe bring-up: keep VGA active until avgpu.sys is installed inside Windows
            args.extend([
                "-vga".to_string(),
                "none".to_string(),
                "-device".to_string(),
                "VGA,vgamem_mb=64,edid=on,xres=1920,yres=1080".to_string(),
            ]);
        }

        let mut dev = format!(
            "virtio-gpu-av-pci,id=winboat-gpu,bus=pcie.0,addr=0x11,host-gpu={},executor={}",
            escape_qemu_opt(&gpu.host_gpu_arg),
            escape_qemu_opt(&gpu.executor_path)
        );
        if use_av_display {
            dev.push_str(&format!(
                ",max_outputs=1,vectors=11,hostmem={}M",
                gpu.host_window_mib.max(1024)
            ));
        } else {
            dev.push_str(",max_outputs=0,vectors=11");
        }
        if gpu.vram_reserve_mib > 0 {
            dev.push_str(&format!(",vram-reserve={}", gpu.vram_reserve_mib));
        }
        if use_av_display && gpu.render_only_gpu_arg.is_some() {
            dev.push_str(",hybrid=integrated");
        }
        args.extend(["-device".to_string(), dev]);

        if use_av_display {
            if let Some(ref render_arg) = gpu.render_only_gpu_arg {
                let mut rdev = format!(
                    "virtio-gpu-av-pci,id=winboat-gpu-dgpu,bus=pcie.0,addr=0x12,host-gpu={},executor={},display=off,max_outputs=0,vectors=11,hybrid=discrete",
                    escape_qemu_opt(render_arg),
                    escape_qemu_opt(&gpu.executor_path)
                );
                if gpu.vram_reserve_mib > 0 {
                    rdev.push_str(&format!(",vram-reserve={}", gpu.vram_reserve_mib));
                }
                args.extend(["-device".to_string(), rdev]);
            }
        }

        if let Some(ref log_path) = gpu.avgpu_log_path {
            args.extend([
                "-chardev".to_string(),
                format!("file,id=avgpu-log,path={},append=on", escape_qemu_opt(log_path)),
                "-device".to_string(),
                "isa-debugcon,iobase=0x402,chardev=avgpu-log".to_string(),
            ]);
        }
    } else {
        let adapter = if spec.install_mode {
            DisplayAdapter::Std
        } else {
            vm.display_adapter.clone()
        };
        match adapter {
            DisplayAdapter::Virtio => {
                args.extend([
                    "-vga".to_string(),
                    "none".to_string(),
                    "-device".to_string(),
                    "virtio-vga,edid=on,xres=1920,yres=1080".to_string(),
                ]);
            }
            DisplayAdapter::Std => {
                args.extend([
                    "-vga".to_string(),
                    "none".to_string(),
                    "-device".to_string(),
                    "VGA,vgamem_mb=64,edid=on,xres=1920,yres=1080".to_string(),
                ]);
            }
            DisplayAdapter::None => {
                args.extend(["-vga".to_string(), "none".to_string()]);
            }
        }
    }

    args.extend(["-display".to_string(), "none".to_string()]);
    if vm.vnc_enabled || spec.install_mode {
        args.extend([
            "-vnc".to_string(),
            format!("127.0.0.1:{HOST_VNC_DISPLAY}"),
        ]);
    }

    args.extend([
        "-qmp".to_string(),
        format!("unix:{},server=on,wait=off", spec.qmp_sock_path),
    ]);

    for extra in &vm.extra_qemu_args {
        if !extra.trim().is_empty() {
            args.push(extra.clone());
        }
    }

    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_spec() -> QemuLaunchSpec {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: Some("/tmp/swtpm.sock".to_string()),
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: None,
            drivers_iso_path: None,
            install_mode: false,
            ram_ceiling_mib: 12_288,
            cpu_count: 16,
            disk_bus: DiskBus::Nvme,
            shared_gpu: None,
        }
    }

    #[test]
    fn builds_dynamic_memfd_balloon_and_nvme_discard() {
        let spec = base_spec();
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("-m 12288M"));
        assert!(joined.contains("memory-backend-memfd,id=mem0,size=12288M,share=on"));
        assert!(joined.contains("memory-backend=mem0"));
        assert!(joined.contains("-smp 16,sockets=1,dies=1,cores=16,threads=1"));
        assert!(joined.contains("virtio-balloon-pci,id=balloon0,deflate-on-oom=on,free-page-reporting=on,guest-stats-polling-interval=5"));
        assert!(joined.contains("discard=unmap,detect-zeroes=unmap"));
        assert!(joined.contains("nvme,drive=disk0,serial=WINBOAT-SYSTEM,bootindex=1"));
        assert!(!joined.contains("vfio-pci"));
    }

    #[test]
    fn preserves_virtioblk_and_ahci_for_existing_vms() {
        let mut spec = base_spec();
        spec.disk_bus = DiskBus::VirtioBlk;
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("virtio-blk-pci,drive=disk0,discard=on,write-zeroes=on,bootindex=1"));

        spec.disk_bus = DiskBus::Ahci;
        let joined2 = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined2.contains("ich9-ahci"));
        assert!(joined2.contains("ide-hd,drive=disk0,bus=ahci.0,bootindex=1"));
    }

    #[test]
    fn shared_gpu_safe_bringup_keeps_vga_and_max_outputs_zero() {
        let mut spec = base_spec();
        spec.drivers_iso_path = Some("/tmp/winboat-drivers.iso".to_string());
        spec.shared_gpu = Some(SharedGpuLaunchSpec {
            host_gpu_arg: "60270462-2264-2a5f-8f5e-06e54db2f04b".to_string(),
            executor_path: "/opt/rt/libav_executor.so".to_string(),
            qemu_data_dir: Some("/opt/rt/share".to_string()),
            vram_reserve_mib: 1024,
            host_window_mib: 4096,
            display_active: false,
            render_only_gpu_arg: None,
            avgpu_log_path: Some("/tmp/avgpu.log".to_string()),
        });
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("VGA,vgamem_mb=64,edid=on,xres=1920,yres=1080"));
        assert!(joined.contains("virtio-gpu-av-pci,id=winboat-gpu,bus=pcie.0,addr=0x11"));
        assert!(joined.contains("max_outputs=0,vectors=11,vram-reserve=1024"));
        assert!(!joined.contains("hostmem="));
        assert!(joined.contains("ide-cd,drive=cddrv,bus=ide.3"));
        assert!(joined.contains("isa-debugcon,iobase=0x402,chardev=avgpu-log"));
    }

    #[test]
    fn shared_gpu_active_display_and_hybrid_dual_gpu() {
        let mut spec = base_spec();
        spec.shared_gpu = Some(SharedGpuLaunchSpec {
            host_gpu_arg: "igpu-uuid".to_string(),
            executor_path: "/opt/rt/libav_executor.so".to_string(),
            qemu_data_dir: None,
            vram_reserve_mib: 1024,
            host_window_mib: 4096,
            display_active: true,
            render_only_gpu_arg: Some("dgpu-uuid".to_string()),
            avgpu_log_path: None,
        });
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(!joined.contains("VGA,vgamem_mb=64"));
        assert!(joined.contains("max_outputs=1,vectors=11,hostmem=4096M,vram-reserve=1024,hybrid=integrated"));
        assert!(joined.contains("virtio-gpu-av-pci,id=winboat-gpu-dgpu,bus=pcie.0,addr=0x12,host-gpu=dgpu-uuid"));
        assert!(joined.contains("display=off,max_outputs=0,vectors=11,hybrid=discrete"));
    }

    #[test]
    fn assigns_distinct_ide_buses_to_all_cdroms() {
        let mut spec = base_spec();
        spec.install_mode = true;
        spec.config.vm.windows_iso_path = Some("/tmp/win11.iso".to_string());
        spec.config.vm.virtio_iso_path = Some("/tmp/virtio.iso".to_string());
        spec.oem_iso_path = Some("/tmp/oem.iso".to_string());
        spec.drivers_iso_path = Some("/tmp/drv.iso".to_string());
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("ide-cd,drive=cdwin,bus=ide.0,bootindex=2"));
        assert!(joined.contains("ide-cd,drive=cdoem,bus=ide.1"));
        assert!(joined.contains("ide-cd,drive=cdvirtio,bus=ide.2"));
        assert!(joined.contains("ide-cd,drive=cddrv,bus=ide.3"));
    }
}
