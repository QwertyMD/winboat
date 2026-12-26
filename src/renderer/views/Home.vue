<template>
    <div>
        <x-card
            class="bg-neutral-800/55 border border-white/10 flex flex-row items-center justify-between"
        >
            <div class="flex flex-row gap-4 items-center">
                <div class="border-[0.4rem] border-gray-900/30 rounded-md">
                    <img class="h-32 rounded-sm" :src="wallpaper" alt="Windows Wallpaper" />
                </div>

                <!-- Status Text -->
                <div>
                    <div class="flex flex-row flex-wrap gap-2 items-center mb-6 *:m-0">
                        <h1 class="text-3xl">
                            {{ WINDOWS_VERSIONS[wbConfig.config.vm.windowsVersion ?? "11"] ?? "Windows" }}
                        </h1>
                        <p class="bg-purple-500 px-3 py-0.5 rounded-full text-xs font-semibold !m-0">
                            QEMU/KVM
                        </p>
                        <p
                            v-if="hasDynamicResources"
                            class="bg-violet-600/80 px-3 py-0.5 rounded-full text-xs font-semibold !m-0"
                        >
                            Dynamic Resources
                        </p>
                        <p
                            v-if="wbConfig.config.gpu.mode === 'shared'"
                            class="px-3 py-0.5 rounded-full text-xs font-semibold !m-0"
                            :class="gpuBadgeClass"
                        >
                            {{ gpuBadgeText }}
                        </p>
                    </div>

                    <div
                        class="flex flex-row items-center gap-1.5 mb-1"
                        :class="{ 'text-green-500': winboat.isOnline.value, 'text-red-500': !winboat.isOnline.value }"
                    >
                        <Icon class="size-7" icon="material-symbols:api"></Icon>
                        <p class="!my-0 font-semibold text-lg">
                            Guest API - {{ winboat.isOnline.value ? "Online" : "Offline" }}
                        </p>
                    </div>

                    <div
                        class="flex flex-row items-center gap-1.5"
                        :class="{
                            'text-red-500': winboat.vmStatus.value === 'Stopped' || winboat.vmStatus.value === 'Error',
                            'text-green-500': winboat.vmStatus.value === 'Running',
                            'text-yellow-500': winboat.vmStatus.value === 'Paused' || winboat.vmStatus.value === 'Starting',
                        }"
                    >
                        <Icon class="size-7 scale-90" icon="mdi:desktop-classic"></Icon>
                        <p class="!my-0 font-semibold text-lg">
                            VM - {{ winboat.vmStatus.value === "Error" ? "Failed to Start" : winboat.vmStatus.value }}
                            <button
                                v-if="winboat.vmStatus.value === 'Error' || winboat.vmStatus.value === 'Running'"
                                @click="openQemuLogFile()"
                                class="text-sm text-neutral-300 hover:underline ml-1"
                            >
                                (qemu.log
                                <Icon icon="lucide:external-link" class="inline size-3.5 ml-0.5 translate-y-[-1px]" />)
                            </button>
                        </p>
                    </div>
                </div>
            </div>

            <!-- Action Buttons -->
            <div v-if="!winboat.vmActionLoading.value" class="flex flex-row items-center gap-3 text-gray-200/80">
                <button
                    title="Start VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Stopped' || winboat.vmStatus.value === 'Error'"
                    @click="handleStart()"
                >
                    <Icon class="w-16 h-16 text-green-300" icon="mingcute:play-fill"></Icon>
                </button>
                <button
                    :title="winboat.sharedGpuActive.value ? 'Open Native Zero-Copy GPU Desktop (144 Hz)' : 'Open Windows Desktop (FreeRDP)'"
                    class="flex flex-row items-center gap-2 px-4 py-2.5 rounded-xl bg-indigo-600/85 hover:bg-indigo-500 border border-indigo-400/40 text-white font-semibold transition shadow-lg shadow-indigo-500/20 disabled:opacity-40"
                    v-if="winboat.vmStatus.value === 'Running'"
                    :disabled="!winboat.sharedGpuActive.value && !winboat.isOnline.value"
                    @click="winboat.openDesktop()"
                >
                    <Icon class="size-6" icon="mdi:eye"></Icon>
                    <span>Desktop</span>
                </button>
                <button
                    title="Open Windows Desktop via FreeRDP (Fallback)"
                    class="flex flex-row items-center gap-2 px-3 py-2.5 rounded-xl bg-violet-600/30 hover:bg-violet-600/50 border border-violet-400/30 text-violet-100 font-medium transition"
                    v-if="winboat.vmStatus.value === 'Running' && winboat.sharedGpuActive.value && winboat.isOnline.value"
                    @click="winboat.openRdp()"
                >
                    <Icon class="size-6" icon="mdi:remote-desktop"></Icon>
                    <span>RDP</span>
                </button>
                <button
                    :title="vncButtonTitle"
                    class="flex flex-row items-center gap-2 px-3 py-2.5 rounded-xl bg-sky-600/30 hover:bg-sky-600/50 border border-sky-400/30 text-sky-100 font-medium transition"
                    v-if="winboat.vmStatus.value === 'Running' && wbConfig.config.vm.vncEnabled"
                    @click="winboat.openVnc()"
                >
                    <Icon class="size-6" icon="mdi:monitor-eye"></Icon>
                    <span>VNC</span>
                </button>
                <button
                    title="Pause / Unpause"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running' || winboat.vmStatus.value === 'Paused'"
                    @click="winboat.vmStatus.value === 'Paused' ? winboat.unpauseVm() : winboat.pauseVm()"
                >
                    <Icon class="w-12 h-12 text-yellow-100" icon="mingcute:pause-line"></Icon>
                </button>
                <button
                    title="Restart VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running'"
                    @click="winboat.restartVm()"
                >
                    <Icon class="w-12 h-12 text-orange-300" icon="mingcute:refresh-3-line"></Icon>
                </button>
                <button
                    title="Stop VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running' || winboat.vmStatus.value === 'Paused'"
                    @click="winboat.stopVm(false)"
                >
                    <Icon class="w-12 h-12 text-red-300" icon="mingcute:stop-fill"></Icon>
                </button>
            </div>
            <div v-else>
                <x-throbber class="w-16 h-16"></x-throbber>
            </div>
        </x-card>

        <x-card
            v-if="winboat.lastError.value"
            class="mt-4 bg-red-900/30 border border-red-500/40 text-red-200 p-4 whitespace-pre-wrap text-sm"
        >
            {{ winboat.lastError.value }}
        </x-card>
        <x-card
            v-else-if="winboat.lastNotice.value"
            class="mt-4 bg-indigo-900/20 border border-indigo-400/30 text-indigo-200 p-3 text-sm"
        >
            {{ winboat.lastNotice.value }}
        </x-card>

        <x-card
            v-if="wbConfig.config.vm.installed && !wbConfig.config.vm.installCompleted"
            class="mt-4 bg-amber-900/25 border border-amber-400/30 text-amber-200 p-3 text-sm"
        >
            Windows installation is still finishing (VM boots in install mode). Open <strong>VNC</strong> to watch progress; once Guest API comes online, install mode completes automatically.
        </x-card>

        <!-- Shared GPU Quick Setup Banner -->
        <x-card
            v-if="wbConfig.config.gpu.mode === 'shared' && gpuOverview && !gpuOverview.runtime.installed"
            class="mt-4 bg-sky-950/35 border border-sky-400/30 p-4 flex flex-row items-center justify-between gap-4"
        >
            <div>
                <p class="m-0 font-semibold text-sky-100">Shared Dynamic GPU Runtime Not Installed</p>
                <p class="m-0 text-xs text-sky-200/80">
                    Install the Guesthouse GPU-PV runtime + official NVIDIA 617.42 WHQL Windows driver to share
                    <strong>{{ gpuOverview.selectedGpu?.name || "your host GPU" }}</strong> with Windows without locking it from Linux.
                </p>
                <p v-if="runtimeStatusMsg" class="m-0 mt-1 text-xs text-emerald-300">{{ runtimeStatusMsg }}</p>
            </div>
            <x-button :disabled="installingRuntime" @click="installGpuRuntime()">
                <x-label>{{ installingRuntime ? "Installing..." : "Install Shared GPU Runtime" }}</x-label>
            </x-button>
        </x-card>
        <x-card
            v-else-if="wbConfig.config.gpu.mode === 'shared' && gpuOverview?.runtime.installed && (!wbConfig.config.gpu.driverInstalled || !wbConfig.config.gpu.displayDriverInstalled || !wbConfig.config.gpu.vendorIdentityStaged)"
            class="mt-4 bg-sky-950/30 border border-sky-400/30 p-3 flex flex-row items-center justify-between gap-4 text-sm text-sky-100"
        >
            <span v-if="wbConfig.config.gpu.driverInstalled && wbConfig.config.gpu.displayDriverInstalled && !wbConfig.config.gpu.vendorIdentityStaged">
                One final 4-second step so browsers &amp; games use your RTX GPU instead of CPU: run <code>D:\install-drivers.bat</code> inside Windows, then click <strong>Activate Full GPU Speed</strong>.
            </span>
            <span v-else>
                Run <code>D:\install-drivers.bat</code> inside Windows once to install NVIDIA 617.42 + the zero-copy 144 Hz <strong>GuesthouseDisplay</strong> driver + NVIDIA PCI identity, then click <strong>Activate Full GPU Speed</strong>.
            </span>
            <x-button
                :disabled="activatingGpu || winboat.vmActionLoading.value"
                @click="activateSharedGpu()"
                class="shrink-0"
            >
                <x-label>{{ activatingGpu ? "Saving..." : "Activate Full GPU Speed" }}</x-label>
            </x-button>
        </x-card>

        <!-- Dynamic Resource Cards -->
        <div
            class="grid grid-cols-3 w-full gap-6 mt-4 transition-all duration-200"
            :class="{ 'opacity-65': !winboat.isOnline.value && winboat.vmStatus.value !== 'Running' }"
        >
            <!-- CPU -->
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.cpu.usage]"
                    :width="116"
                    :height="116"
                />
                <div class="pr-3 py-1 flex flex-col justify-center">
                    <div class="flex flex-row gap-2 items-center mb-1">
                        <Icon class="size-7 text-violet-400" icon="solar:cpu-bold"></Icon>
                        <h2 class="my-0 text-xl">CPU</h2>
                    </div>
                    <p class="!my-0 text-sm text-gray-300">
                        {{ cpuSummaryText }}
                    </p>
                    <p class="!my-0 text-xs text-gray-400">
                        Priority: {{ capitalize(wbConfig.config.vm.cpuPriority) }}
                        <span v-if="winboat.metrics.value.cpu.frequency > 0">
                            · {{ (winboat.metrics.value.cpu.frequency / 1000).toFixed(2) }} GHz
                        </span>
                    </p>
                </div>
            </x-card>

            <!-- RAM -->
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.ram.percentage]"
                    :width="116"
                    :height="116"
                />
                <div class="pr-3 py-1 flex flex-col justify-center">
                    <div class="flex flex-row gap-2 items-center mb-1">
                        <Icon class="size-7 text-violet-400" icon="game-icons:ram"></Icon>
                        <h2 class="my-0 text-xl">RAM</h2>
                    </div>
                    <p class="!my-0 text-sm text-gray-300">
                        Host Used: {{ formatGb(winboat.hostRamRssMb.value) }}
                    </p>
                    <p class="!my-0 text-xs text-gray-400">
                        <template v-if="winboat.ramCeilingMb.value > 0">
                            {{ formatGb(winboat.ramActualMb.value || winboat.metrics.value.ram.total) }} / {{ formatGb(winboat.ramCeilingMb.value) }} cap
                        </template>
                        <template v-else>
                            {{ wbConfig.config.vm.dynamicMemory ? "Dynamic (Host Shared)" : `${wbConfig.config.vm.ramGb} GB Fixed` }}
                        </template>
                    </p>
                    <p v-if="wbConfig.config.vm.dynamicMemory && winboat.vmStatus.value === 'Running' && !winboat.sharedGpuActive.value" class="!my-0 text-[11px]" :class="winboat.balloonActive.value ? 'text-emerald-400' : 'text-amber-300'">
                        {{ winboat.balloonActive.value ? "Dynamic Balloon Active" : "Waiting for Balloon Driver" }}
                    </p>
                    <p v-else-if="winboat.sharedGpuActive.value && winboat.vmStatus.value === 'Running'" class="!my-0 text-[11px] text-emerald-400">
                        GPU-PV Pinned RAM (Host Headroom Reserved)
                    </p>
                </div>
            </x-card>

            <!-- Storage -->
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.disk.percentage]"
                    :width="116"
                    :height="116"
                />
                <div class="pr-3 py-1 flex flex-col justify-center">
                    <div class="flex flex-row gap-2 items-center mb-1">
                        <Icon class="size-7 text-violet-400" icon="carbon:vmdk-disk"></Icon>
                        <h2 class="my-0 text-xl">Storage</h2>
                    </div>
                    <p class="!my-0 text-sm text-gray-300">
                        Host: {{ formatGb(winboat.diskHostActualMb.value) }} / {{ wbConfig.config.vm.diskSpaceGb }} GB
                    </p>
                    <div class="flex flex-row gap-2 mt-1.5">
                        <button
                            class="px-2 py-0.5 rounded bg-white/10 hover:bg-white/20 text-xs text-neutral-200 disabled:opacity-40"
                            :disabled="!winboat.isOnline.value || diskActionBusy"
                            @click="reclaimSpace()"
                        >
                            Reclaim (TRIM)
                        </button>
                        <button
                            class="px-2 py-0.5 rounded bg-white/10 hover:bg-white/20 text-xs text-neutral-200 disabled:opacity-40"
                            :disabled="diskActionBusy"
                            @click="expandDisk()"
                        >
                            +64 GB
                        </button>
                    </div>
                </div>
            </x-card>
        </div>
        <p v-if="diskNotice" class="mt-2 text-xs text-sky-300">{{ diskNotice }}</p>
    </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { Winboat } from "../lib/winboat";
