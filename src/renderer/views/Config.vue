<template>
    <div class="flex flex-col gap-10 overflow-x-hidden pb-12" :class="{ hidden: !maxNumCores }">
        <!-- VM Hardware -->
        <div>
            <x-label class="mb-4 text-neutral-300">Virtual Machine (QEMU/KVM)</x-label>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="game-icons:ram"
                    title="RAM Allocation"
                    desc="How many gigabytes of RAM are allocated to the Windows virtual machine"
                    type="number"
                    unit="GB"
                    :min="MIN_VM_RAM_GB"
                    :max="maxRamGb"
                    v-model:value="wbConfig.config.vm.ramGb"
                />

                <ConfigCard
                    icon="solar:cpu-bold"
                    title="CPU Cores"
                    desc="How many CPU Cores are allocated to the Windows virtual machine"
                    type="number"
                    unit="Cores"
                    :min="2"
                    :max="maxNumCores"
                    v-model:value="wbConfig.config.vm.cpuCores"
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
                    icon="mdi:harddisk"
                    title="VirtIO Storage & Network"
                    desc="Enable VirtIO disk and NIC drivers (enable only after VirtIO drivers are installed in Windows)"
                    type="switch"
                    v-model:value="wbConfig.config.vm.useVirtio"
                />

                <ConfigCard
                    icon="mdi:monitor"
                    title="Virtual Display Adapter"
                    desc="Virtual VGA device alongside or without GPU passthrough"
                    type="dropdown"
                    :options="['virtio', 'std', 'none']"
                    v-model:value="wbConfig.config.vm.displayAdapter"
                />

                <ConfigCard
                    icon="mdi:remote-desktop"
                    title="VNC Console (127.0.0.1:5900)"
                    desc="Expose local VNC console for installer/recovery access"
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

                <div class="flex flex-row items-center gap-4">
                    <x-button :disabled="errors.length > 0 || isSaving" @click="saveAll()" class="w-32">
                        <span v-if="!isSaving">Save Config</span>
                        <x-throbber v-else class="w-8"></x-throbber>
                    </x-button>
                    <span v-if="saveNotice" class="text-sm text-emerald-400">{{ saveNotice }}</span>
                    <span v-if="saveError" class="text-sm text-red-400">{{ saveError }}</span>
                </div>
            </div>
        </div>

        <!-- GPU Passthrough (NVIDIA / VFIO + supergfxctl) -->
        <div>
            <div class="flex flex-row items-center justify-between mb-4">
                <x-label class="text-neutral-300">GPU Passthrough (NVIDIA VFIO + supergfxctl)</x-label>
                <x-button @click="refreshGpuOverview" class="text-xs">Refresh GPU Status</x-button>
            </div>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="mdi:expansion-card"
                    title="Enable GPU Passthrough"
                    desc="Attach dedicated GPU via QEMU VFIO PCIe root port (auto-switches supergfxctl if enabled)"
                    type="switch"
                    v-model:value="wbConfig.config.gpu.enabled"
                />

                <x-card
                    v-if="gpuOverview"
                    class="p-4 my-0 bg-neutral-800/55 border border-white/10 flex flex-col gap-4"
                >
                    <div class="flex flex-row items-center justify-between gap-4">
                        <div>
                            <h2 class="text-base font-semibold m-0">Target GPU</h2>
                            <p class="text-xs text-neutral-400 m-0">
                                IOMMU: {{ gpuOverview.topology.iommuEnabled ? `Active (${gpuOverview.topology.iommuGroupCount} groups)` : "Disabled" }}
                                · Chassis: {{ gpuOverview.topology.isLaptopChassis ? "Laptop" : "Desktop" }}
                            </p>
                        </div>
                        <x-select
                            class="w-96"
                            @change="(e: any) => (wbConfig.config.gpu.pciBdf = e.detail.newValue)"
                        >
                            <x-menu>
                                <x-menuitem
                                    v-for="g of gpuOverview.topology.gpus"
                                    :key="g.primary.bdf"
                                    :value="g.primary.bdf"
                                    :toggled="(wbConfig.config.gpu.pciBdf || gpuOverview.selectedGpu?.primary.bdf) === g.primary.bdf"
                                >
                                    <x-label>
                                        {{ g.primary.bdf }} — {{ g.name }} (Group {{ g.iommuGroup }}, {{ g.primary.driver || "none" }})
                                    </x-label>
                                </x-menuitem>
                            </x-menu>
                        </x-select>
                    </div>

                    <!-- supergfxctl Status -->
                    <div class="p-3 rounded-lg bg-black/25 border border-white/10 flex flex-col gap-2">
                        <div class="flex flex-row items-center justify-between">
                            <div>
                                <p class="m-0 font-semibold text-sm">
                                    supergfxctl:
                                    <span v-if="!gpuOverview.supergfx.installed" class="text-amber-400">Not installed</span>
                                    <span v-else-if="!gpuOverview.supergfx.daemonRunning" class="text-red-400">supergfxd not running</span>
                                    <span v-else class="text-emerald-400">{{ supergfxModeLabel }}</span>
                                </p>
                                <p v-if="gpuOverview.supergfx.pendingAction" class="m-0 text-xs text-amber-300">
                                    Pending: {{ gpuOverview.supergfx.pendingAction }}
                                </p>
                            </div>
                            <div v-if="gpuOverview.supergfx.daemonRunning" class="flex flex-row gap-2">
                                <x-button @click="switchSupergfx('Integrated')" :disabled="isSwitchingGpu">
                                    Integrated
                                </x-button>
                                <x-button @click="switchSupergfx('Vfio')" :disabled="isSwitchingGpu">
                                    VFIO
                                </x-button>
                            </div>
                        </div>

                        <p
                            v-for="(w, i) of gpuOverview.supergfx.configAudit.warnings"
                            :key="i"
                            class="m-0 text-xs text-amber-300"
                        >
                            ⚠ {{ w }}
                        </p>
                        <div
                            v-if="!gpuOverview.supergfx.configAudit.exists || gpuOverview.supergfx.configAudit.warnings.length > 0"
                            class="mt-1"
                        >
                            <p class="m-0 text-xs text-neutral-400">Recommended /etc/supergfxd.conf:</p>
                            <pre class="m-0 mt-1 p-2 rounded bg-black/40 text-[11px] text-neutral-300 overflow-x-auto">{{ gpuOverview.recommendedSupergfxdConf }}</pre>
                        </div>
                        <p v-if="gpuSwitchMsg" class="m-0 text-xs text-sky-300">{{ gpuSwitchMsg }}</p>
                    </div>

                    <!-- VFIO Readiness -->
                    <div
                        v-if="gpuOverview.vfio"
                        class="p-3 rounded-lg bg-black/25 border border-white/10 flex flex-col gap-2"
                    >
                        <div class="flex flex-row items-center justify-between">
                            <p class="m-0 font-semibold text-sm">VFIO Readiness</p>
                            <x-button
                                v-if="gpuOverview.vfio.groupDeviceExists && !gpuOverview.vfio.groupDeviceAccessible && gpuOverview.selectedGpu"
                                @click="fixVfioPerms(gpuOverview.selectedGpu.iommuGroup)"
                            >
                                Fix /dev/vfio Permissions
                            </x-button>
                        </div>
                        <div class="grid grid-cols-2 gap-1 text-xs">
                            <span :class="gpuOverview.selectedGpu?.isolated ? 'text-emerald-400' : 'text-red-400'">
                                {{ gpuOverview.selectedGpu?.isolated ? "✔" : "✘" }} IOMMU Group {{ gpuOverview.selectedGpu?.iommuGroup }} Isolated
                            </span>
                            <span :class="gpuOverview.vfio.allGroupMembersBoundToVfio ? 'text-emerald-400' : 'text-amber-300'">
                                {{ gpuOverview.vfio.allGroupMembersBoundToVfio ? "✔" : "✘" }} Group bound to vfio-pci
                            </span>
                            <span :class="gpuOverview.vfio.groupDeviceAccessible ? 'text-emerald-400' : 'text-amber-300'">
                                {{ gpuOverview.vfio.groupDeviceAccessible ? "✔" : "✘" }} {{ gpuOverview.vfio.groupDevicePath || "/dev/vfio/*" }} writable
                            </span>
                            <span :class="gpuOverview.vfio.memlockSufficient ? 'text-emerald-400' : 'text-amber-300'">
                                {{ gpuOverview.vfio.memlockSufficient ? "✔" : "✘" }} RLIMIT_MEMLOCK sufficient
                            </span>
                        </div>
                        <p v-for="(iss, i) of gpuOverview.vfio.issues" :key="i" class="m-0 text-xs text-amber-300">
                            • {{ iss }}
                        </p>
                        <pre
                            v-for="(cmd, i) of gpuOverview.vfio.setupCommands"
                            :key="`cmd-${i}`"
                            class="m-0 p-2 rounded bg-black/40 text-[11px] text-neutral-300 overflow-x-auto"
                        >{{ cmd }}</pre>
                    </div>
                </x-card>

                <template v-if="wbConfig.config.gpu.enabled">
                    <ConfigCard
                        icon="mdi:swap-horizontal"
                        title="Auto-Switch to VFIO on VM Start"
                        desc="Automatically switch supergfxctl from Integrated to VFIO before launching QEMU (keep off when booting directly in VFIO mode to avoid Wayland hotplug black screens)"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.autoSwitchToVfio"
                    />
                    <ConfigCard
                        icon="mdi:backup-restore"
                        title="Restore Integrated Mode on VM Stop"
                        desc="Switch supergfxctl back to Integrated after QEMU shuts down"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.restoreIntegratedOnStop"
                    />
                    <ConfigCard
                        icon="mdi:eye-off"
                        title="Hide KVM / Spoof Hyper-V Vendor ID"
                        desc="Adds kvm=off,hv_vendor_id=WinBoat01234 to prevent NVIDIA Error 43"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.hideKvm"
                    />
                    <ConfigCard
                        icon="mdi:shield-off"
                        title="Hide CPUID Hypervisor Bit (-hypervisor)"
                        desc="Optional extra anti-VM flag if NVIDIA driver still reports Error 43"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.hideHypervisorBit"
                    />
                    <ConfigCard
                        icon="mdi:battery-charging"
                        title="Inject ACPI Battery SSDT (Laptop dGPU)"
                        desc="Injects virtual PNP0C0A battery SSDT required by RTX 4060 Mobile drivers"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.injectAcpiBattery"
                    />
                    <ConfigCard
                        icon="mdi:file-code"
                        title="Custom ACPI Table (.aml) (Optional)"
                        type="custom"
                    >
                        <template #desc>
                            <span class="font-mono text-xs">{{ wbConfig.config.gpu.customAcpiTablePath || "None (built-in battery SSDT)" }}</span>
                        </template>
                        <div class="flex flex-row gap-2">
                            <x-button @click="pickAcpiTable">Select .aml</x-button>
                            <x-button v-if="wbConfig.config.gpu.customAcpiTablePath" @click="wbConfig.config.gpu.customAcpiTablePath = null">Clear</x-button>
                        </div>
                    </ConfigCard>
                    <ConfigCard
                        icon="mdi:chip"
                        title="vBIOS ROM File (Optional)"
                        type="custom"
                    >
                        <template #desc>
                            <span class="font-mono text-xs">{{ wbConfig.config.gpu.vbiosRomPath || "None (auto)" }}</span>
                        </template>
                        <div class="flex flex-row gap-2">
                            <x-button @click="pickVbios">Select .rom</x-button>
                            <x-button v-if="wbConfig.config.gpu.vbiosRomPath" @click="wbConfig.config.gpu.vbiosRomPath = null">Clear</x-button>
                        </div>
                    </ConfigCard>
                    <ConfigCard
                        icon="mdi:monitor-off"
                        title="Disable Virtual VGA When GPU Active"
                        desc="Leave off until NVIDIA driver + Virtual Display Driver + RDP GPU policies are verified"
                        type="switch"
                        v-model:value="wbConfig.config.gpu.disableVirtualDisplayWhenPassthrough"
                    />
                    <x-card class="p-3 my-0 bg-sky-950/30 border border-sky-400/20 text-xs text-sky-200">
                        WinBoat pre-configures RDP GPU acceleration policies (<code>bEnumerateHWBeforeSW</code>, <code>AVCHardwareEncodePreferred</code>, <code>AVC444ModePreferred</code>), zero-lag QEMU audio (<code>/audio-mode:1</code>), and Win11 24H2 SMB guest auth (<code>\\10.0.2.4\qemu</code> / <code>Z:</code>) in <code>guest_server/</code>. If headless NVIDIA mobile drivers need an active display head, install a Windows Virtual Display Driver (such as <code>Virtual-Display-Driver</code> / <code>IddSampleDriver</code>) inside the guest.
                    </x-card>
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

        <!-- General & FreeRDP -->
        <div>
            <x-label class="mb-4 text-neutral-300">General & FreeRDP</x-label>
            <div class="flex flex-col gap-4">
                <ConfigCard
                    icon="uil:scaling-right"
                    title="Display Scaling"
                    desc="Controls how large the display scaling is."
                    type="dropdown"
                    unit="%"
                    :options="[100, 140, 180]"
                    v-model:value="wbConfig.config.rdp.scale"
                />
                <ConfigCard
                    icon="uil:apps"
                    title="Application Scaling"
                    desc="Controls how large RemoteApp scaling is."
                    type="number"
                    :step="10"
                    :min="100"
                    :max="500"
                    v-model:value="wbConfig.config.rdp.scaleDesktop"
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
                <span v-if="resetQuestionCounter === 0">Reset Winboat & Remove VM</span>
                <span v-else-if="resetQuestionCounter === 1">Are you sure? This deletes the VM disk.</span>
                <span v-else-if="resetQuestionCounter === 2">Final check: click again to confirm.</span>
                <span v-else>Resetting Winboat...</span>
            </x-button>
        </div>
    </div>
