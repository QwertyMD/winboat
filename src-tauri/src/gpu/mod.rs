pub mod runtime;
pub mod vulkan;

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::constants::drivers_iso_path;
use crate::gpu::runtime::{detect_shared_gpu_runtime, SharedGpuRuntime};
use crate::gpu::vulkan::{
    enumerate_host_gpus, resolve_host_window_mib, resolve_vram_reserve_mib, select_primary_gpu,
    HostGpu,
};
use crate::resources::cpu::detect_phys_address_bits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuOverview {
    pub gpus: Vec<HostGpu>,
    pub selected_gpu: Option<HostGpu>,
    pub runtime: SharedGpuRuntime,
    pub resolved_vram_reserve_mib: u32,
    pub resolved_host_window_mib: u32,
    pub phys_address_bits: u32,
    pub drivers_iso_ready: bool,
}

pub fn get_gpu_overview(config: &AppConfig) -> GpuOverview {
    let gpus = enumerate_host_gpus();
    let selected_gpu = select_primary_gpu(&gpus, config.gpu.host_gpu_uuid.as_deref()).cloned();
    let runtime = detect_shared_gpu_runtime();
    let phys_address_bits = detect_phys_address_bits();
    let vram_mib = selected_gpu.as_ref().map(|g| g.vram_mib).unwrap_or(4096);

    GpuOverview {
        gpus,
        selected_gpu,
        runtime,
        resolved_vram_reserve_mib: resolve_vram_reserve_mib(config.gpu.vram_reserve_mib, vram_mib),
        resolved_host_window_mib: resolve_host_window_mib(
            config.gpu.host_window_mib,
            vram_mib,
            phys_address_bits,
        ),
        phys_address_bits,
        drivers_iso_ready: drivers_iso_path().exists(),
    }
}
