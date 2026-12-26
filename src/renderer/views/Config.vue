<template>
    <div class="flex flex-col gap-10 overflow-x-hidden pb-12" :class="{ hidden: !maxNumCores }">
        <!-- Dynamic Host-Shared Resources -->
        <div>
            <x-label class="mb-4 text-neutral-300">Dynamic Host-Shared Resources (QEMU/KVM)</x-label>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="solar:cpu-bold"
                    title="Dynamic CPU Sharing"
                    :desc="`Expose all ${logicalCpus} host logical threads via KVM scheduler with no core pinning`"
                    type="switch"
                    v-model:value="wbConfig.config.vm.dynamicCpu"
                />

                <ConfigCard
                    icon="mdi:speedometer"
                    title="CPU Priority (Live)"
                    desc="Host cgroup CPU weight applied live via systemd user scope (no restart needed)"
                    type="dropdown"
                    :options="['low', 'balanced', 'high']"
                    v-model:value="wbConfig.config.vm.cpuPriority"
                />

                <ConfigCard
                    v-if="!wbConfig.config.vm.dynamicCpu"
                    icon="solar:cpu-bold"
                    title="Fixed CPU Cores"
                    desc="Manual CPU core count allocated to the Windows VM"
                    type="number"
                    unit="Cores"
                    :min="2"
                    :max="logicalCpus"
                    v-model:value="wbConfig.config.vm.cpuCores"
                />

                <ConfigCard
                    icon="game-icons:ram"
                    title="Dynamic Memory (Balloon + Free-Page Reporting)"
                    desc="Shares host RAM via memfd + virtio-balloon; expands on demand and returns idle RAM to Linux"
                    type="switch"
                    v-model:value="wbConfig.config.vm.dynamicMemory"
                />

                <ConfigCard
                    v-if="wbConfig.config.vm.dynamicMemory"
                    icon="mdi:arrow-collapse-down"
                    title="Minimum RAM Floor"
                    desc="Never shrink Windows below this amount under host memory pressure"
                    type="number"
                    unit="GB"
                    :min="MIN_VM_RAM_GB"
                    :max="maxRamGb"
                    v-model:value="wbConfig.config.vm.ramMinGb"
                />

                <ConfigCard
                    v-else
                    icon="game-icons:ram"
                    title="Fixed RAM Allocation"
                    desc="Static gigabytes of RAM allocated to the Windows VM"
                    type="number"
                    unit="GB"
                    :min="MIN_VM_RAM_GB"
                    :max="maxRamGb"
                    v-model:value="wbConfig.config.vm.ramGb"
                />

                <ConfigCard
                    icon="carbon:vmdk-disk"
                    title="Dynamic Thin-Provisioned Storage"
                    desc="Sparse qcow2 with discard/unmap & zero detection — grows only as Windows writes data"
                    type="switch"
                    v-model:value="wbConfig.config.vm.dynamicStorage"
                />

                <ConfigCard
                    v-if="wbConfig.config.vm.dynamicStorage"
                    icon="mdi:arrow-expand-horizontal"
                    title="Auto-Grow Disk Ceiling"
                    desc="Automatically add +64 GB to the virtual disk ceiling when C: reaches 90% full"
                    type="switch"
                    v-model:value="wbConfig.config.vm.autoGrowDisk"
                />

                <ConfigCard
                    icon="mdi:harddisk"
                    title="Disk Controller Bus"
                    desc="Keep 'auto' to preserve existing VM boot compatibility (NVMe for fresh installs)"
                    type="dropdown"
                    :options="['auto', 'nvme', 'virtioblk', 'ahci']"
                    v-model:value="wbConfig.config.vm.diskBus"
                />

                <ConfigCard
                    icon="fluent:folder-link-32-filled"
                    title="Shared Folder"
                    type="switch"
                    v-model:value="wbConfig.config.vm.sharedFolderEnabled"
                >
                    <template #desc>
                        Shares a host folder with Windows over QEMU user-net SMB at <span class="font-mono bg-neutral-700 rounded px-1">\\10.0.2.4\qemu</span> (auto-mapped to <span class="font-mono bg-neutral-700 rounded px-1">Z:</span>; requires <span class="font-mono bg-neutral-700 rounded px-1">samba</span>).
                    </template>
                </ConfigCard>

                <ConfigCard
                    v-if="wbConfig.config.vm.sharedFolderEnabled"
                    icon="mdi:folder-cog"
                    title="Shared Folder Location"
                    type="custom"
                >
                    <template #desc>
                        <span class="font-mono bg-neutral-700 rounded-md px-1 py-0.5">
                            {{ wbConfig.config.vm.sharedFolderPath || "Not set" }}
                        </span>
                    </template>
                    <x-button @click="selectSharedFolder">Browse</x-button>
                </ConfigCard>

                <ConfigCard
                    icon="mdi:remote-desktop"
                    title="VNC Console (127.0.0.1:5900)"
                    desc="Expose local VNC console for direct viewing, installer, and recovery"
                    type="switch"
                    v-model:value="wbConfig.config.vm.vncEnabled"
                />

                <ConfigCard
                    icon="mdi:shield-key"
                    title="TPM 2.0 Emulator (swtpm)"
                    desc="Attach software TPM 2.0 device for Windows 11"
                    type="switch"
                    v-model:value="wbConfig.config.vm.enableTpm"
                />

                <div class="flex flex-col">
                    <p class="my-0 text-yellow-500" v-for="(warning, k) of warnings" :key="`w-${k}`">⚠ {{ warning }}</p>
                    <p class="my-0 text-red-500" v-for="(error, k) of errors" :key="`e-${k}`">❗ {{ error }}</p>
                </div>
            </div>
        </div>

        <!-- Shared Dynamic GPU (Guesthouse GPU-PV) -->
        <div>
            <div class="flex flex-row items-center justify-between mb-4">
                <x-label class="text-neutral-300">Shared Dynamic GPU (Zero Passthrough Lock)</x-label>
                <x-button @click="refreshGpuOverview" class="text-xs">Refresh GPU Status</x-button>
            </div>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="mdi:expansion-card"
                    title="GPU Mode"
                    desc="'shared' shares your real host GPU simultaneously via Guesthouse GPU-PV (stock signed Windows driver); 'virtual' uses QEMU software/virtio display"
                    type="dropdown"
                    :options="['shared', 'virtual']"
                    v-model:value="wbConfig.config.gpu.mode"
                />

                <x-card
                    v-if="gpuOverview && wbConfig.config.gpu.mode === 'shared'"
                    class="p-4 my-0 bg-neutral-800/55 border border-white/10 flex flex-col gap-4"
                >
                    <!-- Runtime Status -->
                    <div class="p-3 rounded-lg bg-black/25 border border-white/10 flex flex-row items-center justify-between gap-4">
                        <div>
                            <p class="m-0 font-semibold text-sm">
                                Shared GPU Runtime (Guesthouse GPU-PV):
                                <span v-if="gpuOverview.runtime.installed" class="text-emerald-400">
                                    Installed ({{ gpuOverview.runtime.version || gpuOverview.runtime.source }})
                                </span>
                                <span v-else class="text-amber-400">Not installed</span>
                            </p>
                            <p class="m-0 text-xs text-neutral-400">
                                Hyper-V GPU-PV over VMBus — Windows loads the real signed NVIDIA 617.42 driver directly (no API translation glitches, host keeps full GPU control, Desktop &amp; VNC both work).
                            </p>
                            <p class="m-0 mt-1 text-xs" :class="gpuOverview.runtime.nvidiaDriverReady ? 'text-emerald-400' : 'text-amber-300'">
                                NVIDIA 617.42 Guest Driver: {{ gpuOverview.runtime.nvidiaDriverReady ? `Ready (${gpuOverview.runtime.nvidiaDriverVersion || '617.42'})` : "Not unpacked yet" }}
                            </p>
                            <p v-if="runtimeStatusMsg" class="m-0 mt-1 text-xs text-sky-300">{{ runtimeStatusMsg }}</p>
                        </div>
                        <x-button :disabled="installingRuntime" @click="installGpuRuntime()">
                            <x-label>
                                {{ installingRuntime ? "Installing..." : gpuOverview.runtime.installed ? "Reinstall Runtime" : "Install Runtime" }}
                            </x-label>
                        </x-button>
                    </div>

                    <!-- Target GPU -->
                    <div class="flex flex-row items-center justify-between gap-4">
                        <div>
                            <h2 class="text-base font-semibold m-0">Host GPU</h2>
                            <p class="text-xs text-neutral-400 m-0">
                                Phys Bits: {{ gpuOverview.physAddressBits }} · Auto Window: {{ gpuOverview.resolvedHostWindowMib }} MiB · VRAM Reserve: {{ gpuOverview.resolvedVramReserveMib }} MiB
                            </p>
                        </div>
                        <x-select
                            class="w-96"
                            @change="(e: any) => (wbConfig.config.gpu.hostGpuUuid = e.detail.newValue === 'auto' ? null : e.detail.newValue)"
                        >
                            <x-menu>
                                <x-menuitem value="auto" :toggled="!wbConfig.config.gpu.hostGpuUuid">
                                    <x-label>Auto (Prefer Discrete GPU)</x-label>
                                </x-menuitem>
                                <x-menuitem
                                    v-for="g of gpuOverview.gpus"
                                    :key="g.vulkanUuid || `${g.vendorIdHex}:${g.deviceIdHex}`"
                                    :value="g.vulkanUuid || 'auto'"
                                    :toggled="!!g.vulkanUuid && wbConfig.config.gpu.hostGpuUuid === g.vulkanUuid"
                                >
                                    <x-label>
                                        {{ g.name }} ({{ g.deviceType }}, {{ g.vramMib }} MiB)
                                    </x-label>
                                </x-menuitem>
                            </x-menu>
                        </x-select>
                    </div>

                    <div class="flex flex-row gap-3 items-center">
                        <x-button @click="rebuildDriversIso()" :disabled="!gpuOverview.runtime.installed || rebuildingIso">
                            <x-label>{{ rebuildingIso ? "Building..." : "Rebuild Driver ISO" }}</x-label>
                        </x-button>
                        <span class="text-xs text-neutral-400">
                            {{ gpuOverview.driversIsoReady ? "winboat-drivers.iso ready" : "ISO not built yet" }}
                        </span>
                        <span v-if="isoStatusMsg" class="text-xs text-emerald-300">{{ isoStatusMsg }}</span>
                    </div>
                </x-card>

                <template v-if="wbConfig.config.gpu.mode === 'shared'">
                    <ConfigCard
                        icon="mdi:disc"
                        title="Attach WinBoat Driver CD"
                        desc="Mount winboat-drivers.iso (official NVIDIA 617.42 + signed GuesthouseDisplay) into Windows as D:\"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.attachDriversIso"
                    />
                    <ConfigCard
                        icon="mdi:check-decagram"
                        title="Guest Driver Installed"
                        desc="Mark ON after running D:\install-drivers.bat inside Windows and rebooting once. Desktop and VNC both work at all times."
                        type="switch"
                        v-model:value="wbConfig.config.gpu.driverInstalled"
                    />
                    <ConfigCard
                        icon="mdi:monitor-shimmer"
                        title="Zero-Copy Display Driver Installed"
                        desc="Mark ON after GuesthouseDisplay (144 Hz zero-copy Wayland desktop) is installed via D:\install-drivers.bat."
                        type="switch"
                        v-model:value="wbConfig.config.gpu.displayDriverInstalled"
                    />
                    <ConfigCard
                        icon="mdi:chip"
                        title="NVIDIA PCI Render Identity (10DE:2BFE)"
                        desc="Enable ONLY after D:\install-drivers.bat stages the signed render identity package. Stops browsers & games from falling back to CPU rendering."
                        type="switch"
                        v-model:value="wbConfig.config.gpu.vendorIdentityStaged"
                    />
                </template>
            </div>
        </div>

        <!-- USB Passthrough -->
        <div>
            <x-label class="mb-4 text-neutral-300">USB Passthrough</x-label>
            <x-card class="p-4 my-0 bg-neutral-800/55 border border-white/10 flex flex-col gap-3">
                <div class="flex flex-row justify-between items-center">
                    <span class="text-sm text-neutral-400">Pass host USB devices directly to QEMU via QMP</span>
                    <x-button @click="refreshUsbDevices">Refresh USB</x-button>
                </div>
                <div
                    v-for="pt of wbConfig.config.passedThroughDevices"
                    :key="`${pt.vendorId}-${pt.productId}`"
                    class="flex justify-between items-center p-2 rounded bg-white/5"
                >
                    <span>[{{ pt.vendorId.toString(16).padStart(4, "0") }}:{{ pt.productId.toString(16).padStart(4, "0") }}] {{ pt.manufacturer || "Unknown" }} | {{ pt.product || "Device" }}</span>
                    <x-button @click="removeUsb(pt.vendorId, pt.productId)">Remove</x-button>
                </div>
                <div class="flex flex-row gap-2 items-center" v-if="availableUsbDevices.length">
                    <x-select @change="(e: any) => (selectedUsbKey = e.detail.newValue)" class="w-96">
                        <x-menu>
                            <x-menuitem
                                v-for="d of availableUsbDevices"
                                :key="`${d.vendorId}-${d.productId}`"
                                :value="`${d.vendorId}:${d.productId}`"
                            >
                                <x-label>{{ d.displayName }}{{ d.isMtp ? " (MTP)" : "" }}</x-label>
                            </x-menuitem>
                        </x-menu>
                    </x-select>
                    <x-button @click="addSelectedUsb">Add Device</x-button>
                </div>
            </x-card>
        </div>

        <!-- Desktop Display & FreeRDP -->
        <div>
            <x-label class="mb-4 text-neutral-300">Desktop Display &amp; FreeRDP</x-label>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="uil:scaling-right"
                    title="Display Scaling"
                    desc="Controls Windows Desktop RDP display scaling"
                    type="dropdown"
                    unit="%"
                    :options="[100, 140, 180]"
                    v-model:value="wbConfig.config.rdp.scale"
                />
                <ConfigCard
                    icon="uil:monitor"
                    title="Multi-Monitor Support"
                    desc="MultiMon creates separate displays; Span stretches across all monitors."
                    type="dropdown"
                    :options="Object.values(MultiMonitorMode)"
                    v-model:value="wbConfig.config.rdp.multiMonitor"
                />
                <ConfigCard
                    icon="game-icons:swipe-card"
                    title="Smartcard Passthrough"
                    desc="Pass smartcard readers into RDP sessions"
                    type="switch"
                    v-model:value="wbConfig.config.rdp.smartcardEnabled"
                />
                <ConfigCard
                    icon="fluent:remote-16-filled"
                    title="RDP Monitoring"
                    desc="Show active RDP banner when connected"
                    type="switch"
                    v-model:value="wbConfig.config.rdp.rdpMonitoringEnabled"
                />
                <ConfigCard
                    icon="mdi:animation-outline"
                    title="Disable Animations"
                    desc="Disable UI animations"
                    type="switch"
                    v-model:value="wbConfig.config.disableAnimations"
                />
                <ConfigCard
                    icon="mdi:administrator"
                    title="Advanced Settings"
                    desc="Show custom FreeRDP argument overrides"
                    type="switch"
                    v-model:value="wbConfig.config.advancedFeatures"
                />
                <x-card
                    v-if="wbConfig.config.advancedFeatures"
                    class="p-4 my-0 bg-neutral-800/55 border border-white/10 flex flex-col gap-3"
                >
                    <div class="flex flex-row items-center justify-between">
                        <h2 class="text-base font-semibold m-0">FreeRDP Arguments</h2>
                        <div class="flex flex-row gap-2">
                            <x-button @click="wbConfig.config.rdp.rdpArgs.push({ newArg: '', isReplacement: false })">Add Argument</x-button>
                            <x-button @click="wbConfig.config.rdp.rdpArgs.push({ original: '', newArg: '', isReplacement: true })">Replace Argument</x-button>
                        </div>
                    </div>
                    <div
                        v-for="(arg, idx) in wbConfig.config.rdp.rdpArgs"
                        :key="idx"
                        class="flex flex-row items-center gap-2"
                    >
                        <x-input
                            v-if="arg.isReplacement"
                            type="text"
                            class="!max-w-full flex-1"
                            placeholder="Original arg (e.g. /compression)"
                            :value="arg.original"
                            @input="(e: any) => (arg.original = e.target.value)"
                        />
                        <x-input
                            type="text"
                            class="!max-w-full flex-1"
                            placeholder="New arg (e.g. /gfx:AVC444:on)"
                            :value="arg.newArg"
                            @input="(e: any) => (arg.newArg = e.target.value)"
                        />
                        <x-button @click="wbConfig.config.rdp.rdpArgs.splice(idx, 1)">Remove</x-button>
                    </div>
                </x-card>
            </div>
        </div>

        <!-- Danger Zone -->
        <div>
            <x-label class="mb-4 text-neutral-300">Danger Zone</x-label>
            <x-button
                class="!bg-red-800/20 px-4 py-1 !border-red-500/10 generic-hover flex flex-row items-center gap-2 !text-red-300"
                @click="resetWinboat()"
                :disabled="isResettingWinboat"
            >
                <Icon icon="mdi:bomb" class="size-7"></Icon>
                <span v-if="resetQuestionCounter === 0">Reset Winboat &amp; Remove VM</span>
                <span v-else-if="resetQuestionCounter === 1">Are you sure? This deletes the VM disk.</span>
                <span v-else-if="resetQuestionCounter === 2">Final check: click again to confirm.</span>
                <span v-else>Resetting Winboat...</span>
            </x-button>
        </div>

        <!-- Sticky Save & Status Bar -->
        <div class="sticky bottom-0 z-10 bg-neutral-900/90 backdrop-blur border border-white/10 py-3 px-4 rounded-xl flex flex-row items-center justify-between gap-4">
            <div class="flex flex-row items-center gap-3">
                <x-button :disabled="errors.length > 0 || isSaving" @click="saveAll()" class="w-32">
                    <span v-if="!isSaving">Save Config</span>
                    <x-throbber v-else class="w-8"></x-throbber>
                </x-button>
                <span v-if="saveError" class="text-sm text-red-400">{{ saveError }}</span>
                <span v-else-if="saveNotice" class="text-sm text-emerald-400">{{ saveNotice }}</span>
                <span v-else class="text-xs text-neutral-400">Changes auto-save automatically.</span>
            </div>
            <span v-if="errors.length > 0" class="text-xs text-red-400">{{ errors[0] }}</span>
        </div>
    </div>