</template>

<script setup lang="ts">
import ConfigCard from "../components/ConfigCard.vue";
import { computed, onMounted, ref } from "vue";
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
const maxRamGb = ref(0);
const smbdInstalled = ref(true);
const isSaving = ref(false);
const saveNotice = ref("");
const saveError = ref("");
const gpuOverview = ref<GpuOverview | null>(null);
const isSwitchingGpu = ref(false);
const gpuSwitchMsg = ref("");
const hostUsb = ref<HostUsbDevice[]>([]);
const selectedUsbKey = ref("");
const resetQuestionCounter = ref(0);
const isResettingWinboat = ref(false);

const supergfxModeLabel = computed(() => {
    const m = gpuOverview.value?.supergfx.currentMode;
    if (!m) return "Unknown";
    return typeof m === "string" ? m : m.Unknown;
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
    if (wbConfig.config.vm.cpuCores < 2 || wbConfig.config.vm.cpuCores > maxNumCores.value) {
        list.push(`CPU cores must be between 2 and ${maxNumCores.value}`);
    }
    if (wbConfig.config.vm.ramGb < MIN_VM_RAM_GB || wbConfig.config.vm.ramGb > maxRamGb.value) {
        list.push(`RAM must be between ${MIN_VM_RAM_GB} and ${Math.floor(maxRamGb.value)} GB`);
    }
    return list;
});