import { WinboatConfig } from "../lib/config";
import { api } from "../lib/api";
import type { GpuOverview } from "../../types";
import { WINDOWS_VERSIONS } from "../lib/constants";
import { Icon } from "@iconify/vue";
import { openQemuLogFile } from "../utils/openLink";

const winboat = Winboat.getInstance();
const wbConfig = WinboatConfig.getInstance();
const gpuOverview = ref<GpuOverview | null>(null);
const installingRuntime = ref(false);
const activatingGpu = ref(false);
const runtimeStatusMsg = ref("");
const diskActionBusy = ref(false);
const diskNotice = ref("");
let unlistenRuntime: (() => void) | null = null;

const wallpaper = computed(() =>
    wbConfig.config.vm.windowsVersion.includes("11")
        ? "/img/wallpaper/win11.webp"
        : "/img/wallpaper/win10.webp",
);

const hasDynamicResources = computed(
    () =>
        wbConfig.config.vm.dynamicCpu ||
        wbConfig.config.vm.dynamicMemory ||
        wbConfig.config.vm.dynamicStorage,
);

const cpuSummaryText = computed(() => {
    if (wbConfig.config.vm.dynamicCpu) {
        const n = winboat.activeCpuThreads.value || wbConfig.config.vm.cpuCores;
        return `Dynamic (${n} Host Threads)`;
    }
    return `${wbConfig.config.vm.cpuCores} Cores (Fixed)`;
});

