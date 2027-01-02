<template>
    <div class="page config" ref="page">
        <!-- Sticky Save & Status Bar -->
        <div class="between save">
            <h1>Configuration</h1>
            <div class="row">
                <span role="status">
                    <span v-if="saveError" class="error">{{ saveError }}</span>
                    <span v-else-if="isSaving">Saving…</span>
                    <span v-else-if="saveNotice" class="good">{{ saveNotice }}</span>
                    <span v-else>Changes save automatically</span>
                </span>
                <button :disabled="isSaving || !maxNumCores" @click="saveAll"><Save />Save now</button>
            </div>
        </div>

        <div v-if="loadError" class="message error" role="alert">{{ loadError }}</div>
        <div class="layout" v-if="maxNumCores">
            <nav aria-label="Configuration sections">
                <button
                    v-for="section in sections"
                    :key="section.id"
                    class="text-button"
                    :aria-current="active === section.id ? 'location' : undefined"
                    @click="jump(section.id)"
                >
                    <component :is="section.icon" />{{ section.name }}
                </button>
            </nav>
            <div class="preferences">
                <!-- Resources -->
                <h2 id="resources" tabindex="-1">Resources</h2>
                <section class="panel">
                    <ConfigCard
                        :icon="Cpu"
                        title="CPU"
                        :desc="`Auto shares all ${logicalCpus} threads with Linux.`"
                        type="dropdown"
                        :options="cpuOptions"
                        v-model:value="cpuChoice"
                    />
                    <ConfigCard
                        :icon="MemoryStick"
                        title="Memory"
                        desc="Auto adjusts memory to leave enough for Linux."
                        type="dropdown"
                        :options="ramOptions"
                        v-model:value="ramChoice"
                    />
                    <ConfigCard
                        :icon="FolderSync"
                        title="Shared folder"
                        type="switch"
                        v-model:value="wbConfig.config.vm.sharedFolderEnabled"
                    >
                        <template #desc>
                            Mount a Linux folder as <code>Z:</code> in Windows using Samba
                            (<code>\\10.0.2.4\qemu</code>).
                        </template>
                    </ConfigCard>
                    <ConfigCard
                        v-if="wbConfig.config.vm.sharedFolderEnabled"
                        :icon="FolderOpen"
                        title="Folder location"
                        type="custom"
                    >
                        <template #desc
                            ><code>{{ wbConfig.config.vm.sharedFolderPath || "Choose a folder" }}</code></template
                        >
                        <button @click="selectSharedFolder">Browse</button>
                    </ConfigCard>
                    <p class="message warning" v-for="warning of warnings" :key="warning">{{ warning }}</p>
                </section>

                <!-- Shared Dynamic GPU (Guesthouse GPU-PV) -->
                <div class="between">
                    <h2 id="graphics" tabindex="-1">Graphics</h2>
                    <button class="text-button" @click="refreshGpuOverview"><RefreshCw />Refresh GPU</button>
                </div>
                <section class="panel">
                    <ConfigCard
                        :icon="Gpu"
                        title="GPU mode"
                        desc="Shared uses your NVIDIA GPU alongside Linux. Virtual uses the QEMU display."
                        type="dropdown"
                        :options="['shared', 'virtual']"
                        v-model:value="wbConfig.config.gpu.mode"
                    />
                    <p v-if="gpuError" class="message error">{{ gpuError }}</p>
                    <template v-if="gpuOverview && wbConfig.config.gpu.mode === 'shared'">
                        <!-- Runtime Status -->
                        <ConfigCard :icon="Download" title="Guesthouse GPU-PV" type="custom">
                            <template #desc>
                                <span v-if="gpuOverview.runtime.installed" class="good"
                                    >Runtime installed
                                    {{ gpuOverview.runtime.version || gpuOverview.runtime.source }}</span
                                >
                                <span v-else class="warning">Runtime not installed</span>
                                <br />NVIDIA guest driver
                                <span :class="gpuOverview.runtime.nvidiaDriverReady ? 'good' : 'warning'">
                                    {{
                                        gpuOverview.runtime.nvidiaDriverReady
                                            ? (gpuOverview.runtime.nvidiaDriverVersion || "617.42") + " ready"
                                            : "not unpacked"
                                    }}
                                </span>
                                <span
                                    v-if="gpuOverview.runtime.installed && !gpuOverview.runtime.clipboardReady"
                                    class="block warning"
                                >
                                    Reinstall the runtime to enable clipboard sharing in Desktop.
                                </span>
                                <span v-if="runtimeStatusMsg" role="status" class="block selectable">{{
                                    runtimeStatusMsg
                                }}</span>
                            </template>
                            <button :disabled="installingRuntime" @click="installGpuRuntime">
                                {{
                                    installingRuntime
                                        ? "Installing…"
                                        : gpuOverview.runtime.installed
                                          ? "Reinstall runtime"
                                          : "Install runtime"
                                }}
                            </button>
                        </ConfigCard>
                        <!-- Target GPU -->
                        <ConfigCard
                            :icon="Monitor"
                            title="Host GPU"
                            :desc="gpuOverview.selectedGpu?.name || 'No compatible GPU detected'"
                            type="custom"
                        >
                            <select
                                v-if="nvidiaGpus.length > 1"
                                aria-label="Host GPU"
                                v-model="wbConfig.config.gpu.hostGpuUuid"
                            >
                                <option :value="null">Auto</option>
                                <option
                                    v-for="g of nvidiaGpus"
                                    :key="g.vulkanUuid || g.deviceIdHex"
                                    :value="g.vulkanUuid"
                                    :disabled="!g.vulkanUuid"
                                >
                                    {{ g.name }} ({{ g.deviceType }}, {{ g.vramMib }} MiB)
                                </option>
                            </select>
                        </ConfigCard>
                    </template>
                </section>

                <!-- USB Passthrough -->
                <div class="between">
                    <h2 id="usb-passthrough" tabindex="-1">USB passthrough</h2>
                    <button class="text-button" @click="refreshUsbDevices"><RefreshCw />Refresh USB</button>
                </div>
                <section class="panel">
                    <ConfigCard
                        v-for="pt of wbConfig.config.passedThroughDevices"
                        :key="`${pt.vendorId}-${pt.productId}`"
                        :icon="Usb"
                        :title="[pt.manufacturer, pt.product].filter(Boolean).join(' ') || 'USB device'"
                        :desc="[pt.vendorId, pt.productId].map(id => id.toString(16).padStart(4, '0')).join(':')"
                        type="custom"
                    >
                        <button @click="removeUsb(pt.vendorId, pt.productId)">Remove</button>
                    </ConfigCard>
                    <ConfigCard
                        :icon="Plug"
                        title="Host devices"
                        type="custom"
                        :desc="
                            availableUsbDevices.length
                                ? 'Connect a device directly to Windows.'
                                : 'No other USB devices available.'
                        "
                    >
                        <div class="row" v-if="availableUsbDevices.length">
                            <select aria-label="USB device" v-model="selectedUsbKey">
                                <option disabled value="">Select a device</option>
                                <option
                                    v-for="d of availableUsbDevices"
                                    :key="`${d.busNumber}-${d.deviceAddress}`"
                                    :value="`${d.vendorId}:${d.productId}`"
                                >
                                    {{ d.displayName }}{{ d.isMtp ? " (MTP)" : "" }}
                                </option>
                            </select>
                            <button :disabled="!selectedUsbKey" @click="addSelectedUsb">Add device</button>
                        </div>
                    </ConfigCard>
                </section>
                <!-- RDP Window -->
                <h2 id="remote-desktop" tabindex="-1">Remote Desktop</h2>
                <section class="panel">
                    <ConfigCard
                        :icon="Scaling"
                        title="Display scaling"
                        desc="Adjust the size of text and apps in the RDP window."
                        type="dropdown"
                        unit="%"
                        :options="[100, 140, 180]"
                        v-model:value="wbConfig.config.rdp.scale"
                    />
                    <ConfigCard
                        :icon="Monitor"
                        title="Multiple monitors"
                        desc="MultiMon creates separate displays. Span stretches one display across all monitors."
                        type="dropdown"
                        :options="Object.values(MultiMonitorMode)"
                        v-model:value="wbConfig.config.rdp.multiMonitor"
                    />
                </section>
                <!-- Danger Zone -->
                <h2 id="reset" tabindex="-1">Reset</h2>
                <section class="panel">
                    <ConfigCard
                        :icon="Trash2"
                        title="Remove virtual machine"
                        desc="Permanently delete the VM disk and reset WinBoat."
                        type="custom"
                    >
                        <button class="danger" @click="resetDialog?.showModal()">Reset WinBoat</button>
                    </ConfigCard>
                </section>
                <dialog
                    aria-labelledby="reset-title"
                    ref="resetDialog"
                    class="panel"
                    @close="
                        confirmingReset = false;
                        resetError = '';
                    "
                    @cancel="isResettingWinboat && $event.preventDefault()"
                >
                    <h2 id="reset-title">Delete the virtual machine?</h2>
                    <p>All files on the Windows disk will be lost. This cannot be undone.</p>
                    <code>{{ wbConfig.config.vm.diskPath }}</code>
                    <p v-if="resetError" class="error">{{ resetError }}</p>
                    <div class="row">
                        <button autofocus :disabled="isResettingWinboat" @click="resetDialog?.close()">Cancel</button>
                        <button class="danger" :disabled="isResettingWinboat || isSaving" @click="resetWinboat">
                            {{
                                isResettingWinboat
                                    ? "Resetting…"
                                    : confirmingReset
                                      ? "Delete disk permanently"
                                      : "Continue"
                            }}
                        </button>
                    </div>
                </dialog>
            </div>
        </div>
    </div>
