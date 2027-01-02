<template>
    <div class="setup" ref="setup">
        <!-- Welcome -->
        <div v-if="currentStepIdx === 0" class="welcome">
            <Harbor />
            <section class="intro">
                <h1>Welcome to WinBoat</h1>
                <p>Choose how to set up Windows on your Linux machine.</p>
                <div class="sources">
                    <button
                        v-for="source in sources"
                        :key="source.title"
                        @click="
                            useExistingDisk = source.existing;
                            currentStepIdx++;
                        "
                    >
                        <MediaIcon :disk="source.existing" />
                        <span
                            ><strong>{{ source.title }}</strong
                            >{{ source.detail }}</span
                        >
                        <ArrowRight />
                    </button>
                </div>
            </section>
        </div>
        <div v-else class="wizard">
            <div class="steps">
                <div class="source-label row">
                    <MediaIcon :disk="useExistingDisk" />{{ useExistingDisk ? "Disk import" : "ISO installation" }}
                </div>
                <ol aria-label="Installation progress">
                    <li
                        v-for="(step, index) in steps.slice(1)"
                        :key="step.id"
                        :aria-current="currentStepIdx === index + 1 ? 'step' : undefined"
                        :class="{ complete: currentStepIdx > index + 1 }"
                    >
                        <span
                            ><Check v-if="currentStepIdx > index + 1" /><template v-else>{{
                                index + 1
                            }}</template></span
                        >
                        {{ step.title }}
                    </li>
                </ol>
            </div>

            <section class="panel form-panel" :key="currentStep.id">
                <!-- Pre-Requisites -->
                <div v-if="currentStep.id === 'PREREQUISITES'">
                    <h1>System check</h1>
                    <p v-if="!native" class="warning">
                        Open the WinBoat desktop app to check your host and
                        {{ useExistingDisk ? "import your disk" : "install Windows" }}.
                    </p>
                    <p v-else-if="checkError" class="error">{{ checkError }}</p>
                    <p v-else>
                        {{
                            prereqsOk
                                ? "Your host meets the requirements."
                                : "Resolve missing requirements to continue. WinBoat checks again every 3 seconds."
                        }}
                    </p>
                    <ul v-if="!checkError">
                        <li v-for="item in checks" :key="item.label" class="between check">
                            <span class="row">
                                <Circle v-if="!native" class="pending" />
                                <Check v-else-if="item.ok" class="good" aria-label="Available" />
                                <Minus v-else-if="item.optional" aria-label="Optional" />
                                <X v-else class="error" aria-label="Missing" />
                                {{ item.label }}
                            </span>
                            <span v-if="!native">{{ item.optional ? "Optional" : "Required" }}</span>
                            <span v-else :class="{ error: !item.ok && !item.optional }">{{
                                item.detail || (item.ok ? "Installed" : "Missing")
                            }}</span>
                        </li>
                    </ul>
                </div>
                <!-- Install Location & Media -->
                <div v-else-if="currentStep.id === 'LOCATION'">
                    <h1>Installation media</h1>
                    <p>Choose a folder for your virtual machine and select the Windows image.</p>
                    <label for="install-folder"
                        >Installation folder {{ freeDiskGb !== null ? " · " + freeDiskGb + " GB free" : "" }}</label
                    >
                    <div class="row">
                        <input id="install-folder" readonly :value="installFolder" />
                        <button @click="runAction(pickInstallFolder)"><FolderOpen />Browse</button>
                    </div>
                    <div class="row choices">
                        <button
                            v-for="source in sources"
                            :key="source.title"
                            :aria-pressed="useExistingDisk === source.existing"
                            @click="useExistingDisk = source.existing"
                        >
                            <component :is="source.icon" />{{ source.title }}
                        </button>
                    </div>
                    <template v-if="!useExistingDisk">
                        <div class="row">
                            <input
                                readonly
                                aria-label="Windows ISO"
                                :value="windowsIsoPath"
                                placeholder="Windows ISO required"
                            />
                            <button @click="runAction(pickWindowsIso)">Select Windows ISO</button>
                        </div>
                        <div class="row">
                            <input
                                readonly
                                aria-label="VirtIO ISO"
                                :value="virtioIsoPath"
                                placeholder="Optional VirtIO drivers"
                            />
                            <button @click="runAction(pickVirtioIso)">Select VirtIO ISO</button>
                        </div>
                    </template>
                    <div v-else class="row">
                        <input
                            readonly
                            aria-label="Existing disk"
                            :value="existingDiskPath"
                            placeholder="QCOW2, IMG or RAW disk"
                        />
                        <button @click="runAction(pickExistingDisk)">Select disk</button>
                    </div>
                </div>
                <!-- Windows & User Config -->
                <div v-else-if="currentStep.id === 'USER'">
                    <h1>Windows account</h1>
                    <p>
                        {{
                            useExistingDisk
                                ? "Enter the account details for your Windows disk."
                                : "Choose the edition on your ISO and create a local Windows account."
                        }}
                    </p>
                    <div class="fields">
                        <label
                            >Windows edition
                            <select v-model="windowsVersion">
                                <option v-for="(label, key) in WINDOWS_VERSIONS" :key="key" :value="key">
                                    {{ label }}
                                </option>
                            </select>
                        </label>
                        <label
                            >Username<input v-model="username" autocomplete="off" placeholder="At least 2 characters"
                        /></label>
                        <label
                            >Password<input
                                type="password"
                                v-model="password"
                                autocomplete="new-password"
                                placeholder="At least 4 characters"
                        /></label>
                        <label
                            >Confirm password<input
                                type="password"
                                v-model="confirmPassword"
                                autocomplete="new-password"
                        /></label>
                    </div>
                    <p v-if="userValidationHint" class="warning">{{ userValidationHint }}</p>
                </div>
                <!-- Shared Folder -->
                <div v-else-if="currentStep.id === 'SHARING'">
                    <h1>Folder sharing</h1>
                    <p>
                        Make a Linux folder available in Windows as drive Z:. You can change this later in
                        Configuration.
                    </p>
                    <label class="row sharing"
                        ><input type="checkbox" v-model="folderSharing" />Share a folder with Windows</label
                    >
                    <template v-if="folderSharing">
                        <div class="row">
                            <input aria-label="Shared folder" readonly :value="sharedFolderPath" />
                            <button @click="runAction(pickSharedFolder)"><FolderOpen />Browse</button>
                        </div>
                        <p v-if="!specs.smbdInstalled" class="warning">
                            Install Samba (smbd) to enable folder sharing.
                        </p>
                    </template>
                </div>
                <!-- Review & Install -->
                <div v-else aria-live="polite">
                    <h1>{{ installState || "Review setup" }}</h1>
                    <p v-if="installMessage && !installError">{{ installMessage }}</p>
                    <div v-if="installError" class="message error">{{ installError }}</div>
                    <template v-if="!installing && !installDone">
                        <p>
                            WinBoat allocates resources automatically. You can adjust CPU and memory later in
                            Configuration.
                        </p>
                        <dl>
                            <div>
                                <dt>Windows</dt>
                                <dd>{{ WINDOWS_VERSIONS[windowsVersion] }}</dd>
                            </div>
                            <div>
                                <dt>Username</dt>
                                <dd>{{ username.trim() }}</dd>
                            </div>
                            <div>
                                <dt>Installation folder</dt>
                                <dd>{{ installFolder }}</dd>
                            </div>
                            <div>
                                <dt>{{ useExistingDisk ? "Disk" : "Windows ISO" }}</dt>
                                <dd>{{ useExistingDisk ? existingDiskPath : windowsIsoPath }}</dd>
                            </div>
                            <div v-if="virtioIsoPath">
                                <dt>VirtIO ISO</dt>
                                <dd>{{ virtioIsoPath }}</dd>
                            </div>
                            <div>
                                <dt>Shared folder</dt>
                                <dd>{{ folderSharing ? sharedFolderPath : "Off" }}</dd>
                            </div>
                        </dl>
                    </template>
                    <template v-else-if="installing">
                        <progress aria-label="Installation in progress"></progress>
                        <p v-if="!useExistingDisk">
                            In the VNC console, press any key when prompted to boot from CD/DVD.
                        </p>
                        <div class="row">
                            <button @click="runAction(api.openVmConsole)">Open VNC console</button>
                            <button @click="runAction(api.restartVm)">Restart VM</button>
                        </div>
                    </template>
                </div>

                <p v-if="actionError" role="alert" class="error">{{ actionError }}</p>
                <div class="between navigation" v-if="!installing && !installDone">
                    <button @click="back"><ChevronLeft />Back</button>
                    <a
                        v-if="!native"
                        class="button"
                        href="https://github.com/QwertyMD/winboat#install-arch--cachyos"
                        target="_blank"
                        rel="noopener noreferrer"
                        >Installation instructions<ArrowUpRight
                    /></a>
                    <button v-else-if="currentStep.id === 'INSTALL'" class="primary" @click="beginInstall">
                        {{ installError ? "Retry" : useExistingDisk ? "Import disk" : "Install Windows" }}
                    </button>
                    <button v-else class="primary" :disabled="!canContinue" @click="currentStepIdx++">
                        Continue<ChevronRight />
                    </button>
                </div>
                <button class="primary finish" v-if="installDone" @click="finishSetup">Finish</button>
            </section>
        </div>
    </div>
