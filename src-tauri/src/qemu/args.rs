use crate::config::{AppConfig, DiskBus, DisplayAdapter};
use crate::constants::{
    GUESTHOUSE_AGENT_PORT, GUEST_API_PORT, GUEST_RDP_PORT, GUEST_UPDATE_PORT, HOST_API_PORT,
    HOST_RDP_PORT, HOST_UPDATE_PORT, HOST_VNC_DISPLAY,
};
use crate::gpu::runtime::{
    GPUPV_GLOBAL_INSTANCE, GPUPV_NVIDIA_DEVICE_ID, GPUPV_NVIDIA_VENDOR_ID, GPUPV_VGPU_INSTANCE,
    GPUPV_WINDOW_GIB,
};

#[derive(Debug, Clone)]
pub struct GpuPvLaunchSpec {
    pub qemu_data_dir: Option<String>,
    pub run_dir: String,
    pub global_sock: String,
    pub vgpu_sock: String,
    pub window_base: u64,
    pub window_fd: i32,
    pub ram_fd: i32,
    pub ram_gib: u64,
    pub nvidia_pci_identity: bool,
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
    pub gpupv: Option<GpuPvLaunchSpec>,
}

fn escape_qemu_opt(value: &str) -> String {
    value.replace(',', ",,")
}

