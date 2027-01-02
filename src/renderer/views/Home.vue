<template>
    <div class="home">
        <Harbor :night="!powered" />
        <div class="page">
            <div class="dashboard">
                <section class="machine">
                    <div class="row identity">
                        <h1 class="row">
                            <svg viewBox="0 0 21 21" fill="currentColor" aria-hidden="true">
                                <path d="M0 0h10v10H0zm11 0h10v10H11zM0 11h10v10H0zm11 0h10v10H11z" />
                            </svg>
                            {{ WINDOWS_VERSIONS[vm.windowsVersion] ?? "Windows" }}
                        </h1>
                        <!-- Status Text -->
                        <div class="row status" role="status">
                            <span
                                :class="{
                                    good: running,
                                    warning: status === 'Paused' || status === 'Starting',
                                    error: status === 'Error',
                                }"
                            >
                                <i></i>{{ status === "Error" ? "Failed to start" : status }}
                            </span>
                        </div>
                    </div>

                    <!-- Action Buttons -->
                    <div class="row actions">
                        <button class="primary" disabled v-if="busy || status === 'Starting'">
                            <LoaderCircle class="spin" />{{ busy ? "Working…" : "Starting…" }}
                        </button>
                        <button
                            class="primary"
                            v-else-if="status === 'Stopped' || status === 'Error'"
                            @click="handleStart"
                        >
                            <Play fill="currentColor" />Start VM
                        </button>
                        <template v-else>
                            <template v-if="running">
                                <button
                                    class="primary"
                                    :disabled="!sharedGpuActive && !online"
                                    id="desktop"
                                    aria-keyshortcuts="Control+Enter"
                                    @click="winboat.openDesktop()"
                                    :title="
                                        sharedGpuActive
                                            ? 'Open the shared GPU desktop (Ctrl+Enter)'
                                            : 'Open Windows via FreeRDP (Ctrl+Enter)'
                                    "
                                >
                                    <Monitor />Desktop
                                </button>
                                <button
                                    v-if="sharedGpuActive && online"
                                    @click="winboat.openRdp()"
                                    title="Open via FreeRDP"
                                >
                                    RDP
                                </button>
                                <button @click="winboat.openVnc()" title="Open VNC console">VNC</button>
                                <div class="divider"></div>
                                <button class="icon" title="Pause VM" @click="powerAction('pauseVm')"><Pause /></button>
                                <button class="icon" title="Restart VM" @click="restartVm"><RotateCw /></button>
                            </template>
                            <button v-else class="primary" @click="powerAction('unpauseVm')"><Play />Resume</button>
                            <button class="icon stop" title="Stop VM" @click="powerAction('stopVm')"><Power /></button>
                        </template>
                    </div>
                    <div class="row machine-info">
                        <span class="row"
                            ><i :class="{ good: online }"></i>Guest API {{ online ? "online" : "offline" }}</span
                        >
                        <span>QEMU/KVM</span>
                        <button class="text-button" @click="openQemuLogFile().catch(e => (lastError = String(e)))">
                            <FileText />QEMU log<ArrowUpRight />
                        </button>
                    </div>
                </section>
                <div v-if="lastError || lastNotice" role="status" class="message between" :class="{ error: lastError }">
                    {{ lastError || lastNotice }}
                    <button class="text-button" title="Dismiss" @click="lastError = lastNotice = null"><X /></button>
                </div>
                <div v-if="vm.installed && !vm.installCompleted && !online" class="message warning">
                    Windows is still installing. Open VNC to check progress. Setup finishes when the guest API connects.
                </div>

                <div v-if="diskNotice" role="status" class="message between">
                    {{ diskNotice }}<button class="text-button" title="Dismiss" @click="diskNotice = ''"><X /></button>
                </div>
                <!-- Dynamic Resource Cards -->
                <section class="instruments panel">
                    <div class="between heading">
                        <h2>Resources</h2>
                        <RouterLink class="button text-button" to="/configuration"><Settings2 />Configure</RouterLink>
                    </div>
                    <div class="meters">
                        <!-- CPU -->
                        <ResourceMeter
                            title="CPU"
                            :icon="Cpu"
                            tint="var(--accent)"
                            :value="guestMetrics ? metrics.cpu.usage.toFixed(1) : null"
                            unit="%"
                            :percent="guestMetrics ? metrics.cpu.usage : null"
                            :detail="
                                metrics.cpu.frequency && online
                                    ? (metrics.cpu.frequency / 1000).toFixed(2) + ' GHz'
                                    : ''
                            "
                        >
                            <div class="between">
                                <span>{{ typeof threads === "number" ? threads + " threads" : threads }}</span>
                                <span>{{ vm.dynamicCpu ? "Dynamic" : "Fixed" }}</span>
                            </div>
                        </ResourceMeter>
                        <!-- RAM -->
                        <ResourceMeter
                            title="Memory"
                            :icon="MemoryStick"
                            tint="#d4d4d4"
                            :value="guestMetrics ? gb(metrics.ram.used) : null"
                            unit="GB"
                            :percent="guestMetrics ? metrics.ram.percentage : null"
                            :detail="guestMetrics ? 'of ' + gb(metrics.ram.total) + ' GB' : ''"
                        >
                            <div class="between">
                                <span
                                    >Host
                                    {{
                                        powered && winboat.hostRamRssMb.value
                                            ? gb(winboat.hostRamRssMb.value) + " GB"
                                            : "—"
                                    }}</span
                                >
                                <span :title="memoryHint">
                                    {{ vm.dynamicMemory ? memoryMode : vm.ramGb + " GB" }}
                                    {{
                                        vm.dynamicMemory && powered && winboat.ramCeilingMb.value
                                            ? " · " + gb(winboat.ramCeilingMb.value) + " GB cap"
                                            : ""
                                    }}
                                </span>
                            </div>
                        </ResourceMeter>
                        <!-- Storage -->
                        <ResourceMeter
                            title="Storage"
                            :icon="HardDrive"
                            tint="#a9a9a9"
                            :value="diskUsed === null ? null : gb(diskUsed)"
                            :unit="guestDisk ? 'GB' : 'GB on host'"
                            :percent="diskUsed !== null && diskTotal ? (100 * diskUsed) / diskTotal : null"
                            :detail="'of ' + gb(diskTotal) + ' GB'"
                        >
                            <div class="between">
                                <span :title="'Virtual disk capacity · ' + gb(diskCap) + ' GB'"
                                    >{{ guestDisk ? "Host" : "" }} {{ diskDetail }}</span
                                >
                                <div class="row">
                                    <button
                                        class="compact"
                                        title="Reclaim disk space (TRIM)"
                                        :disabled="!online || diskActionBusy"
                                        @click="reclaimSpace"
                                    >
                                        Reclaim
                                    </button>
                                    <button
                                        class="compact"
                                        title="Expand disk capacity by 64 GB"
                                        :disabled="diskActionBusy"
                                        @click="expandDisk"
                                    >
                                        +64 GB
                                    </button>
                                </div>
                            </div>
                        </ResourceMeter>
                    </div>
                    <!-- Shared GPU Quick Setup Banner -->
                    <section class="graphics" aria-label="Graphics">
                        <RouterLink class="between" to="/configuration#graphics" title="Configure graphics">
                            <Gpu />
                            <div class="gpu-name">
                                <h3>{{ shared ? "Shared GPU" : "Virtual GPU" }}</h3>
                                <p>
                                    {{
                                        shared
                                            ? gpuOverview?.selectedGpu?.name || "Guesthouse GPU-PV"
                                            : "QEMU virtual display"
                                    }}
                                </p>
                            </div>
                            <span v-if="shared" :class="{ good: gpuStatus === 'Active', warning: gpuSetupHint }">{{
                                gpuStatus
                            }}</span>
                            <ChevronRight />
                        </RouterLink>
                        <div v-if="gpuError" class="between hint">
                            <span class="error">{{ gpuError }}</span
                            ><button @click="refreshGpuOverview">Retry</button>
                        </div>
                        <div v-else-if="shared && gpuOverview && !gpuOverview.runtime.installed" class="between hint">
                            <div>
                                <template v-if="hasNvidia">
                                    Install Guesthouse GPU-PV and the NVIDIA 617.42 driver to share your GPU with
                                    Windows.
                                </template>
                                <template v-else
                                    >Choose virtual graphics in Configuration to run without an NVIDIA GPU.</template
                                >
                                <p v-if="runtimeStatusMsg" role="status">{{ runtimeStatusMsg }}</p>
                            </div>
                            <button v-if="hasNvidia" :disabled="installingRuntime" @click="installGpuRuntime">
                                {{ installingRuntime ? "Installing…" : "Install shared GPU runtime" }}
                            </button>
                        </div>
                        <div v-else-if="gpuSetupHint" class="between hint">
                            {{ gpuSetupHint.text }}
                            <button v-if="gpuSetupHint.restart" :disabled="busy" @click="restartVm">Restart VM</button>
                        </div>
                    </section>
                </section>
            </div>
        </div>
    </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { Winboat } from "../lib/winboat";