</template>

<script setup lang="ts">
import MediaIcon from "../components/MediaIcon.vue";
import Harbor from "../components/Harbor.vue";
import {
    ArrowRight,
    ArrowUpRight,
    Circle,
    Check,
    ChevronLeft,
    ChevronRight,
    Disc3,
    FolderOpen,
    HardDrive,
    Minus,
    X,
} from "@lucide/vue";
import { isTauri } from "@tauri-apps/api/core";
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import { api } from "../lib/api";
import { Winboat } from "../lib/winboat";
import { MIN_HOST_RAM_GB, WINDOWS_VERSIONS } from "../lib/constants";
import type { HostSpecs, InstallConfiguration } from "../../types";

const $router = useRouter();
const native = isTauri();
const checkError = ref("");
const actionError = ref("");
const sources = [
    {
        title: "Install from ISO",
        detail: "Create a new virtual machine from a Windows 10 or 11 ISO.",
        icon: Disc3,
        existing: false,
    },
    {
        title: "Import existing disk",
        detail: "Start with a Windows disk in QCOW2, IMG or RAW format.",
        icon: HardDrive,
        existing: true,
    },
];
const steps = [
    { id: "WELCOME", title: "Welcome" },
    { id: "PREREQUISITES", title: "System check" },
    { id: "LOCATION", title: "Media" },
    { id: "USER", title: "Account" },
    { id: "SHARING", title: "Sharing" },
    { id: "INSTALL", title: "Install" },
];