const gpuBadgeText = computed(() => {
    if (!gpuOverview.value) return "Shared GPU";
    if (!gpuOverview.value.runtime.installed) return "GPU Setup Needed";
    const name = gpuOverview.value.selectedGpu?.name ?? "Shared GPU";
    if (
        wbConfig.config.gpu.driverInstalled &&
        wbConfig.config.gpu.displayDriverInstalled &&
        wbConfig.config.gpu.vendorIdentityStaged
    ) {
        if (wbConfig.config.gpu.hybridMode) {
            const gpus = gpuOverview.value.gpus ?? [];
            const hasBoth =
                gpus.some(g => g.deviceType === "integrated") &&
                gpus.some(g => g.deviceType === "discrete");
            if (hasBoth) return `Shared: Hybrid (${name})`;
        }
        return `Shared: ${name} (Full GPU)`;
    }
    if (wbConfig.config.gpu.driverInstalled && wbConfig.config.gpu.displayDriverInstalled) {
        return `Unlock Browser/Game GPU: ${name}`;
    }
    if (wbConfig.config.gpu.driverInstalled) {
        return `Setup Display: ${name}`;
    }
    return `Safe Mode: ${name}`;
});

const vncButtonTitle = computed(() => "Open VNC Console");

const gpuBadgeClass = computed(() => {
    if (!gpuOverview.value?.runtime.installed) return "bg-sky-700 text-sky-100";
    if (wbConfig.config.gpu.driverInstalled) return "bg-emerald-600 text-white";
    return "bg-amber-600 text-white";
});