</template>

<script setup lang="ts">
import ConfigCard from "../components/ConfigCard.vue";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Icon } from "@iconify/vue";
import { Winboat } from "../lib/winboat";
import { WinboatConfig } from "../lib/config";
import { api } from "../lib/api";
import { MultiMonitorMode, type GpuOverview, type HostUsbDevice } from "../../types";
import { MIN_VM_RAM_GB, RECOMMENDED_VM_RAM_GB } from "../lib/constants";

const wbConfig = WinboatConfig.getInstance();
const winboat = Winboat.getInstance();
const maxNumCores = ref(0);
const logicalCpus = ref(0);
const maxRamGb = ref(0);
const smbdInstalled = ref(true);
const isSaving = ref(false);
const saveNotice = ref("");
const saveError = ref("");
const gpuOverview = ref<GpuOverview | null>(null);
const installingRuntime = ref(false);
const runtimeStatusMsg = ref("");
const rebuildingIso = ref(false);
const isoStatusMsg = ref("");
const hostUsb = ref<HostUsbDevice[]>([]);
const selectedUsbKey = ref("");
const resetQuestionCounter = ref(0);
const isResettingWinboat = ref(false);
let unlistenRuntime: (() => void) | null = null;
let readyForAutosave = false;
let autosaveTimer: ReturnType<typeof setTimeout> | null = null;
let queuedSave = false;