const setup = ref<HTMLElement>();
const currentStepIdx = ref(0);
watch(
    currentStepIdx,
    () => {
        const title = setup.value?.querySelector("h1");
        if (title) {
            title.tabIndex = -1;
            title.focus({ preventScroll: true });
        }
        setup.value?.parentElement?.scrollTo(0, 0);
    },
    { flush: "post" },
);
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
const freeDiskGb = ref<number | null>(null);
const useExistingDisk = ref(false);
const windowsIsoPath = ref("");
const virtioIsoPath = ref("");
const existingDiskPath = ref("");
const windowsVersion = ref("11");
const username = ref("winboat");
const password = ref("");
const confirmPassword = ref("");
const folderSharing = ref(false);
const sharedFolderPath = ref("");
const installing = ref(false);
const installDone = ref(false);
const installState = ref("");
const installMessage = ref("");
const installError = ref("");

let prereqTimer: number | null = null;
let unlistenProgress: (() => void) | null = null;

const checks = computed(() => {
    const host = specs.value;
    return [
        {
            label: `At least ${MIN_HOST_RAM_GB} GB of memory`,
            detail: `${host.ramGb} GB`,
            ok: host.ramGb >= MIN_HOST_RAM_GB,
        },
        {
            label: "At least 2 CPU cores",
            detail: `${host.cpuCores} cores · ${host.logicalCpus} threads`,
            ok: host.cpuCores >= 2,
        },
        { label: "KVM virtualization", detail: host.kvmEnabled ? "Enabled" : "Unavailable", ok: host.kvmEnabled },
        { label: "QEMU and qemu-img", ok: host.qemuInstalled && host.qemuImgInstalled },
        { label: "UEFI firmware (edk2-ovmf)", ok: !!host.ovmfCodePath },
        { label: "FreeRDP 3", ok: host.freeRdp3Installed },
        {
            label: "TPM emulator (swtpm)",
            detail: "Recommended for Windows 11",
            ok: host.swtpmInstalled,
            optional: true,
        },
        { label: "Vulkan tools", detail: "Optional for shared GPU", ok: host.vulkaninfoInstalled, optional: true },
    ];
});
const prereqsOk = computed(() => !checkError.value && checks.value.every(item => item.optional || item.ok));