function formatGb(mb: number): string {
    return `${(mb / 1024).toFixed(1)} GB`;
}

function capitalize(s: string): string {
    return s.charAt(0).toUpperCase() + s.slice(1);
}

onMounted(async () => {
    await winboat.init();
    gpuOverview.value = await api.getGpuOverview();
    unlistenRuntime = await api.onGpuRuntimeProgress(ev => {
        runtimeStatusMsg.value = `${ev.stage}: ${ev.message}`;
    });
});

onUnmounted(() => {
    if (unlistenRuntime) unlistenRuntime();
});

async function handleStart() {
    try {
        await winboat.startVm();
    } catch {
        // Error captured in winboat.lastError
    } finally {
        gpuOverview.value = await api.getGpuOverview();
    }
}

async function activateSharedGpu() {
    activatingGpu.value = true;
    try {
        wbConfig.config.gpu.driverInstalled = true;
        wbConfig.config.gpu.displayDriverInstalled = true;
        wbConfig.config.gpu.vendorIdentityStaged = true;
        await wbConfig.save();
        gpuOverview.value = await api.getGpuOverview();
        if (winboat.vmStatus.value === "Running") {
            await winboat.restartVm();
        }
    } catch (e) {
        winboat.lastError.value = String(e);
    } finally {
        activatingGpu.value = false;
    }
}