const hasBothIgpuAndDgpu = computed(() => {
    const gpus = gpuOverview.value?.gpus ?? [];
    return (
        gpus.some(g => g.deviceType === "integrated") &&
        gpus.some(g => g.deviceType === "discrete")
    );
});

const availableUsbDevices = computed(() =>
    hostUsb.value.filter(
        d =>
            !wbConfig.config.passedThroughDevices.some(
                pt => pt.vendorId === d.vendorId && pt.productId === d.productId,
            ),
    ),
);

const errors = computed(() => {
    const list: string[] = [];
    if (
        !wbConfig.config.vm.dynamicCpu &&
        (wbConfig.config.vm.cpuCores < 2 || wbConfig.config.vm.cpuCores > logicalCpus.value)
    ) {
        list.push(`CPU cores must be between 2 and ${logicalCpus.value}`);
    }
    if (
        !wbConfig.config.vm.dynamicMemory &&
        (wbConfig.config.vm.ramGb < MIN_VM_RAM_GB || wbConfig.config.vm.ramGb > maxRamGb.value)
    ) {
        list.push(`RAM must be between ${MIN_VM_RAM_GB} and ${Math.floor(maxRamGb.value)} GB`);
    }
    return list;
});

const warnings = computed(() => {
    const list: string[] = [];
    if (!wbConfig.config.vm.dynamicMemory && wbConfig.config.vm.ramGb < RECOMMENDED_VM_RAM_GB) {
        list.push(`Allocating less than ${RECOMMENDED_VM_RAM_GB} GB RAM may limit Windows performance`);
    }
    if (wbConfig.config.vm.sharedFolderEnabled && !smbdInstalled.value) {
        list.push("Samba (smbd) is not installed; disable Shared Folder or install samba.");
    }
    return list;
});

