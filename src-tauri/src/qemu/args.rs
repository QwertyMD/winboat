use crate::config::{AppConfig, DisplayAdapter};
use crate::constants::{
    GUEST_API_PORT, GUEST_RDP_PORT, GUEST_UPDATE_PORT, HOST_API_PORT, HOST_RDP_PORT,
    HOST_UPDATE_PORT, HOST_VNC_DISPLAY,
};
use crate::gpu::topology::GpuDevice;

#[derive(Debug, Clone)]
pub struct QemuLaunchSpec {
    pub config: AppConfig,
    pub ovmf_code_path: String,
    pub ovmf_vars_path: String,
    pub swtpm_sock_path: Option<String>,
    pub qmp_sock_path: String,
    pub oem_iso_path: Option<String>,
    pub install_mode: bool,
    pub vfio_gpu: Option<GpuDevice>,
    pub acpi_table_path: Option<String>,
}

pub fn build_qemu_args(spec: &QemuLaunchSpec) -> Result<Vec<String>, String> {
    let vm = &spec.config.vm;
    let gpu_cfg = &spec.config.gpu;

    if vm.disk_path.trim().is_empty() {
        return Err("VM disk path is not configured".to_string());
    }

    let is_secboot = spec.ovmf_code_path.contains("secboot");
    let machine_arg = if is_secboot {
        "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on,smm=on".to_string()
    } else {
        "type=q35,accel=kvm,usb=off,vmport=off,kernel-irqchip=on".to_string()
    };

    let mut args = vec![
        "-name".to_string(),
        "WinBoat,process=winboat-qemu".to_string(),
        "-machine".to_string(),
        machine_arg,
        "-m".to_string(),
        format!("{}G", vm.ram_gb.max(2)),
        "-smp".to_string(),
        format!(
            "{},sockets=1,dies=1,cores={},threads=1",
            vm.cpu_cores.max(2),
            vm.cpu_cores.max(2)
        ),
    ];

    // CPU flags: Hyper-V enlightenments + NVIDIA VFIO Error 43 mitigations
    let mut cpu_flags = vec![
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
    ];
    if spec.vfio_gpu.is_some() && gpu_cfg.hide_kvm {
        cpu_flags.push("kvm=off");
        cpu_flags.push("hv_vendor_id=WinBoat01234");
    }
    if spec.vfio_gpu.is_some() && gpu_cfg.hide_hypervisor_bit {
        cpu_flags.push("-hypervisor");
    }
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

    let fmt = if vm.disk_format.is_empty() {
        "qcow2"
    } else {
        vm.disk_format.as_str()
    };
    if vm.use_virtio {
        args.extend([
            "-drive".to_string(),
            format!(
                "file={},format={},if=none,id=disk0,cache=writeback,discard=unmap",
                vm.disk_path, fmt
            ),
            "-device".to_string(),
            "virtio-blk-pci,drive=disk0,bootindex=1".to_string(),
        ]);
    } else {
        args.extend([
            "-device".to_string(),
            "ich9-ahci,id=ahci".to_string(),
            "-drive".to_string(),
            format!(
                "file={},format={},if=none,id=disk0,cache=writeback,discard=unmap",
                vm.disk_path, fmt
            ),
            "-device".to_string(),
            "ide-hd,drive=disk0,bus=ahci.0,bootindex=1".to_string(),
        ]);
    }

    if spec.install_mode {
        if let Some(ref win_iso) = vm.windows_iso_path {
            if !win_iso.trim().is_empty() {
                args.extend([
                    "-drive".to_string(),
                    format!("file={win_iso},media=cdrom,if=none,id=cdwin"),
                    "-device".to_string(),
                    "ide-cd,drive=cdwin,bus=ide.0,bootindex=2".to_string(),
                ]);
            }
        }
        if let Some(ref oem_iso) = spec.oem_iso_path {
            args.extend([
                "-drive".to_string(),
                format!("file={oem_iso},media=cdrom,if=none,id=cdoem"),
                "-device".to_string(),
                "ide-cd,drive=cdoem,bus=ide.1".to_string(),
            ]);
        }
        if let Some(ref virtio_iso) = vm.virtio_iso_path {
            if !virtio_iso.trim().is_empty() {
                args.extend([
                    "-drive".to_string(),
                    format!("file={virtio_iso},media=cdrom,if=none,id=cdvirtio"),
                    "-device".to_string(),
                    "ide-cd,drive=cdvirtio,bus=ide.2".to_string(),
                ]);
            }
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

    // Display adapter + headless VNC console (never fails on missing GTK/SDL UI plugin)
    let adapter = if spec.install_mode {
        DisplayAdapter::Std
    } else if spec.vfio_gpu.is_some() && gpu_cfg.disable_virtual_display_when_passthrough {
        DisplayAdapter::None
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

    args.extend(["-display".to_string(), "none".to_string()]);
    if vm.vnc_enabled || spec.install_mode {
        args.extend([
            "-vnc".to_string(),
            format!("127.0.0.1:{HOST_VNC_DISPLAY}"),
        ]);
    }

    // QMP Unix socket
    args.extend([
        "-qmp".to_string(),
        format!("unix:{},server=on,wait=off", spec.qmp_sock_path),
    ]);

    // VFIO GPU Passthrough behind dedicated PCIe root port (no x-vga=on on UEFI/OVMF)
    if let Some(ref gpu) = spec.vfio_gpu {
        args.extend([
            "-device".to_string(),
            "pcie-root-port,id=gpu_port0,bus=pcie.0,slot=0x10,chassis=1,multifunction=on".to_string(),
        ]);

        let members = if gpu_cfg.include_group_members {
            gpu.group_members.as_slice()
        } else {
            std::slice::from_ref(&gpu.primary)
        };

        let mut sub_fn = 0_usize;
        for member in members {
            let is_primary = member.bdf == gpu.primary.bdf;
            let addr = if is_primary {
                "0x0.0".to_string()
            } else {
                sub_fn += 1;
                format!("0x0.{sub_fn}")
            };

            let mut vfio_arg = format!(
                "vfio-pci,host={},bus=gpu_port0,addr={}",
                member.bdf, addr
            );
            if is_primary {
                vfio_arg.push_str(",multifunction=on");
                if let Some(ref rom) = gpu_cfg.vbios_rom_path {
                    if !rom.trim().is_empty() {
                        vfio_arg.push_str(&format!(",romfile={rom}"));
                    }
                }
            }
            args.extend(["-device".to_string(), vfio_arg]);
        }

        if let Some(ref acpi_path) = spec.acpi_table_path {
            args.extend([
                "-acpitable".to_string(),
                format!("file={acpi_path}"),
            ]);
        }
    }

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
    use crate::gpu::topology::{GpuVendor, PciFunction};

    fn sample_nvidia() -> GpuDevice {
        let vga = PciFunction {
            bdf: "0000:01:00.0".to_string(),
            pci_class: "030000".to_string(),
            vendor_id: "10de".to_string(),
            device_id: "28e0".to_string(),
            subsystem_vendor: "17aa".to_string(),
            subsystem_device: "3d06".to_string(),
            driver: Some("vfio-pci".to_string()),
            iommu_group: 13,
            name: "RTX 4060 Mobile".to_string(),
            is_vga: true,
            is_audio: false,
        };
        let audio = PciFunction {
            bdf: "0000:01:00.1".to_string(),
            pci_class: "040300".to_string(),
            vendor_id: "10de".to_string(),
            device_id: "22be".to_string(),
            subsystem_vendor: "17aa".to_string(),
            subsystem_device: "3d06".to_string(),
            driver: Some("vfio-pci".to_string()),
            iommu_group: 13,
            name: "AD107 Audio".to_string(),
            is_vga: false,
            is_audio: true,
        };
        GpuDevice {
            primary: vga.clone(),
            vendor: GpuVendor::Nvidia,
            name: vga.name.clone(),
            iommu_group: 13,
            isolated: true,
            is_boot_vga: false,
            is_mobile_nvidia: true,
            group_members: vec![vga, audio],
            group_blockers: vec![],
        }
    }

    #[test]
    fn builds_vfio_args_without_xvga_or_hash_comments() {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        cfg.gpu.enabled = true;
        cfg.gpu.vbios_rom_path = Some("/tmp/4060.rom".to_string());

        let spec = QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: Some("/tmp/swtpm.sock".to_string()),
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: None,
            install_mode: false,
            vfio_gpu: Some(sample_nvidia()),
            acpi_table_path: Some("/tmp/ssdt-battery.aml".to_string()),
        };

        let args = build_qemu_args(&spec).unwrap();
        let joined = args.join(" ");
        assert!(!joined.contains("x-vga=on"));
        assert!(!args.iter().any(|a| a.starts_with('#')));
        assert!(joined.contains("pcie-root-port,id=gpu_port0,bus=pcie.0,slot=0x10"));
        assert!(joined.contains("vfio-pci,host=0000:01:00.0,bus=gpu_port0,addr=0x0.0,multifunction=on,romfile=/tmp/4060.rom"));
        assert!(joined.contains("vfio-pci,host=0000:01:00.1,bus=gpu_port0,addr=0x0.1"));
        assert!(joined.contains("kvm=off,hv_vendor_id=WinBoat01234"));
        assert!(joined.contains("-acpitable file=/tmp/ssdt-battery.aml"));
    }

    #[test]
    fn builds_non_virtio_ahci_and_e1000e_by_default() {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        let spec = QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: None,
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: None,
            install_mode: false,
            vfio_gpu: None,
            acpi_table_path: None,
        };
        let args = build_qemu_args(&spec).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("ich9-ahci"));
        assert!(joined.contains("e1000e,netdev=net0"));
    }

    #[test]
    fn assigns_distinct_ide_buses_to_install_cdroms() {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        cfg.vm.windows_iso_path = Some("/tmp/win11.iso".to_string());
        cfg.vm.virtio_iso_path = Some("/tmp/virtio.iso".to_string());
        let spec = QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: None,
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: Some("/tmp/oem.iso".to_string()),
            install_mode: true,
            vfio_gpu: None,
            acpi_table_path: None,
        };
        let args = build_qemu_args(&spec).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("ide-cd,drive=cdwin,bus=ide.0,bootindex=2"));
        assert!(joined.contains("ide-cd,drive=cdoem,bus=ide.1"));
        assert!(joined.contains("ide-cd,drive=cdvirtio,bus=ide.2"));
        assert!(joined.contains("VGA,vgamem_mb=64,edid=on,xres=1920,yres=1080"));
    }

    #[test]
    fn tpm_uses_crb_interface() {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        let spec = QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: Some("/tmp/swtpm.sock".to_string()),
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: None,
            install_mode: false,
            vfio_gpu: None,
            acpi_table_path: None,
        };
        let args = build_qemu_args(&spec).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("tpm-crb,tpmdev=tpm0"));
    }

    #[test]
    fn secboot_ovmf_enables_smm_and_secure_pflash() {
        let mut cfg = AppConfig::default();
        cfg.vm.disk_path = "/tmp/win.qcow2".to_string();
        let spec = QemuLaunchSpec {
            config: cfg,
            ovmf_code_path: "/usr/share/edk2/x64/OVMF_CODE.secboot.4m.fd".to_string(),
            ovmf_vars_path: "/tmp/OVMF_VARS.fd".to_string(),
            swtpm_sock_path: None,
            qmp_sock_path: "/tmp/qmp.sock".to_string(),
            oem_iso_path: None,
            install_mode: false,
            vfio_gpu: None,
            acpi_table_path: None,
        };
        let args = build_qemu_args(&spec).unwrap();
        let joined = args.join(" ");
        assert!(joined.contains("smm=on"));
        assert!(joined.contains("driver=cfi.pflash01,property=secure,value=on"));
    }
}
