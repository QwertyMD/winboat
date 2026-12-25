<template>
    <div class="relative size-full p-16 overflow-hidden">
        <div class="size-full rounded-3xl bg-[#1F1F1F] shadow-lg shadow-black/50 gap-4 p-5 grid grid-cols-2">
            <div>
                <div id="stepStatus" class="flex flex-row justify-center gap-4 pt-2">
                    <div
                        v-for="(_, idx) of steps"
                        :key="idx"
                        class="w-4 h-4 rounded-full bg-neutral-700 transition duration-1000"
                        :class="{
                            'bg-neutral-500': idx < currentStepIdx,
                            'bg-violet-400': idx === currentStepIdx,
                            'bg-neutral-700': idx > currentStepIdx,
                        }"
                    ></div>
                </div>
                <Transition name="bounce" mode="out-in">
                    <div :key="currentStepIdx" id="stepIcon" class="flex items-center justify-center relative h-full">
                        <Icon class="size-[60%] text-violet-400 z-30 relative" :icon="currentStep.icon" />
                    </div>
                </Transition>
            </div>

            <Transition name="bouncedown" mode="out-in">
                <div :key="currentStepIdx" id="stepContent" class="overflow-y-auto pr-2">
                    <!-- Welcome -->
                    <div v-if="currentStep.id === 'WELCOME'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ currentStep.title }}</h1>
                        <p class="text-lg text-gray-400">
                            WinBoat runs a direct Windows Desktop on Linux via QEMU/KVM with dynamic host-shared CPU, memory, thin-provisioned storage, and shared GPU acceleration without locking your GPU from Linux.
                        </p>
                        <div class="flex flex-row gap-4">
                            <x-button toggled class="px-6" @click="currentStepIdx++">Next</x-button>
                        </div>
                    </div>

                    <!-- Pre-Requisites -->
                    <div v-if="currentStep.id === 'PREREQUISITES'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ currentStep.title }}</h1>
                        <ul class="text-base text-gray-300 list-none space-y-2 bg-neutral-800 p-4 rounded-lg">
                            <li>
                                <span :class="specs.ramGb >= MIN_HOST_RAM_GB ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.ramGb >= MIN_HOST_RAM_GB ? "✔" : "✘" }}
                                </span>
                                At least {{ MIN_HOST_RAM_GB }} GB RAM (Detected: {{ specs.ramGb }} GB)
                            </li>
                            <li>
                                <span :class="specs.cpuCores >= 2 ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.cpuCores >= 2 ? "✔" : "✘" }}
                                </span>
                                At least 2 CPU cores (Detected: {{ specs.cpuCores }} cores / {{ specs.logicalCpus }} threads)
                            </li>
                            <li>
                                <span :class="specs.kvmEnabled ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.kvmEnabled ? "✔" : "✘" }}
                                </span>
                                KVM hardware virtualization (/dev/kvm)
                            </li>
                            <li>
                                <span :class="specs.qemuInstalled && specs.qemuImgInstalled ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.qemuInstalled && specs.qemuImgInstalled ? "✔" : "✘" }}
                                </span>
                                QEMU &amp; qemu-img installed
                            </li>
                            <li>
                                <span :class="specs.ovmfCodePath ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.ovmfCodePath ? "✔" : "✘" }}
                                </span>
                                OVMF UEFI firmware (edk2-ovmf)
                            </li>
                            <li>
                                <span :class="specs.freeRdp3Installed ? 'text-green-500' : 'text-red-500'">
                                    {{ specs.freeRdp3Installed ? "✔" : "✘" }}
                                </span>
                                FreeRDP 3.x installed
                            </li>
                            <li class="text-neutral-400 text-sm">
                                <span :class="specs.swtpmInstalled ? 'text-green-500' : 'text-yellow-400'">
                                    {{ specs.swtpmInstalled ? "✔" : "•" }}
                                </span>
                                swtpm TPM 2.0 emulator (recommended for Windows 11)
                            </li>
                            <li class="text-neutral-400 text-sm">
                                <span :class="specs.vulkaninfoInstalled ? 'text-green-500' : 'text-neutral-400'">
                                    {{ specs.vulkaninfoInstalled ? "✔" : "•" }}
                                </span>
                                Vulkan GPU tools (optional, recommended for Shared Dynamic GPU)
                            </li>
                        </ul>
                        <div class="flex flex-row gap-4 mt-4">
                            <x-button class="px-6" @click="currentStepIdx--">Back</x-button>
                            <x-button toggled class="px-6" :disabled="!prereqsOk" @click="currentStepIdx++">Next</x-button>
                        </div>
                    </div>

                    <!-- Install Location & Media -->
                    <div v-if="currentStep.id === 'LOCATION'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ currentStep.title }}</h1>
                        <div class="flex flex-row items-center gap-2">
                            <x-input type="text" readonly :value="installFolder" class="!max-w-full flex-1" />
                            <x-button toggled @click="pickInstallFolder">Select Folder</x-button>
                        </div>
                        <p class="text-xs text-neutral-400 m-0">Free space: {{ freeDiskGb }} GB</p>

                        <div class="flex flex-row gap-3 mt-2">
                            <x-button :toggled="!useExistingDisk" @click="useExistingDisk = false">Fresh Windows ISO</x-button>
                            <x-button :toggled="useExistingDisk" @click="useExistingDisk = true">Import Existing Disk</x-button>
                        </div>

                        <div v-if="!useExistingDisk" class="flex flex-col gap-3 mt-2">
                            <div class="flex flex-row items-center gap-2">
                                <x-button @click="pickWindowsIso">Select Windows ISO</x-button>
                                <span class="text-xs text-gray-300 truncate">{{ windowsIsoPath || "Required" }}</span>
                            </div>
                            <div class="flex flex-row items-center gap-2">
                                <x-button @click="pickVirtioIso">Select VirtIO ISO (Optional)</x-button>
                                <span class="text-xs text-gray-400 truncate">{{ virtioIsoPath || "Optional" }}</span>
                            </div>
                        </div>
                        <div v-else class="flex flex-row items-center gap-2 mt-2">
                            <x-button @click="pickExistingDisk">Select .qcow2 / .img</x-button>
                            <span class="text-xs text-gray-300 truncate">{{ existingDiskPath || "Required" }}</span>
                        </div>

                        <div class="flex flex-row gap-4 mt-4">
                            <x-button class="px-6" @click="currentStepIdx--">Back</x-button>
                            <x-button toggled class="px-6" :disabled="!locationStepOk" @click="currentStepIdx++">Next</x-button>
                        </div>
                    </div>

                    <!-- Windows & User Config -->
                    <div v-if="currentStep.id === 'USER'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ currentStep.title }}</h1>
                        <div class="grid grid-cols-2 gap-4">
                            <div>
                                <label class="text-xs text-neutral-400">Windows Edition</label>
                                <x-select @change="(e: any) => (windowsVersion = e.detail.newValue)" class="w-full">
                                    <x-menu>
                                        <x-menuitem v-for="(label, key) in WINDOWS_VERSIONS" :key="key" :value="key" :toggled="windowsVersion === key">
                                            <x-label>{{ label }}</x-label>
                                        </x-menuitem>
                                    </x-menu>
                                </x-select>
                            </div>
                            <div>
                                <label class="text-xs text-neutral-400">Username</label>
                                <x-input class="!max-w-full" :value="username" @input="(e: any) => (username = e.target.value)" />
                            </div>
                            <div>
                                <label class="text-xs text-neutral-400">Password</label>
                                <x-input type="password" class="!max-w-full" :value="password" @input="(e: any) => (password = e.target.value)" />
                            </div>
                            <div>
                                <label class="text-xs text-neutral-400">Confirm Password</label>
                                <x-input type="password" class="!max-w-full" :value="confirmPassword" @input="(e: any) => (confirmPassword = e.target.value)" />
                            </div>
                        </div>
                        <p v-if="userValidationHint" class="text-xs text-amber-300 m-0">{{ userValidationHint }}</p>
                        <div class="flex flex-row gap-4 mt-4">
                            <x-button class="px-6" @click="currentStepIdx--">Back</x-button>
                            <x-button toggled class="px-6" :disabled="!userStepOk" @click="currentStepIdx++">Next</x-button>
                        </div>
                    </div>

                    <!-- Dynamic Resources -->
                    <div v-if="currentStep.id === 'HARDWARE'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ currentStep.title }}</h1>

                        <x-checkbox :toggled="dynamicCpu" @toggle="dynamicCpu = !dynamicCpu">
                            <x-label>Dynamic CPU sharing (all {{ specs.logicalCpus || specs.cpuCores }} host threads, no pinning)</x-label>
                        </x-checkbox>
                        <div v-if="!dynamicCpu">
                            <label class="text-sm text-neutral-400">Fixed CPU Cores: {{ cpuCores }}</label>
                            <x-slider :value="cpuCores" :min="2" :max="Math.max(2, specs.logicalCpus || specs.cpuCores)" step="1" @change="(e: any) => (cpuCores = Number(e.target.value))" />
                        </div>

                        <x-checkbox :toggled="dynamicMemory" @toggle="dynamicMemory = !dynamicMemory">
                            <x-label>Dynamic Memory (balloon + returns idle RAM to Linux)</x-label>
                        </x-checkbox>
                        <div v-if="!dynamicMemory">
                            <label class="text-sm text-neutral-400">Fixed RAM: {{ ramGb }} GB</label>
                            <x-slider :value="ramGb" :min="MIN_VM_RAM_GB" :max="Math.max(MIN_VM_RAM_GB, Math.floor(specs.ramGb))" step="1" @change="(e: any) => (ramGb = Number(e.target.value))" />
                        </div>

                        <x-checkbox v-if="!useExistingDisk" :toggled="dynamicStorage" @toggle="dynamicStorage = !dynamicStorage">
                            <x-label>Dynamic Thin-Provisioned Storage ({{ diskSpaceGb }} GB NVMe ceiling, auto-reclaim)</x-label>
                        </x-checkbox>
                        <div v-if="!useExistingDisk && !dynamicStorage">
                            <label class="text-sm text-neutral-400">Disk Size: {{ diskSpaceGb }} GB</label>
                            <x-slider :value="diskSpaceGb" :min="MIN_DISK_GB" :max="Math.max(MIN_DISK_GB, freeDiskGb)" step="8" @change="(e: any) => (diskSpaceGb = Number(e.target.value))" />
                        </div>

                        <x-checkbox :toggled="folderSharing" @toggle="folderSharing = !folderSharing">
                            <x-label>Share host folder with Windows</x-label>
                        </x-checkbox>
                        <p v-if="folderSharing && !specs.smbdInstalled" class="text-xs text-amber-300 m-0">
                            Install <code>samba</code> (<code>smbd</code>) to use host folder sharing.
                        </p>
                        <div v-if="folderSharing" class="flex flex-row gap-2 items-center">
                            <x-input readonly :value="sharedFolderPath" class="!max-w-full flex-1" />
                            <x-button @click="pickSharedFolder">Browse</x-button>
                        </div>
                        <div class="flex flex-row gap-4 mt-4">
                            <x-button class="px-6" @click="currentStepIdx--">Back</x-button>
                            <x-button toggled class="px-6" @click="currentStepIdx++">Next</x-button>
                        </div>
                    </div>

                    <!-- Review & Install -->
                    <div v-if="currentStep.id === 'INSTALL'" class="step-block">
                        <h1 class="text-3xl font-semibold">{{ installState || "Ready to Install" }}</h1>
                        <p class="text-base text-gray-300">{{ installMessage || "Click Install to create your dynamic QEMU/KVM Windows VM." }}</p>
                        <x-card
                            v-if="installError"
                            class="bg-red-900/30 border border-red-500/40 text-red-200 p-3 text-sm whitespace-pre-wrap"
                        >
                            {{ installError }}
                        </x-card>
                        <div v-if="!installing && !installDone" class="flex flex-row gap-4">
                            <x-button class="px-6" @click="currentStepIdx--">Back</x-button>
                            <x-button toggled class="px-6" @click="beginInstall">{{ installError ? "Retry" : "Install" }}</x-button>
                        </div>
                        <div v-else-if="installing && !installDone" class="flex flex-col gap-3">
                            <x-progressbar></x-progressbar>
                            <p class="text-xs text-neutral-400 m-0">
                                In VNC Console, press any key when prompted to boot from CD/DVD.
                            </p>
                            <div class="flex flex-row gap-3">
                                <x-button @click="api.openVmConsole()">Open VNC Console</x-button>
                                <x-button @click="api.restartVm()">Restart VM</x-button>
                            </div>
                        </div>
                        <div v-else>
                            <x-button toggled class="px-6" @click="finishSetup">Finish</x-button>
                        </div>
                    </div>
                </div>
            </Transition>
        </div>
    </div>