</template>

<script setup lang="ts">
import ConfigCard from "../components/ConfigCard.vue";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
    Cpu,
    MemoryStick,
    Gpu,
    FolderSync,
    FolderOpen,
    Usb,
    Plug,
    Monitor,
    Scaling,
    Download,
    Trash2,
    RefreshCw,
    Save,
} from "@lucide/vue";
import { useEventListener, usePreferredReducedMotion } from "@vueuse/core";
import { useRoute } from "vue-router";
import { Winboat } from "../lib/winboat";
import { WinboatConfig } from "../lib/config";
import { api } from "../lib/api";
import { useGpu } from "../lib/gpu";
import { MultiMonitorMode, type HostUsbDevice } from "../../types";
import { HOST_RESERVED_RAM_GB, MIN_VM_RAM_GB } from "../lib/constants";

const route = useRoute();
const sections = [
    { name: "Resources", id: "resources", icon: Cpu },
    { name: "Graphics", id: "graphics", icon: Gpu },
    { name: "USB passthrough", id: "usb-passthrough", icon: Usb },
    { name: "Remote Desktop", id: "remote-desktop", icon: Monitor },
    { name: "Reset", id: "reset", icon: Trash2 },
];
const page = ref<HTMLElement>();
const active = ref("resources");
const reducedMotion = usePreferredReducedMotion();
function jump(id: string) {
    const target = document.getElementById(id);
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ behavior: reducedMotion.value === "reduce" ? "instant" : "smooth" });
    active.value = id;
}
useEventListener(
    () => page.value?.parentElement,
    "scroll",
    () => {
        const top = page.value?.querySelector(".save")?.getBoundingClientRect().bottom;
        if (!top) return;
        let current = sections[0];
        for (const section of sections) {
            const heading = document.getElementById(section.id);
            if (!heading || heading.getBoundingClientRect().top > top + 40) break;
            current = section;
        }
        active.value = current.id;
    },
);
const resetDialog = ref<HTMLDialogElement | null>(null);
const resetError = ref("");
const loadError = ref("");
const wbConfig = WinboatConfig.getInstance();
const winboat = Winboat.getInstance();
const maxNumCores = ref(0);
const logicalCpus = ref(0);
const maxRamGb = ref(0);
const smbdInstalled = ref(true);
const isSaving = ref(false);
const saveNotice = ref("");
const saveError = ref("");
const { gpuOverview, gpuError, installingRuntime, runtimeStatusMsg, refreshGpuOverview, installGpuRuntime } = useGpu();
const hostUsb = ref<HostUsbDevice[]>([]);
const selectedUsbKey = ref("");
const confirmingReset = ref(false);
const isResettingWinboat = ref(false);
let autosaveTimer: ReturnType<typeof setTimeout> | null = null;
let queuedSave = false;