const locationStepOk = computed(() => {
    if (!installFolder.value) return false;
    return useExistingDisk.value ? !!existingDiskPath.value : !!windowsIsoPath.value;
});

const RESERVED_WINDOWS_USERS = new Set(["administrator", "guest", "defaultaccount", "wdagutilityaccount"]);

const userValidationHint = computed(() => {
    const trimmed = username.value.trim();
    if (RESERVED_WINDOWS_USERS.has(trimmed.toLowerCase())) {
        return `Username "${trimmed}" is reserved by Windows. Choose another username.`;
    }
    if (trimmed.length < 2) return "Enter at least 2 characters for the username.";
    if (password.value && password.value.length < 4) return "Use at least 4 characters for the password.";
    if (confirmPassword.value.length > 0 && password.value !== confirmPassword.value) {
        return "Passwords do not match.";
    }
    return "";
});

const userStepOk = computed(() => {
    return !userValidationHint.value && !!password.value && password.value === confirmPassword.value;
});

const canContinue = computed(() => {
    switch (currentStep.value.id) {
        case "PREREQUISITES":
            return prereqsOk.value;
        case "LOCATION":
            return locationStepOk.value;
        case "USER":
            return userStepOk.value;
        default:
            return true;
    }
});

async function runAction(action: () => Promise<unknown>) {
    actionError.value = "";
    try {
        await action();
    } catch (e) {
        actionError.value = String(e);
    }
}

function back() {
    actionError.value = "";
    currentStepIdx.value--;
    installError.value = installMessage.value = installState.value = "";
}