</template>

<script setup lang="ts">
import { Icon } from "@iconify/vue";
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useRouter } from "vue-router";
import { api } from "../lib/api";
import { Winboat } from "../lib/winboat";
import {
    DEFAULT_DYNAMIC_DISK_GB,
    MIN_DISK_GB,
    MIN_HOST_RAM_GB,
    MIN_VM_RAM_GB,
    RECOMMENDED_VM_RAM_GB,
    WINDOWS_VERSIONS,
} from "../lib/constants";
import type { HostSpecs, InstallConfiguration } from "../../types";

const $router = useRouter();
const steps = [
    { id: "WELCOME", title: "Welcome to WinBoat", icon: "tdesign:wave-bye-filled" },
    { id: "PREREQUISITES", title: "Pre-Requisites", icon: "line-md:check-all" },
    { id: "LOCATION", title: "Location & Media", icon: "line-md:folder-arrow-down-filled" },
    { id: "USER", title: "Windows & User", icon: "line-md:account" },
    { id: "HARDWARE", title: "Dynamic Resources", icon: "famicons:hardware-chip-outline" },
    { id: "INSTALL", title: "Installation", icon: "line-md:downloading-loop" },
];

const currentStepIdx = ref(0);
const currentStep = computed(() => steps[currentStepIdx.value]);