import { WinboatConfig } from "../lib/config";
import { api } from "../lib/api";
import { useGpu } from "../lib/gpu";
import { WINDOWS_VERSIONS } from "../lib/constants";
import {
    ArrowUpRight,
    ChevronRight,
    Cpu,
    FileText,
    Gpu,
    HardDrive,
    LoaderCircle,
    MemoryStick,
    Monitor,
    Pause,
    Play,
    Power,
    RotateCw,
    Settings2,
    X,
} from "@lucide/vue";
import Harbor from "../components/Harbor.vue";

import ResourceMeter from "../components/ResourceMeter.vue";
import { openQemuLogFile } from "../utils/openLink";

const winboat = Winboat.getInstance();
const wbConfig = WinboatConfig.getInstance();
const { gpuOverview, gpuError, installingRuntime, runtimeStatusMsg, refreshGpuOverview, installGpuRuntime } = useGpu();
const diskActionBusy = ref(false);
const diskNotice = ref("");

const { vmStatus: status, isOnline, metrics, vmActionLoading: busy, sharedGpuActive, lastError, lastNotice } = winboat;
const vm = computed(() => wbConfig.config.vm);
const running = computed(() => status.value === "Running");
const online = computed(() => running.value && isOnline.value);
const powered = computed(() => running.value || status.value === "Paused");
// The guest can answer health checks before its first metrics sample.
const guestMetrics = computed(() => online.value && metrics.value.ram.total > 0);
const threads = computed(() => {
    if (!vm.value.dynamicCpu) return vm.value.cpuCores;
    return (powered.value && winboat.activeCpuThreads.value) || "All host threads";
});
const shared = computed(() => wbConfig.config.gpu.mode === "shared");
const guestDisk = computed(() => online.value && metrics.value.disk.total > 0);
const diskCap = computed(() => winboat.diskVirtualCeilingMb.value || vm.value.diskSpaceGb * 1024);
const diskTotal = computed(() => (guestDisk.value ? metrics.value.disk.total : diskCap.value));
const diskUsed = computed(() => (guestDisk.value ? metrics.value.disk.used : winboat.diskHostActualMb.value || null));
const diskDetail = computed(() => {
    if (!guestDisk.value) return vm.value.diskFormat.toUpperCase();
    const host = winboat.diskHostActualMb.value;
    return host ? `${gb(host)} GB` : "—";
});
const memoryMode = computed(() => {
    if (!running.value) return "Dynamic";
    if (sharedGpuActive.value) return "Pinned";
    return winboat.balloonActive.value ? "Dynamic" : "Waiting";
});
const memoryHint = computed(() => {
    if (!vm.value.dynamicMemory || !running.value) return "";
    if (sharedGpuActive.value) return "GPU-PV pins memory and reserves space for Linux";
    const actual = winboat.ramActualMb.value;
    return winboat.balloonActive.value ? `Balloon active · ${gb(actual)} GB allocated` : "Waiting for balloon driver";
});
const hasNvidia = computed(() => gpuOverview.value?.gpus.some(g => g.vendor === "nvidia"));
const gpuStatus = computed(() => {
    if (!gpuOverview.value) return "";
    if (!hasNvidia.value) return "NVIDIA GPU required";
    if (!gpuOverview.value.runtime.installed) return "Setup needed";
    if (!winboat.gpuDriversInstalled.value) return "Drivers needed";
    if (winboat.gpuRestartNeeded.value) return "Restart needed";
    return sharedGpuActive.value && running.value ? "Active" : "Ready";
});