onMounted(async () => {
    await winboat.init();
    const specs = await api.getHostSpecs();
    maxNumCores.value = specs.cpuCores;
    logicalCpus.value = specs.logicalCpus || specs.cpuCores;
    maxRamGb.value = Math.floor(specs.ramGb);
    smbdInstalled.value = specs.smbdInstalled;
    await refreshGpuOverview();
    await refreshUsbDevices();
    unlistenRuntime = await api.onGpuRuntimeProgress(ev => {
        runtimeStatusMsg.value = `${ev.stage}: ${ev.message}`;
    });
    await nextTick();
    readyForAutosave = true;
});

onUnmounted(() => {
    if (unlistenRuntime) unlistenRuntime();
    if (autosaveTimer) {
        clearTimeout(autosaveTimer);
        autosaveTimer = null;
    }
});

watch(
    () => wbConfig.config,
    () => {
        if (!readyForAutosave || errors.value.length > 0) return;
        if (autosaveTimer) clearTimeout(autosaveTimer);
        autosaveTimer = setTimeout(() => {
            autosaveTimer = null;
            void saveAll();
        }, 250);
    },
    { deep: true },
);

async function saveAll() {
    if (isSaving.value) {
        queuedSave = true;
        return;
    }
    isSaving.value = true;
    saveNotice.value = "";
    saveError.value = "";
    try {
        await wbConfig.save();
        saveNotice.value =
            winboat.vmStatus.value === "Running"
                ? "Saved ✓ — CPU priority applied live; restart VM for hardware/GPU changes."
                : "Saved ✓";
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

async function refreshGpuOverview() {
    gpuOverview.value = await api.getGpuOverview();
}

async function installGpuRuntime() {
    installingRuntime.value = true;
    runtimeStatusMsg.value = "Starting download...";
    try {
        await api.installSharedGpuRuntime();
        await refreshGpuOverview();
        runtimeStatusMsg.value = "Shared GPU runtime installed and verified!";
    } catch (e) {
        runtimeStatusMsg.value = `Error: ${String(e)}`;
    } finally {
        installingRuntime.value = false;
    }
}

async function rebuildDriversIso() {
    rebuildingIso.value = true;
    isoStatusMsg.value = "";
    try {
        await api.buildGuestDriversIso();
        await refreshGpuOverview();
        isoStatusMsg.value = "Driver ISO rebuilt.";
    } catch (e) {
        isoStatusMsg.value = `Error: ${String(e)}`;
    } finally {
        rebuildingIso.value = false;
    }
}

async function refreshUsbDevices() {
    hostUsb.value = await api.listUsbDevices();
}

async function addSelectedUsb() {
    const [vid, pid] = selectedUsbKey.value.split(":").map(Number);
    const dev = hostUsb.value.find(d => d.vendorId === vid && d.productId === pid);
    if (!dev) return;
    await api.addUsbPassthrough(dev);
    await wbConfig.refresh();
}

async function removeUsb(vendorId: number, productId: number) {
    await api.removeUsbPassthrough(vendorId, productId);
    await wbConfig.refresh();
}

async function resetWinboat() {
    if (++resetQuestionCounter.value < 3) return;
    isResettingWinboat.value = true;
    await winboat.resetWinboat();
    await getCurrentWindow().close();
}
</script>
