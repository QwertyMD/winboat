pub mod supergfx;
pub mod topology;
pub mod vfio;

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::config::AppConfig;
use crate::gpu::supergfx::{
    recommended_supergfxd_conf, switch_mode, GfxMode, SupergfxStatus, SwitchModeResult,
};
use crate::gpu::topology::{normalize_bdf, scan_gpu_topology, GpuDevice, GpuTopology, GpuVendor};
use crate::gpu::vfio::{
    ensure_acpi_battery_ssdt_file, evaluate_vfio_readiness, raise_memlock_to_hard_limit,
    VfioReadiness,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuOverview {
    pub topology: GpuTopology,
    pub selected_gpu: Option<GpuDevice>,
    pub supergfx: SupergfxStatus,
    pub vfio: Option<VfioReadiness>,
    pub recommended_supergfxd_conf: String,
}

#[derive(Debug, Clone)]
pub enum GpuPrepareOutcome {
    Disabled,
    Ready {
        gpu: GpuDevice,
        acpi_table_path: Option<String>,
        switched_to_vfio: bool,
    },
    RequiresUserAction {
        message: String,
    },
}

pub fn select_gpu<'a>(topo: &'a GpuTopology, configured_bdf: Option<&str>) -> Option<&'a GpuDevice> {
    if let Some(bdf) = configured_bdf {
        let norm = normalize_bdf(bdf);
        if let Some(found) = topo.gpus.iter().find(|g| g.primary.bdf == norm) {
            return Some(found);
        }
    }
    topo.gpus
        .iter()
        .find(|g| g.vendor == GpuVendor::Nvidia && !g.is_boot_vga)
        .or_else(|| topo.gpus.iter().find(|g| !g.is_boot_vga))
        .or_else(|| topo.gpus.first())
}

pub fn get_gpu_overview(config: &AppConfig) -> GpuOverview {
    let topology = scan_gpu_topology();
    let selected_gpu = select_gpu(&topology, config.gpu.pci_bdf.as_deref()).cloned();
    let supergfx = supergfx::query_supergfx_status();
    let vfio = selected_gpu
        .as_ref()
        .map(|gpu| evaluate_vfio_readiness(gpu, config.vm.ram_gb));

    GpuOverview {
        topology,
        selected_gpu,
        supergfx,
        vfio,
        recommended_supergfxd_conf: recommended_supergfxd_conf(),
    }
}

pub fn prepare_gpu_for_vm_start(config: &AppConfig) -> Result<GpuPrepareOutcome, String> {
    if !config.gpu.enabled {
        return Ok(GpuPrepareOutcome::Disabled);
    }

    let mut topology = scan_gpu_topology();
    if !topology.iommu_enabled {
        return Ok(GpuPrepareOutcome::RequiresUserAction {
            message: "IOMMU is not active on this kernel. Enable VT-d/AMD-Vi in BIOS and intel_iommu=on.".to_string(),
        });
    }

    let Some(mut gpu) = select_gpu(&topology, config.gpu.pci_bdf.as_deref()).cloned() else {
        return Ok(GpuPrepareOutcome::RequiresUserAction {
            message: "No GPU found matching configuration.".to_string(),
        });
    };

    if !gpu.isolated {
        return Ok(GpuPrepareOutcome::RequiresUserAction {
            message: format!(
                "Selected GPU {} is not isolated in IOMMU group {} (blockers: {}).",
                gpu.primary.bdf,
                gpu.iommu_group,
                gpu.group_blockers.join(", ")
            ),
        });
    }

    let mut readiness = evaluate_vfio_readiness(&gpu, config.vm.ram_gb);
    let mut switched_to_vfio = false;

    if !readiness.all_group_members_bound_to_vfio && config.gpu.use_supergfxctl && config.gpu.auto_switch_to_vfio {
        let sgfx = supergfx::query_supergfx_status();
        if !sgfx.installed || !sgfx.daemon_running {
            return Ok(GpuPrepareOutcome::RequiresUserAction {
                message: "GPU is not bound to vfio-pci and supergfxd is not running. Bind GPU to vfio-pci or start supergfxd.".to_string(),
            });
        }

        if sgfx.current_mode == GfxMode::Hybrid {
            return Ok(GpuPrepareOutcome::RequiresUserAction {
                message: "GPU is currently in Hybrid mode. Switch supergfxctl to Integrated and log out/in once; after that WinBoat switches Integrated <-> VFIO without logging out.".to_string(),
            });
        }

        if sgfx.current_mode != GfxMode::Vfio {
            let res: SwitchModeResult = switch_mode(GfxMode::Vfio);
            if !res.ok {
                return Ok(GpuPrepareOutcome::RequiresUserAction {
                    message: format!("supergfxctl failed to switch to VFIO mode: {}", res.message),
                });
            }
            if res.logout_required || res.reboot_required {
                return Ok(GpuPrepareOutcome::RequiresUserAction {
                    message: format!("supergfxctl requires user action before VFIO is active: {}", res.message),
                });
            }
            switched_to_vfio = true;

            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                topology = scan_gpu_topology();
                if let Some(updated) = select_gpu(&topology, Some(&gpu.primary.bdf)) {
                    gpu = updated.clone();
                    readiness = evaluate_vfio_readiness(&gpu, config.vm.ram_gb);
                    if readiness.all_group_members_bound_to_vfio && readiness.group_device_exists {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }

    raise_memlock_to_hard_limit();
    readiness = evaluate_vfio_readiness(&gpu, config.vm.ram_gb);

    if !readiness.all_group_members_bound_to_vfio || !readiness.group_device_accessible {
        return Ok(GpuPrepareOutcome::RequiresUserAction {
            message: readiness.issues.join(" "),
        });
    }

    let acpi_table_path = if let Some(ref custom) = config.gpu.custom_acpi_table_path {
        if !custom.trim().is_empty() && Path::new(custom).exists() {
            Some(custom.clone())
        } else {
            return Err(format!("Custom ACPI table not found: {custom}"));
        }
    } else if config.gpu.inject_acpi_battery && gpu.is_mobile_nvidia {
        Some(ensure_acpi_battery_ssdt_file()?)
    } else {
        None
    };

    Ok(GpuPrepareOutcome::Ready {
        gpu,
        acpi_table_path,
        switched_to_vfio,
    })
}

pub fn release_gpu_after_vm_stop(config: &AppConfig) -> Option<String> {
    if !config.gpu.enabled || !config.gpu.use_supergfxctl || !config.gpu.restore_integrated_on_stop {
        return None;
    }
    let sgfx = supergfx::query_supergfx_status();
    if sgfx.installed && sgfx.daemon_running && sgfx.current_mode == GfxMode::Vfio {
        let res = switch_mode(GfxMode::Integrated);
        return Some(res.message);
    }
    None
}