const availableUsbDevices = computed(() =>
    hostUsb.value.filter(
        d =>
            !wbConfig.config.passedThroughDevices.some(
                pt => pt.vendorId === d.vendorId && pt.productId === d.productId,
            ),
    ),
);

const nvidiaGpus = computed(() => gpuOverview.value?.gpus.filter(g => g.vendor === "nvidia") ?? []);

const AUTO = "Auto";

/** Every second number up to `max`, and what is set now */
function amounts(min: number, max: number, current: number | null): number[] {
    const list = new Set<number>(current === null ? [] : [current]);
    for (let n = min; n <= max; n += 2) list.add(n);
    return [...list].sort((a, b) => a - b);
}

const cpuOptions = computed(() => {
    const { dynamicCpu, cpuCores } = wbConfig.config.vm;
    return [AUTO, ...amounts(2, logicalCpus.value, dynamicCpu ? null : cpuCores).map(n => `${n} threads`)];
});
const cpuChoice = computed({
    get: () => (wbConfig.config.vm.dynamicCpu ? AUTO : `${wbConfig.config.vm.cpuCores} threads`),
    set: choice => {
        wbConfig.config.vm.dynamicCpu = choice === AUTO;
        if (choice !== AUTO) wbConfig.config.vm.cpuCores = Number.parseInt(choice);
    },
});

