import { onMounted, onUnmounted, ref } from "vue";
import type { GpuOverview } from "../../types";
import { api } from "./api";

// An installation can outlive the view that started it.
const gpuOverview = ref<GpuOverview | null>(null);
const installingRuntime = ref(false);
const runtimeStatusMsg = ref("");
const gpuError = ref("");

async function refreshGpuOverview() {
    try {
        gpuOverview.value = await api.getGpuOverview();
        gpuError.value = "";
    } catch (error) {
        gpuError.value = String(error);
    }
}

async function installGpuRuntime() {
    if (installingRuntime.value) return;
    installingRuntime.value = true;
    runtimeStatusMsg.value = "Starting download…";
    try {
        await api.installSharedGpuRuntime();
        await refreshGpuOverview();
        runtimeStatusMsg.value = "Shared GPU runtime installed.";
    } catch (error) {
        runtimeStatusMsg.value = String(error);
    } finally {
        installingRuntime.value = false;
    }
}

export function useGpu() {
    const listener = api.onGpuRuntimeProgress(event => {
        runtimeStatusMsg.value = event.message;
    });
    onMounted(refreshGpuOverview);
    onUnmounted(() => void listener.then(unlisten => unlisten()));

    return { gpuOverview, gpuError, installingRuntime, runtimeStatusMsg, refreshGpuOverview, installGpuRuntime };
}