async function installGpuRuntime() {
    installingRuntime.value = true;
    runtimeStatusMsg.value = "Starting download...";
    try {
        await api.installSharedGpuRuntime();
        gpuOverview.value = await api.getGpuOverview();
        runtimeStatusMsg.value = "Shared GPU runtime installed and verified!";
    } catch (e) {
        runtimeStatusMsg.value = `Error: ${String(e)}`;
    } finally {
        installingRuntime.value = false;
    }
}

async function reclaimSpace() {
    diskActionBusy.value = true;
    diskNotice.value = "";
    try {
        diskNotice.value = await api.reclaimDiskSpace();
    } catch (e) {
        diskNotice.value = `TRIM error: ${String(e)}`;
    } finally {
        diskActionBusy.value = false;
    }
}

async function expandDisk() {
    diskActionBusy.value = true;
    diskNotice.value = "";
    try {
        const newGb = await api.expandDiskCeiling(64);
        await wbConfig.refresh();
        diskNotice.value = `Disk ceiling expanded to ${newGb} GB (thin-provisioned).`;
    } catch (e) {
        diskNotice.value = `Expand error: ${String(e)}`;
    } finally {
        diskActionBusy.value = false;
    }
}

const chartOptions = ref({
    chart: {
        type: "radialBar",
        offsetY: -20,
        sparkline: { enabled: true },
        width: 100,
        height: 100,
    },
    plotOptions: {
        radialBar: {
            startAngle: -135,
            endAngle: 135,
            track: {
                background: "#18181b",
                strokeWidth: "97%",
                margin: 5,
            },
            dataLabels: {
                name: { show: false },
                value: {
                    offsetY: 2,
                    fontSize: "12px",
                    color: "#FFFFFF",
                    formatter: (val: number) => val.toFixed(1) + "%",
                },
            },
        },
    },
    grid: { padding: { top: -10 } },
    fill: { type: "solid", colors: ["#A78AF9"] },
    labels: ["Usage"],
});
</script>