const ramOptions = computed(() => {
    const { dynamicMemory, ramGb } = wbConfig.config.vm;
    const max = maxRamGb.value - HOST_RESERVED_RAM_GB;
    return [AUTO, ...amounts(MIN_VM_RAM_GB, max, dynamicMemory ? null : ramGb).map(n => `${n} GB`)];
});
const ramChoice = computed({
    get: () => (wbConfig.config.vm.dynamicMemory ? AUTO : `${wbConfig.config.vm.ramGb} GB`),
    set: choice => {
        wbConfig.config.vm.dynamicMemory = choice === AUTO;
        if (choice !== AUTO) wbConfig.config.vm.ramGb = Number.parseInt(choice);
    },
});

const warnings = computed(() => {
    const list: string[] = [];
    if (wbConfig.config.vm.sharedFolderEnabled && !smbdInstalled.value) {
        list.push("Install Samba (smbd) or turn off folder sharing.");
    }
    return list;
});

onMounted(async () => {
    const specs = await api.getHostSpecs().catch(error => {
        loadError.value = String(error);
        return null;
    });
    if (!specs) return;
    maxNumCores.value = specs.cpuCores;
    logicalCpus.value = specs.logicalCpus || specs.cpuCores;
    maxRamGb.value = Math.floor(specs.ramGb);
    smbdInstalled.value = specs.smbdInstalled;
    await nextTick();
    if (route.hash === "#graphics") jump("graphics");
    await refreshUsbDevices();
});

onUnmounted(() => {
    if (autosaveTimer) {
        clearTimeout(autosaveTimer);
        autosaveTimer = null;
        void saveAll();
    }
});

watch(
    () => [wbConfig.config.vm, wbConfig.config.gpu, wbConfig.config.rdp],
    () => {
        if (isResettingWinboat.value) return;
        if (autosaveTimer) clearTimeout(autosaveTimer);
        autosaveTimer = setTimeout(saveAll, 250);
    },
    { deep: true },
);

async function saveAll() {
    if (autosaveTimer) clearTimeout(autosaveTimer);
    autosaveTimer = null;
    if (isSaving.value) {
        queuedSave = true;
        return;
    }
    isSaving.value = true;
    saveNotice.value = "";
    saveError.value = "";
    try {
        await wbConfig.save();
        saveNotice.value = winboat.vmStatus.value === "Running" ? "Saved. Restart the VM to apply changes." : "Saved";
    } catch (e) {
        saveError.value = String(e);
    } finally {
        isSaving.value = false;
        if (queuedSave) {
            queuedSave = false;
            void saveAll();
        }
    }
}