const warnings = computed(() => {
    const list: string[] = [];
    if (wbConfig.config.vm.ramGb < RECOMMENDED_VM_RAM_GB) {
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
    maxRamGb.value = Math.floor(specs.ramGb);
    smbdInstalled.value = specs.smbdInstalled;
    await refreshGpuOverview();
    await refreshUsbDevices();
});

async function saveAll() {
    isSaving.value = true;
    saveNotice.value = "";
    saveError.value = "";
    try {
        await wbConfig.save();
        saveNotice.value =
            winboat.vmStatus.value === "Running"
                ? "Saved. Restart VM to apply QEMU/GPU hardware changes."
                : "Configuration saved.";
    } catch (e) {
        saveError.value = String(e);
    } finally {
        isSaving.value = false;
    }
}

async function selectSharedFolder() {
    const dir = await api.pickDirectory("Select Folder to Share", wbConfig.config.vm.sharedFolderPath || undefined);
    if (dir) wbConfig.config.vm.sharedFolderPath = dir;
}

async function pickVbios() {
    const file = await api.pickFile("Select GPU vBIOS ROM", [{ name: "ROM", extensions: ["rom", "bin"] }]);
    if (file) wbConfig.config.gpu.vbiosRomPath = file;
}

async function pickAcpiTable() {
    const file = await api.pickFile("Select Custom ACPI Table", [{ name: "ACPI AML", extensions: ["aml"] }]);
    if (file) wbConfig.config.gpu.customAcpiTablePath = file;
}

async function refreshGpuOverview() {
    gpuOverview.value = await api.getGpuOverview();
}

async function switchSupergfx(mode: string) {
    isSwitchingGpu.value = true;
    gpuSwitchMsg.value = "";
    try {
        const res = await api.switchSupergfxMode(mode);
        gpuSwitchMsg.value = res.message;
        await refreshGpuOverview();
    } finally {
        isSwitchingGpu.value = false;
    }
}

async function fixVfioPerms(group: number) {
    gpuSwitchMsg.value = await api.fixVfioPermissions(group);
    await refreshGpuOverview();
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