pub fn build_qemu_args(spec: &QemuLaunchSpec) -> Result<Vec<String>, String> {
    let vm = &spec.config.vm;

    if vm.disk_path.trim().is_empty() {
        return Err("VM disk path is not configured".to_string());
    }

    let cpu_count = spec.cpu_count.max(2);
    let is_gpupv = spec.gpupv.is_some();
    let is_secboot = spec.ovmf_code_path.contains("secboot") && !is_gpupv;

    let mut args = vec![
        "-name".to_string(),
        "WinBoat,process=winboat-qemu".to_string(),
    ];

    if let Some(ref gpupv) = spec.gpupv {
        if let Some(ref data_dir) = gpupv.qemu_data_dir {
            args.extend(["-L".to_string(), data_dir.clone()]);
        }
        let ram_gib = gpupv.ram_gib.max(2);
        args.extend([
            "-machine".to_string(),
            "q35,accel=kvm,memory-backend=ram0".to_string(),
            "-m".to_string(),
            format!("{ram_gib}G"),
            "-smp".to_string(),
            format!("{cpu_count},sockets=1,dies=1,cores={cpu_count},threads=1"),
            "-cpu".to_string(),
            "host,hv-relaxed,hv-vapic,hv-spinlocks=0x1fff,hv-vpindex,hv-runtime,hv-time,hv-synic,hv-stimer,hv-stimer-direct,hv-frequencies,hv-reset,hv-ipi,hv-tlbflush,hv-reenlightenment,-svm,-vmx".to_string(),
        ]);
    } else {
        let ram_mib = spec.ram_ceiling_mib.max(2048);
        let machine_arg = if is_secboot {
            "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on,smm=on,memory-backend=mem0"
        } else {
            "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on,memory-backend=mem0"
        };
        args.extend([
            "-machine".to_string(),
            machine_arg.to_string(),
            "-m".to_string(),
            format!("{ram_mib}M"),
            "-object".to_string(),
            format!("memory-backend-memfd,id=mem0,size={ram_mib}M,share=on"),
            "-smp".to_string(),
            format!("{cpu_count},sockets=1,dies=1,cores={cpu_count},threads=1"),
            "-cpu".to_string(),
            "host,hv_relaxed,hv_vapic,hv_spinlocks=0x1fff,hv_time,hv_vpindex,hv_runtime,hv_synic,hv_stimer,hv_reset,hv_frequencies,hv_tlbflush,hv_ipi,hv_reenlightenment".to_string(),
        ]);
    }

    args.extend([
        "-rtc".to_string(),
        "base=localtime,clock=host,driftfix=slew".to_string(),
        "-global".to_string(),
        "kvm-pit.lost_tick_policy=discard".to_string(),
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

    // Dynamic host-shared memory balloon only in non-GPU-PV mode (GPU-PV pins DMA pages in RAM)
    if !is_gpupv {
        args.extend([
            "-device".to_string(),
            "virtio-balloon-pci,id=balloon0,deflate-on-oom=on,free-page-reporting=on,guest-stats-polling-interval=5".to_string(),
        ]);
    }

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

    // Shared GPU (NVIDIA 617.42 + GuesthouseDisplay) driver CD-ROM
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
         hostfwd=tcp:127.0.0.1:{HOST_API_PORT}-:{GUEST_API_PORT},\
         hostfwd=tcp:127.0.0.1:{HOST_UPDATE_PORT}-:{GUEST_UPDATE_PORT}"
    );
    if is_gpupv {
        // Port 0 lets QEMU pick one, which the desktop viewer reads from QEMU's monitor
        netdev.push_str(&format!(",hostfwd=tcp:127.0.0.1:0-:{GUESTHOUSE_AGENT_PORT}"));
    }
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

    if is_gpupv {
        args.extend([
            "-device".to_string(),
            "qemu-xhci,id=xhci,p2=7,p3=7".to_string(),
            "-device".to_string(),
            "usb-tablet,bus=xhci.0".to_string(),
            "-device".to_string(),
            "usb-mouse,bus=xhci.0".to_string(),
            "-audiodev".to_string(),
            "pipewire,id=sound".to_string(),
            "-device".to_string(),
            "ich9-intel-hda".to_string(),
            "-device".to_string(),
            "hda-duplex,audiodev=sound".to_string(),
            // Guesthouse's agent only runs in a Windows that has this controller. The fixed slot
            // is the one Guesthouse uses and leaves the other devices where Windows knows them.
            "-device".to_string(),
            "virtio-serial-pci,id=agent-serial,bus=pcie.0,addr=0x1d".to_string(),
        ]);
    } else {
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
    }

    // Display + Guesthouse Hyper-V GPU-PV devices
    if let Some(ref gpupv) = spec.gpupv {
        let win_base = gpupv.window_base;
        let win_size = GPUPV_WINDOW_GIB << 30;
        let ram_gib = gpupv.ram_gib.max(2);
        args.extend([
            "-vga".to_string(),
            "std".to_string(),
            "-global".to_string(),
            "VGA.xres=1920".to_string(),
            "-global".to_string(),
            "VGA.yres=1080".to_string(),
            "-global".to_string(),
            "VGA.vgamem_mb=16".to_string(),
            "-device".to_string(),
            format!("vmbus-bridge,mmio-base={win_base:#x},mmio-size={win_size:#x}"),
            "-device".to_string(),
            "hv-timesync".to_string(),
            "-chardev".to_string(),
            format!(
                "socket,id=gpg,path={},reconnect-ms=500",
                escape_qemu_opt(&gpupv.global_sock)
            ),
            "-object".to_string(),
            format!(
                "memory-backend-file,id=gpio,size={GPUPV_WINDOW_GIB}G,mem-path=/proc/self/fd/{},share=on",
                gpupv.window_fd
            ),
            "-device".to_string(),
            format!(
                "gpupv-global,chardev=gpg,instanceid={GPUPV_GLOBAL_INSTANCE},iomem=gpio,iomem-base={win_base:#x}"
            ),
            "-chardev".to_string(),
            format!(
                "socket,id=gpv,path={},reconnect-ms=500",
                escape_qemu_opt(&gpupv.vgpu_sock)
            ),
            "-device".to_string(),
            format!("gpupv-vgpu,chardev=gpv,instanceid={GPUPV_VGPU_INSTANCE}"),
            "-object".to_string(),
            format!(
                "memory-backend-file,id=ram0,size={ram_gib}G,mem-path=/proc/self/fd/{},share=on,align=2M",
                gpupv.ram_fd
            ),
            "-device".to_string(),
            if gpupv.nvidia_pci_identity {
                format!(
                    "gpupv-render,channel={GPUPV_VGPU_INSTANCE},hostcaps=1,version=43,vendor-id={:#06x},device-id={:#06x}",
                    GPUPV_NVIDIA_VENDOR_ID, GPUPV_NVIDIA_DEVICE_ID
                )
            } else {
                format!("gpupv-render,channel={GPUPV_VGPU_INSTANCE},hostcaps=1,version=43")
            },
        ]);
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

    if let Some(ref gpupv) = spec.gpupv {
        args.extend(["-display".to_string(), "dbus,p2p=yes".to_string()]);
        for sock_name in ["qmp.sock", "watch.sock", "input.sock", "display.sock"] {
            args.extend([
                "-qmp".to_string(),
                format!("unix:{}/{sock_name},server=on,wait=off", gpupv.run_dir),
            ]);
        }
    } else {
        args.extend(["-display".to_string(), "none".to_string()]);
    }
    args.extend([
        "-vnc".to_string(),
        format!("127.0.0.1:{HOST_VNC_DISPLAY}"),
    ]);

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
            gpupv: None,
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
        assert!(joined.contains("hostfwd=tcp:127.0.0.1:47273-:3389"));
        assert!(!joined.contains("hostfwd=udp:"));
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
    fn builds_guesthouse_gpupv_with_vga_vnc_and_no_balloon() {
        let mut spec = base_spec();
        spec.drivers_iso_path = Some("/tmp/winboat-drivers.iso".to_string());
        spec.gpupv = Some(GpuPvLaunchSpec {
            qemu_data_dir: Some("/opt/gh/qemu/pc-bios".to_string()),
            run_dir: "/tmp/run".to_string(),
            global_sock: "/tmp/run/global.sock".to_string(),
            vgpu_sock: "/tmp/run/vgpu.sock".to_string(),
            window_base: 0x40_0000_0000,
            window_fd: 12,
            ram_fd: 13,
            ram_gib: 7,
            nvidia_pci_identity: false,
        });
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("-L /opt/gh/qemu/pc-bios"));
        assert!(joined.contains("-machine q35,accel=kvm,memory-backend=ram0"));
        assert!(joined.contains("-m 7G"));
        assert!(joined.contains("hv-stimer-direct"));
        assert!(joined.contains("-svm,-vmx"));
        assert!(joined.contains("-vga std"));
        assert!(joined.contains("-display dbus,p2p=yes"));
        assert!(joined.contains("-vnc 127.0.0.1:0"));
        assert!(joined.contains("-audiodev pipewire,id=sound"));
        assert!(joined.contains("usb-mouse,bus=xhci.0"));
        assert!(joined.contains("unix:/tmp/run/qmp.sock,server=on,wait=off"));
        assert!(joined.contains("unix:/tmp/run/watch.sock,server=on,wait=off"));
        assert!(joined.contains("unix:/tmp/run/input.sock,server=on,wait=off"));
        assert!(joined.contains("unix:/tmp/run/display.sock,server=on,wait=off"));
        assert!(joined.contains("vmbus-bridge,mmio-base=0x4000000000,mmio-size=0x1000000000"));
        assert!(joined.contains("memory-backend-file,id=gpio,size=64G,mem-path=/proc/self/fd/12,share=on"));
        assert!(joined.contains("memory-backend-file,id=ram0,size=7G,mem-path=/proc/self/fd/13,share=on,align=2M"));
        assert!(joined.contains("gpupv-render,channel=7a1e2f30-4c55-4d6e-9f10-0123456789ab,hostcaps=1,version=43"));
        assert!(!joined.contains("vendor-id="));
        assert!(joined.contains("ide-cd,drive=cddrv,bus=ide.3"));
        assert!(joined.contains(",hostfwd=tcp:127.0.0.1:0-:8765"));
        assert!(joined.contains("virtio-serial-pci,id=agent-serial,bus=pcie.0,addr=0x1d"));
        assert!(!joined.contains("virtio-balloon-pci"));
        assert!(!joined.contains("virtio-gpu-av-pci"));

        spec.gpupv.as_mut().unwrap().nvidia_pci_identity = true;
        let joined_nv = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined_nv.contains("gpupv-render,channel=7a1e2f30-4c55-4d6e-9f10-0123456789ab,hostcaps=1,version=43,vendor-id=0x10de,device-id=0x2bfe"));
    }

    #[test]
    fn assigns_distinct_ide_buses_to_all_cdroms() {
        let mut spec = base_spec();
        spec.install_mode = true;
        spec.config.vm.windows_iso_path = Some("/tmp/win.iso".to_string());
        spec.oem_iso_path = Some("/tmp/oem.iso".to_string());
        spec.config.vm.virtio_iso_path = Some("/tmp/virtio.iso".to_string());
        spec.drivers_iso_path = Some("/tmp/drv.iso".to_string());
        let joined = build_qemu_args(&spec).unwrap().join(" ");
        assert!(joined.contains("ide-cd,drive=cdwin,bus=ide.0,bootindex=2"));
        assert!(joined.contains("ide-cd,drive=cdoem,bus=ide.1"));
        assert!(joined.contains("ide-cd,drive=cdvirtio,bus=ide.2"));
        assert!(joined.contains("ide-cd,drive=cddrv,bus=ide.3"));
    }
}