async function selectSharedFolder() {
    const dir = await api.pickDirectory("Select Folder to Share", wbConfig.config.vm.sharedFolderPath || undefined);
    if (dir) wbConfig.config.vm.sharedFolderPath = dir;
}

async function refreshUsbDevices() {
    selectedUsbKey.value = "";
    try {
        hostUsb.value = await api.listUsbDevices();
    } catch (e) {
        loadError.value = String(e);
    }
}

async function addSelectedUsb() {
    const [vid, pid] = selectedUsbKey.value.split(":").map(Number);
    const dev = hostUsb.value.find(d => d.vendorId === vid && d.productId === pid);
    if (!dev) return;
    await updateUsb(() => api.addUsbPassthrough(dev));
}

async function removeUsb(vendorId: number, productId: number) {
    await updateUsb(() => api.removeUsbPassthrough(vendorId, productId));
}

async function updateUsb(change: () => Promise<void>) {
    try {
        await change();
        selectedUsbKey.value = "";
        wbConfig.config.passedThroughDevices = (await api.getConfig()).passedThroughDevices;
    } catch (e) {
        saveError.value = String(e);
    }
}

async function resetWinboat() {
    if (!confirmingReset.value) {
        confirmingReset.value = true;
        return;
    }
    if (autosaveTimer) clearTimeout(autosaveTimer);
    autosaveTimer = null;
    isResettingWinboat.value = true;
    try {
        await winboat.resetWinboat();
        await getCurrentWindow().close();
    } catch (e) {
        resetError.value = String(e);
        isResettingWinboat.value = false;
        confirmingReset.value = false;
    }
}
</script>

<style scoped>
.config {
    max-width: 1100px;
    padding: 0 0 40px;
}
.save {
    position: sticky;
    z-index: 1;
    top: 0;
    background: var(--bg);
    padding: 24px 0 20px;
    border-bottom: 1px solid var(--line);
}
.save .good {
    display: inline-block;
    animation: enter 0.2s var(--ease);
}
.save .row {
    font-size: 13px;
    color: var(--muted);
    gap: 18px;
}
.save .row > span {
    max-height: 72px;
    overflow: auto;
}
.layout {
    display: grid;
    grid-template-columns: 192px minmax(0, 1fr);
    gap: 26px;
}
nav {
    position: sticky;
    top: 108px;
    align-self: start;
    display: grid;
    gap: 4px;
    margin-top: 19px;
}
nav button.text-button {
    justify-content: start;
    gap: 12px;
    color: var(--muted);
    padding: 11px 12px;
}
nav button.text-button:hover,
nav button.text-button:focus-visible {
    color: var(--text);
    background: var(--panel);
}
nav button.text-button[aria-current] {
    color: var(--accent);
    background: var(--control);
}
.preferences {
    /* Leave enough scroll range to bring Reset below the sticky save bar. */
    padding-bottom: max(0px, calc(100vh - 360px));
}
.preferences h2 {
    scroll-margin-top: 110px;
}
.preferences h2:focus {
    color: var(--accent);
    outline: none;
}
.preferences > h2,
.preferences > .between {
    margin: 26px 0 12px;
    scroll-margin-top: 106px;
}
.panel:has(.setting):hover {
    border-color: var(--border);
}
.panel {
    transition: border-color 0.2s;
}
.panel > * + * {
    border-top: 1px solid var(--line);
}
.text-button {
    color: var(--accent);
}
.text-button svg {
    width: 15px;
}
select {
    max-width: min(28vw, 320px);
    text-overflow: ellipsis;
}
dialog {
    width: 440px;
}

dialog.panel > * {
    border: 0;
}
dialog p {
    margin: 14px 0;
}
dialog .row {
    justify-content: end;
    margin-top: 24px;
}
</style>