/** What is left to do before Windows can use the GPU */
const gpuSetupHint = computed<{ text: string; restart: boolean } | null>(() => {
    const gpu = gpuOverview.value;
    if (wbConfig.config.gpu.mode !== "shared" || !gpu?.runtime.installed || !hasNvidia.value) {
        return null;
    }
    if (winboat.gpuDriversInstalled.value) {
        return running.value && winboat.gpuRestartNeeded.value
            ? { text: "The GPU drivers are installed. Restart the VM to start using them.", restart: true }
            : null;
    }
    if (running.value && !winboat.sharedGpuActive.value) {
        return { text: "Restart the VM to connect the GPU and the driver disc.", restart: true };
    }
    return {
        text: `${running.value ? "In" : "Start the VM. In"} Windows, open the WINBOAT_DRV disc and run install-drivers.bat once. WinBoat notices when it is done.`,
        restart: false,
    };
});

function gb(mb: number) {
    return Number((mb / 1024).toFixed(1)).toString();
}

async function powerAction(action: "pauseVm" | "unpauseVm" | "stopVm") {
    try {
        lastError.value = null;
        await winboat[action]();
    } catch (e) {
        lastError.value = String(e);
    }
}

async function handleStart() {
    try {
        await winboat.startVm();
    } catch {
        // Error captured in winboat.lastError
    } finally {
        await refreshGpuOverview();
    }
}

async function restartVm() {
    try {
        await winboat.restartVm();
    } catch {
        // Error captured in winboat.lastError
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
        const { newGb, warning } = await api.expandDiskCeiling(64);
        await wbConfig.refresh();
        diskNotice.value = `Disk ceiling expanded to ${newGb} GB (thin-provisioned).`;
        if (warning) diskNotice.value += ` Windows does not use the new space yet: ${warning}`;
    } catch (e) {
        diskNotice.value = `Expand error: ${String(e)}`;
    } finally {
        diskActionBusy.value = false;
    }
}
</script>

