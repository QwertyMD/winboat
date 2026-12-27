pub mod runtime;
pub mod vulkan;

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;
use crate::gpu::runtime::{detect_shared_gpu_runtime, SharedGpuRuntime};
use crate::gpu::vulkan::{enumerate_host_gpus, select_primary_gpu, HostGpu};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuOverview {
    pub gpus: Vec<HostGpu>,
    pub selected_gpu: Option<HostGpu>,
    pub runtime: SharedGpuRuntime,
}

pub fn get_gpu_overview(config: &AppConfig) -> GpuOverview {
    let gpus = enumerate_host_gpus();
    let selected_gpu = select_primary_gpu(&gpus, config.gpu.host_gpu_uuid.as_deref()).cloned();
    let runtime = detect_shared_gpu_runtime();

    GpuOverview {
        gpus,
        selected_gpu,
        runtime,
    }
}