const specs = ref<HostSpecs>({
    cpuCores: 2,
    logicalCpus: 4,
    ramGb: 0,
    availableRamGb: 0,
    kvmEnabled: false,
    qemuInstalled: false,
    qemuVersion: null,
    qemuImgInstalled: false,
    ovmfCodePath: null,
    ovmfVarsPath: null,
    swtpmInstalled: false,
    smbdInstalled: false,
    freeRdp3Installed: false,
    freeRdpCommand: null,
    vulkaninfoInstalled: false,
    systemdScopeAvailable: false,
    virtioIsoPath: null,
});

const installFolder = ref("");
const freeDiskGb = ref(100);
const useExistingDisk = ref(false);
const windowsIsoPath = ref("");
const virtioIsoPath = ref("");
const existingDiskPath = ref("");
const windowsVersion = ref("11");
const username = ref("winboat");
const password = ref("");
const confirmPassword = ref("");
const dynamicCpu = ref(true);
const cpuCores = ref(4);
const dynamicMemory = ref(true);
const ramGb = ref(8);
const dynamicStorage = ref(true);
const diskSpaceGb = ref(DEFAULT_DYNAMIC_DISK_GB);
const folderSharing = ref(false);
const sharedFolderPath = ref("");
const installing = ref(false);
const installDone = ref(false);
const installState = ref("");
const installMessage = ref("");
const installError = ref("");