<style scoped>
.home {
    min-height: 100%;
    display: flex;
    flex-direction: column;
}
.harbor {
    flex: 1 0 clamp(258px, 44vh, 620px);
}
.page {
    animation: enter 0.24s var(--ease);
    max-width: 1120px;
    padding: 0 0 18px;
}
.dashboard {
    display: grid;
    gap: var(--gap);
}
.machine {
    display: grid;
    align-items: center;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 6px 12px;
}
.identity {
    flex-wrap: wrap;
    gap: 8px 18px;
}
h1 {
    gap: 14px;
    font-size: clamp(25px, 2.5vw, 34px);
    font-weight: 660;
    letter-spacing: -0.045em;
}
h1 svg {
    width: 0.82em;
    color: var(--accent);
}
.status {
    font-weight: 540;
    color: var(--secondary);
}
.status span {
    display: flex;
    align-items: center;
    gap: 8px;
}
i {
    display: inline-block;
    width: 7px;
    height: 7px;
    background: currentColor;
    border-radius: 50%;
}
.good i {
    box-shadow: 0 0 10px currentColor;
    animation: signal 3s infinite;
}
@keyframes signal {
    50% {
        opacity: 0.55;
    }
}
.actions {
    grid-column: 2;
    grid-row: 1/3;
    gap: 8px;
}
.actions button {
    height: 46px;
    padding: 0 16px;
    font-size: 14px;
    border-radius: 12px;
}
.actions .primary {
    min-width: 154px;
}
.actions .icon {
    padding: 0;
    width: 46px;
}
.actions .stop:hover {
    color: var(--accent);
}
.actions button:hover svg {
    transform: translateY(-1px);
}
.actions button:active svg {
    transform: scale(0.9);
}
.actions svg {
    transition: transform 0.18s var(--ease);
}
.divider {
    width: 1px;
    height: 26px;
    background: var(--border);
    margin-inline: 4px;
}
.machine-info {
    font-size: 13px;
    color: var(--muted);
    gap: 18px;
}
.machine-info span {
    gap: 8px;
}
.text-button {
    gap: 6px;
    padding: 4px 6px;
    color: var(--secondary);
}
.text-button svg {
    width: 15px;
}
.instruments {
    --inset: clamp(16px, 1.8vw, 26px);
    border-color: var(--line);
}
.heading {
    padding: 14px var(--inset) 0;
}
.heading h2 {
    font-size: 18px;
}
.heading a:hover,
.text-button:hover {
    color: var(--accent);
}
.meters {
    display: grid;
    grid-template-columns: 1fr 1.05fr 1.15fr;
    margin: var(--inset) 0;
}
.resource {
    padding-inline: var(--inset);
}
.resource + .resource {
    border-left: 1px solid var(--line);
}
.resource .between {
    gap: 6px;
    flex-wrap: wrap;
    min-height: 30px;
}
.resource .row {
    gap: 6px;
}
.graphics {
    font-size: 13px;
    border-top: 1px solid var(--line);
}
.graphics a {
    padding: 18px var(--inset);
    gap: 14px;
    color: var(--secondary);
    border-radius: 0 0 var(--radius) var(--radius);
    transition: background-color 0.2s;
}
.graphics a:hover {
    background: var(--control);
}
.graphics a > svg:first-child {
    width: 21px;
    height: 21px;
    color: var(--accent);
}
.graphics a > svg:last-child {
    width: 16px;
    transition: transform 0.2s var(--ease);
}
.graphics a:hover > svg:last-child {
    transform: translateX(4px);
}
.graphics a:hover h3 {
    color: var(--accent);
}
.gpu-name {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 14px;
}
.gpu-name h3 {
    color: var(--text);
}
.hint {
    overflow-wrap: anywhere;
    padding: 0 var(--inset) 16px;
    color: var(--secondary);
}
@media (max-width: 1100px) {
    .actions button {
        height: 40px;
        padding: 0 12px;
    }
    .actions .icon {
        width: 40px;
    }
    .actions .primary {
        min-width: 124px;
    }
    .machine-info {
        gap: 12px;
        font-size: 12px;
    }
    .resource .between {
        font-size: 12px;
    }
}
@media (max-height: 740px) {
    .dashboard {
        gap: 14px;
    }
    .instruments {
        --inset: 16px;
    }
    .heading {
        padding-top: 8px;
    }
    .meters {
        margin-block: 10px;
    }
    .graphics a {
        padding-block: 12px;
    }
    .page {
        padding-bottom: 8px;
    }
}
</style>