onMounted(async () => {
    if (!native) return;
    const user = await api.getHostUsername();
    username.value = user;
    installFolder.value = `/home/${user}/winboat`;
    sharedFolderPath.value = `/home/${user}`;
    await refreshPrereqs();
    if (!virtioIsoPath.value && specs.value.virtioIsoPath) {
        virtioIsoPath.value = specs.value.virtioIsoPath;
    }
    prereqTimer = window.setInterval(() => {
        if (currentStep.value.id === "PREREQUISITES") {
            void refreshPrereqs();
        }
    }, 3000);
    unlistenProgress = await api.onInstallProgress(ev => {
        actionError.value = "";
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
    try {
        specs.value = await api.getHostSpecs();
        checkError.value = "";
    } catch (e) {
        checkError.value = String(e);
        return;
    }
    if (installFolder.value) {
        try {
            const disk = await api.getDiskSpace(installFolder.value);
            freeDiskGb.value = disk.freeGb;
        } catch {
            freeDiskGb.value = null;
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
    installState.value = "Preparing Windows";
    installMessage.value = "";
    installing.value = true;
    installError.value = "";
    const cfg: InstallConfiguration = {
        windowsVersion: windowsVersion.value,
        windowsLanguage: "English",
        installFolder: installFolder.value,
        username: username.value.trim(),
        password: password.value,
        windowsIsoPath: useExistingDisk.value ? null : windowsIsoPath.value,
        virtioIsoPath: virtioIsoPath.value || null,
        existingDiskPath: useExistingDisk.value ? existingDiskPath.value : null,
        sharedFolderPath: folderSharing.value ? sharedFolderPath.value : null,
    };
    try {
        await api.startInstall(cfg);
    } catch (e) {
        installing.value = false;
        installState.value = "Installation failed";
        installError.value = String(e);
    }
}

async function finishSetup() {
    try {
        await Winboat.getInstance().init();
        await $router.replace("/home");
    } catch (e) {
        installError.value = String(e);
    }
}
</script>

<style scoped>
h1:focus {
    outline: none;
}
.check .pending {
    width: 12px;
    height: 12px;
    color: var(--muted);
}
.setup,
.welcome {
    height: 100%;
    display: grid;
}
.welcome {
    grid-template-rows: minmax(270px, 1fr) auto;
}
.intro {
    text-align: center;
    align-self: center;
    padding: 0 24px clamp(20px, 6vh, 84px);
    animation: enter 0.35s var(--ease);
}
.intro h1 {
    font-size: clamp(36px, 3.55vw, 54px);
    letter-spacing: -0.052em;
    font-weight: 680;
    line-height: 1.14;
}
.intro p {
    font-size: clamp(15px, 1.34vw, 18px);
    letter-spacing: -0.018em;
    margin-top: 12px;
    color: var(--secondary);
}
.sources {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 20px;
    margin: clamp(26px, 4.8vh, 52px) auto 0;
    max-width: 850px;
}
.sources button {
    padding: 24px;
    gap: 20px;
    min-height: 126px;
    text-align: left;
    border: 1px solid var(--border);
    border-radius: 18px;
    background: linear-gradient(115deg, #ffffff06, transparent), var(--panel);
    box-shadow:
        inset 0 1px #ffffff08,
        0 8px 16px #0000001a;
    color: var(--muted);
    font-size: 14px;
    font-weight: 440;
    white-space: normal;
    transition:
        transform 0.23s var(--ease),
        border-color 0.2s,
        background-color 0.2s;
}
.sources button:enabled:hover,
.sources button:focus-visible {
    background-color: var(--control);
    border-color: var(--accent);
    transform: translateY(-3px);
}
.sources button:active {
    translate: 0 2px;
}
.sources span {
    flex: 1;
}
.sources strong {
    display: block;
    font-weight: 620;
    font-size: 18px;
    line-height: 1.3;
    letter-spacing: -0.028em;
    color: var(--text);
    margin-bottom: 6px;
}
.sources svg {
    transition:
        transform 0.32s var(--ease),
        color 0.2s;
}
.sources svg:first-child {
    width: 60px;
    height: 60px;
}

.sources svg:last-child {
    width: 20px;
    height: 20px;
}
.sources button:hover svg:first-child {
    transform: translateY(-3px) rotate(-6deg);
}
.sources button:hover svg:last-child {
    transform: translateX(4px);
    color: var(--accent);
}
@media (max-width: 800px) {
    .setup .wizard {
        min-height: auto;
        grid-template-columns: minmax(0, 1fr);
        gap: 10px;
    }
    .source-label.row {
        display: none;
    }
    .wizard .form-panel {
        padding: 18px;
    }
    .navigation {
        flex-wrap: wrap;
    }
    .wizard ol {
        display: flex;
        justify-content: space-between;
        gap: 4px;
        padding: 0;
    }
    .wizard ol li {
        font-size: 12px;
        gap: 6px;
        flex-direction: column;
        padding-bottom: 6px;
    }
    .wizard ol li::after {
        display: none;
    }
    .sources {
        grid-template-columns: 1fr;
        max-width: 440px;
        gap: 12px;
    }
    .sources button {
        padding: 16px 20px;
        min-height: 100px;
    }
}
.wizard {
    width: min(92%, 960px);
    min-height: min(100%, 610px);
    margin: auto;
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    gap: 40px;
    align-items: start;
    padding-block: 24px;
}
.source-label {
    font-weight: 620;
    letter-spacing: -0.02em;
    font-size: 16px;
    padding-top: 14px;
}
.source-label svg {
    width: 34px;
}

ol {
    padding: 24px 0;
}
ol li {
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    color: var(--muted);
    font-weight: 540;
    padding-bottom: 30px;
}
ol li:not(:last-child)::after {
    content: "";
    position: absolute;
    left: 15px;
    top: 32px;
    bottom: 0;
    width: 1px;
    background: var(--border);
}
ol li.complete::after {
    background: var(--accent);
}
ol span {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 1px solid var(--border);
    background: var(--panel);
    font-variant-numeric: tabular-nums;
    transition: background 0.2s;
}
ol li[aria-current] {
    color: var(--text);
}
ol li[aria-current] span {
    background: var(--accent);
    color: var(--on-accent);
    border-color: var(--accent);
}
.complete span {
    color: var(--accent);
    border-color: var(--accent);
}
.form-panel {
    display: flex;
    flex-direction: column;
    min-height: 400px;
    padding: clamp(22px, 4vh, 38px);
}
.form-panel > div:first-child {
    flex: 1;
}
.form-panel p {
    margin: 8px 0 20px;
}
.form-panel .row + .row {
    margin-top: 12px;
}
.form-panel h1 {
    font-size: 25px;
}
.navigation {
    margin-top: 28px;
    border-top: 1px solid var(--line);
    padding-top: 20px;
}
.navigation button {
    min-width: 100px;
}
.check,
dl div {
    padding: 10px 0;
    font-size: 13px;
}
.check + .check,
dl div + div {
    border-top: 1px solid var(--line);
}
.check span + span:not(.error),
dt {
    color: var(--muted);
}
dl div {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 10px;
}
dd {
    overflow-wrap: anywhere;
}
label {
    font-size: 13px;
    color: var(--secondary);
    display: block;
}
label[for="install-folder"] {
    margin-bottom: 6px;
}
label input,
label select {
    width: 100%;
    margin-top: 6px;
}
.row input {
    flex: 1;
}
.row input[type="checkbox"] {
    flex: none;
    min-height: 0;
    margin: 0;
    width: 18px;
    height: 18px;
    accent-color: var(--accent);
}
.sharing {
    display: flex;
    cursor: pointer;
    font-weight: 540;
}
.choices {
    margin: 22px 0 16px;
}
.choices button {
    flex: 1;
}
.choices [aria-pressed="true"] {
    color: var(--accent);
    border-color: var(--accent);
    background: var(--hover);
}
.fields {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 20px;
}
progress {
    width: 100%;
    accent-color: var(--accent);
}
.finish {
    margin-top: 16px;
}
@media (max-height: 720px) {
    .check,
    dl div {
        padding-block: 7px;
    }
    .form-panel p {
        margin-bottom: 12px;
    }
    .navigation {
        margin-top: 14px;
        padding-top: 14px;
    }
    .wizard {
        padding-block: 12px;
    }
    .sources button {
        padding: 16px 22px;
        min-height: 108px;
    }
}
@media (max-width: 480px) {
    .intro {
        padding-inline: 16px;
    }
    .intro h1 {
        font-size: clamp(26px, 8vw, 34px);
    }
    .sources button {
        gap: 12px;
        padding: 16px;
    }
    .sources svg:first-child {
        width: 48px;
        height: 48px;
    }
    .sources strong {
        font-size: 16px;
    }
    .sources {
        margin-top: 24px;
    }
    .navigation button,
    .navigation a {
        min-width: auto;
        padding-inline: 9px;
        font-size: 12px;
    }
}
</style>