let prereqTimer: number | null = null;
let unlistenProgress: (() => void) | null = null;

const prereqsOk = computed(
    () =>
        specs.value.ramGb >= MIN_HOST_RAM_GB &&
        specs.value.cpuCores >= 2 &&
        specs.value.kvmEnabled &&
        specs.value.qemuInstalled &&
        specs.value.qemuImgInstalled &&
        !!specs.value.ovmfCodePath &&
        specs.value.freeRdp3Installed,
);

const locationStepOk = computed(() => {
    if (!installFolder.value) return false;
    return useExistingDisk.value ? !!existingDiskPath.value : !!windowsIsoPath.value;
});

const RESERVED_WINDOWS_USERS = new Set([
    "administrator",
    "guest",
    "defaultaccount",
    "wdagutilityaccount",
]);

const userValidationHint = computed(() => {
    const trimmed = username.value.trim();
    if (RESERVED_WINDOWS_USERS.has(trimmed.toLowerCase())) {
        return `Username "${trimmed}" is reserved by Windows. Choose another username.`;
    }
    if (confirmPassword.value.length > 0 && password.value !== confirmPassword.value) {
        return "Passwords do not match.";
    }
    return "";
});

const userStepOk = computed(() => {
    const trimmed = username.value.trim();
    return (
        trimmed.length >= 2 &&
        !RESERVED_WINDOWS_USERS.has(trimmed.toLowerCase()) &&
        password.value.length >= 4 &&
        password.value === confirmPassword.value
    );
});

