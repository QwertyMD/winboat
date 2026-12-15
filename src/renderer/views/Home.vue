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
                        <p class="bg-purple-500 px-4 rounded-full text-sm font-semibold !m-0">
                            QEMU/KVM
                        </p>
                        <p
                            v-if="wbConfig.config.gpu.enabled"
                            class="px-3 py-0.5 rounded-full text-sm font-semibold !m-0"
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
                            WinBoat Guest API - {{ winboat.isOnline.value ? "Online" : "Offline" }}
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

            <!-- Buttons -->
            <div v-if="!winboat.vmActionLoading.value" class="flex flex-row items-center gap-4 text-gray-200/80">
                <button
                    title="Start VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Stopped' || winboat.vmStatus.value === 'Error'"
                    @click="handleStart()"
                >
                    <Icon class="w-16 h-16 text-green-300" icon="mingcute:play-fill"></Icon>
                </button>
                <button
                    title="Stop VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running' || winboat.vmStatus.value === 'Paused'"
                    @click="winboat.stopVm(false)"
                >
                    <Icon class="w-16 h-16 text-red-300" icon="mingcute:stop-fill"></Icon>
                </button>
                <button
                    title="Restart VM"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running'"
                    @click="winboat.restartVm()"
                >
                    <Icon class="w-16 h-16 text-orange-300" icon="mingcute:refresh-3-line"></Icon>
                </button>
                <button
                    title="Pause / Unpause"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running' || winboat.vmStatus.value === 'Paused'"
                    @click="winboat.vmStatus.value === 'Paused' ? winboat.unpauseVm() : winboat.pauseVm()"
                >
                    <Icon class="w-16 h-16 text-yellow-100" icon="mingcute:pause-line"></Icon>
                </button>
                <button
                    title="Open VNC Console"
                    class="generic-hover"
                    v-if="winboat.vmStatus.value === 'Running' && wbConfig.config.vm.vncEnabled"
                    @click="api.openVmConsole()"
                >
                    <Icon class="w-14 h-14 text-sky-300" icon="mdi:monitor-eye"></Icon>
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
            Windows installation is still finishing (VM boots in install mode). Once WinBoat Guest API comes online, install mode completes automatically.
        </x-card>

        <!-- Metrics -->
        <div
            class="grid grid-cols-3 w-full gap-8 mt-4 transition-all duration-200"
            :class="{ 'blur-sm opacity-50': !winboat.isOnline.value }"
        >
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.cpu.usage]"
                    :width="120"
                    :height="120"
                />
                <div>
                    <div class="flex flex-row gap-2 items-center mb-2">
                        <Icon class="size-8 text-violet-400" icon="solar:cpu-bold"></Icon>
                        <h2 class="my-0 text-2xl">CPU</h2>
                    </div>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        {{ wbConfig.config.vm.cpuCores }} Virtual Cores
                    </p>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        Frequency: {{ (winboat.metrics.value.cpu.frequency / 1000).toFixed(2) }} GHz
                    </p>
                </div>
            </x-card>
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.ram.percentage]"
                    :width="120"
                    :height="120"
                />
                <div>
                    <div class="flex flex-row gap-2 items-center mb-2">
                        <Icon class="size-8 text-violet-400" icon="game-icons:ram"></Icon>
                        <h2 class="my-0 text-2xl">RAM</h2>
                    </div>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        {{ (winboat.metrics.value.ram.total / 1024).toFixed(2) }} GB Total RAM
                    </p>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        {{ (winboat.metrics.value.ram.used / 1024).toFixed(2) }} GB Used RAM
                    </p>
                </div>
            </x-card>
            <x-card class="bg-neutral-800/55 border border-white/10 flex flex-row gap-2 pl-0 my-0">
                <apexchart
                    class="translate-y-2"
                    type="radialBar"
                    :options="chartOptions"
                    :series="[winboat.metrics.value.disk.percentage]"
                    :width="120"
                    :height="120"
                />
                <div>
                    <div class="flex flex-row gap-2 items-center mb-2">
                        <Icon class="size-8 text-violet-400" icon="carbon:vmdk-disk"></Icon>
                        <h2 class="my-0 text-2xl">Disk</h2>
                    </div>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        {{ (winboat.metrics.value.disk.total / 1024).toFixed(2) }} GB Total Disk Space
                    </p>
                    <p class="!my-0 text-gray-400 h-6 overflow-hidden">
                        {{ (winboat.metrics.value.disk.used / 1024).toFixed(2) }} GB Used Space
                    </p>
                </div>
            </x-card>
        </div>
    </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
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

const wallpaper = computed(() =>
    wbConfig.config.vm.windowsVersion.includes("11")
        ? "/img/wallpaper/win11.webp"
        : "/img/wallpaper/win10.webp",
);

const supergfxModeLabel = computed(() => {
    const m = gpuOverview.value?.supergfx.currentMode;
    if (!m) return "Unknown";
    return typeof m === "string" ? m : m.Unknown;
});

const gpuBadgeText = computed(() => {
    if (!gpuOverview.value) return "GPU Passthrough";
    if (gpuOverview.value.vfio?.allGroupMembersBoundToVfio) return "VFIO Active";
    if (gpuOverview.value.supergfx.installed) return `supergfxctl: ${supergfxModeLabel.value}`;
    return "GPU VFIO Pending";
});

const gpuBadgeClass = computed(() => {
    if (gpuOverview.value?.vfio?.allGroupMembersBoundToVfio) return "bg-emerald-600 text-white";
    if (supergfxModeLabel.value === "Hybrid") return "bg-amber-600 text-white";
    return "bg-sky-600 text-white";
});

onMounted(async () => {
    await winboat.init();
    if (wbConfig.config.gpu.enabled) {
        gpuOverview.value = await api.getGpuOverview();
    }
});

async function handleStart() {
    try {
        await winboat.startVm();
    } catch {
        // Error captured in winboat.lastError
    } finally {
        if (wbConfig.config.gpu.enabled) {
            gpuOverview.value = await api.getGpuOverview();
        }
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
    labels: ["Average Results"],
});
</script>