onMounted(async () => {
    const user = await api.getHostUsername();
    username.value = user;
    installFolder.value = `/home/${user}/winboat`;
    sharedFolderPath.value = `/home/${user}`;
    await refreshPrereqs();
    const defaultCores = Math.max(4, Math.floor((specs.value.logicalCpus || specs.value.cpuCores) / 2));
    cpuCores.value = Math.min(defaultCores, Math.max(2, specs.value.logicalCpus || specs.value.cpuCores));
    const defaultRam = Math.max(RECOMMENDED_VM_RAM_GB, Math.min(8, Math.floor(specs.value.ramGb / 2)));
    ramGb.value = Math.min(defaultRam, Math.max(MIN_VM_RAM_GB, Math.floor(specs.value.ramGb)));
    if (!virtioIsoPath.value && specs.value.virtioIsoPath) {
        virtioIsoPath.value = specs.value.virtioIsoPath;
    }
    prereqTimer = window.setInterval(() => {
        if (currentStep.value.id === "PREREQUISITES") {
            void refreshPrereqs();
        }
    }, 3000);
    unlistenProgress = await api.onInstallProgress(ev => {
        installState.value = ev.state;
        installMessage.value = ev.message;
        if (ev.state === "Completed") {
            installDone.value = true;
            installing.value = false;
            installError.value = "";
        } else if (ev.state === "Install Error") {
            installing.value = false;
            installError.value = ev.message;
        }
    });
});

onUnmounted(() => {
    if (prereqTimer) clearInterval(prereqTimer);
    if (unlistenProgress) unlistenProgress();
});

async function refreshPrereqs() {
    specs.value = await api.getHostSpecs();
    if (installFolder.value) {
        try {
            const disk = await api.getDiskSpace(installFolder.value);
            freeDiskGb.value = disk.freeGb;
        } catch {
            // ignore
        }
    }
}

async function pickInstallFolder() {
    const dir = await api.pickDirectory("Select VM Install Folder", installFolder.value);
    if (dir) {
        installFolder.value = dir.endsWith("/winboat") ? dir : `${dir}/winboat`;
        await refreshPrereqs();
    }
}

async function pickWindowsIso() {
    const file = await api.pickFile("Select Windows ISO", [{ name: "ISO", extensions: ["iso"] }]);
    if (file) windowsIsoPath.value = file;
}

async function pickVirtioIso() {
    const file = await api.pickFile("Select VirtIO Driver ISO", [{ name: "ISO", extensions: ["iso"] }]);
    if (file) virtioIsoPath.value = file;
}

async function pickExistingDisk() {
    const file = await api.pickFile("Select Existing VM Disk", [{ name: "Disk", extensions: ["qcow2", "img", "raw"] }]);
    if (file) existingDiskPath.value = file;
}

async function pickSharedFolder() {
    const dir = await api.pickDirectory("Select Shared Folder", sharedFolderPath.value);
    if (dir) sharedFolderPath.value = dir;
}

async function beginInstall() {
    installing.value = true;
    installError.value = "";
    const cfg: InstallConfiguration = {
        windowsVersion: windowsVersion.value,
        windowsLanguage: "English",
        dynamicCpu: dynamicCpu.value,
        cpuCores: cpuCores.value,
        dynamicMemory: dynamicMemory.value,
        ramGb: ramGb.value,
        dynamicStorage: dynamicStorage.value,
        installFolder: installFolder.value,
        diskSpaceGb: diskSpaceGb.value,
        username: username.value,
        password: password.value,
        windowsIsoPath: useExistingDisk.value ? null : windowsIsoPath.value,
        virtioIsoPath: virtioIsoPath.value || null,
        existingDiskPath: useExistingDisk.value ? existingDiskPath.value : null,
        sharedFolderPath: folderSharing.value ? sharedFolderPath.value : null,
    };
    await api.startInstall(cfg);
}

async function finishSetup() {
    await Winboat.getInstance().init();
    $router.push("/home");
}
</script>

<style scoped>
.step-block {
    @apply flex flex-col gap-4 h-full justify-center;
}

.bounce-enter-active,
.bounce-leave-active,
.bouncedown-enter-active,
.bouncedown-leave-active {
    transition: opacity 150ms ease-out, transform 150ms ease-out;
}

.bounce-enter-from,
.bounce-leave-to {
    opacity: 0;
    transform: scale(0.97);
}

.bouncedown-enter-from {
    opacity: 0;
    transform: translateY(8px);
}

.bouncedown-leave-to {
    opacity: 0;
    transform: translateY(-8px);
}
</style>
