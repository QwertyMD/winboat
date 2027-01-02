<template>
    <div class="window">
        <!-- Decoration -->
        <!-- Titlebar -->
        <header data-tauri-drag-region :class="{ scrolled }">
            <div class="brand" data-tauri-drag-region>
                <svg viewBox="0 0 32 32" aria-hidden="true" fill="currentColor">
                    <path d="M6 2h9v7H6zm11 1 8 2v5l-8-1zM6 11h9v7H6zm11 0 8 1v5l-8 1zM2 21l28-3-4 8H6zM2 28h28v2H2z" />
                </svg>
                WinBoat
            </div>
            <nav v-if="installed" aria-label="Main" :class="{ settings: route.name === 'Configuration' }">
                <RouterLink to="/home" title="Home (Ctrl+1)" aria-keyshortcuts="Control+1"><House />Home</RouterLink>
                <RouterLink to="/configuration" title="Configuration (Ctrl+2)" aria-keyshortcuts="Control+2"
                    ><Settings2 />Configuration</RouterLink
                >
            </nav>
        </header>

        <!-- Main Layout / SetupUI -->
        <main :key="$route.path" @scroll="scrolled = ($event.target as HTMLElement).scrollTop > 12">
            <div v-if="startupError" class="center">
                <h1>Couldn’t open WinBoat</h1>
                <p class="error">{{ startupError }}</p>
                <button class="primary" @click="start">Retry</button>
            </div>
            <RouterView v-else />
        </main>
        <footer>
            <span class="version">v{{ appVer }}</span>
            <span v-if="hostUsername"><UserRound />{{ hostUsername }}<i />Linux host</span>
            <span v-else-if="!native"><i />Browser preview</span>
            <button class="text-button" @click="guide?.showModal()">
                <BookOpen />{{ installed ? "Shortcuts" : "Setup guide" }}
            </button>
        </footer>
        <dialog class="panel guide" ref="guide" aria-labelledby="guide-title">
            <div class="between">
                <h2 id="guide-title">{{ installed ? "Keyboard shortcuts" : "Setup guide" }}</h2>
                <button class="text-button" title="Close" autofocus @click="guide?.close()"><X /></button>
            </div>
            <template v-if="installed">
                <p class="between">Home <kbd>Ctrl + 1</kbd></p>
                <p class="between">Configuration <kbd>Ctrl + 2</kbd></p>
                <p class="between">Open desktop from Home <kbd>Ctrl + Enter</kbd></p>
            </template>
            <template v-else>
                <h3>Check your Linux host</h3>
                <p>
                    WinBoat checks for at least {{ MIN_HOST_RAM_GB }} GB of memory, two CPU cores, KVM, QEMU, qemu-img,
                    UEFI firmware and FreeRDP 3.
                </p>
                <h3>Install from ISO</h3>
                <p>
                    Choose a Windows 10 or 11 ISO. Match the Windows edition to your image, then create a local account.
                </p>
                <h3>Import an existing disk</h3>
                <p>
                    Choose a QCOW2, IMG or RAW disk with Windows already installed. Use the account details from that
                    installation.
                </p>
                <p v-if="!native" class="warning">Installation and host checks require the WinBoat desktop app.</p>
            </template>
        </dialog>
    </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { House, Settings2, UserRound, X, BookOpen } from "@lucide/vue";
import { isTauri } from "@tauri-apps/api/core";
import { api } from "./lib/api";
import { Winboat } from "./lib/winboat";

import { MIN_HOST_RAM_GB } from "./lib/constants";

const guide = ref<HTMLDialogElement>();
const router = useRouter();
const route = useRoute();
const scrolled = ref(false);
watch(
    () => route.path,
    () => {
        scrolled.value = false;
    },
);
const installed = computed(() => route.name === "Home" || route.name === "Configuration");
const appVer = import.meta.env.VITE_APP_VERSION;

const native = isTauri();
const hostUsername = ref("");
const startupError = ref("");

function shortcut(event: KeyboardEvent) {
    if (
        !installed.value ||
        !event.ctrlKey ||
        event.altKey ||
        event.shiftKey ||
        event.repeat ||
        document.querySelector("dialog[open]")
    )
        return;
    if (event.key === "1") void router.push("/home");
    else if (event.key === "2" || event.key === ",") void router.push("/configuration");
    else if (event.key === "Enter" && route.name === "Home") {
        document.querySelector<HTMLButtonElement>("#desktop:enabled")?.click();
    } else return;
    event.preventDefault();
}

onMounted(start);
onMounted(() => window.addEventListener("keydown", shortcut));
onUnmounted(() => window.removeEventListener("keydown", shortcut));

async function start() {
    startupError.value = "";
    if (!native) return router.replace("/setup");
    try {
        hostUsername.value = await api.getHostUsername();
        if (await api.isInstalled()) {
            await Winboat.getInstance().init();
            await router.replace("/home");
        } else {
            await router.replace("/setup");
        }
    } catch (error) {
        startupError.value = String(error);
    }
}
</script>

<style scoped>
.window {
    height: 100vh;
    display: grid;
    grid-template-rows: 72px minmax(0, 1fr) 54px;
    background: var(--bg);
    color: var(--text);
}
header,
footer,
.brand,
nav,
a,
footer span {
    display: flex;
    align-items: center;
}
header,
footer {
    padding-inline: clamp(22px, 2.6vw, 44px);
    grid-column: 1;
}
header {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    grid-row: 1;
    position: relative;
    z-index: 3;
    background: var(--bar);
    border-bottom: 1px solid var(--line);
    transition:
        background-color 0.18s,
        border-color 0.18s;
}
.window:has(.welcome, .home) header:not(.scrolled) {
    background: transparent;
    border-color: transparent;
}
.brand {
    gap: 10px;
    font-size: 21px;
    letter-spacing: -0.8px;
    font-weight: 710;
}
.brand svg {
    width: 30px;
    pointer-events: none;
}
nav {
    position: relative;
    padding: 4px;
    border-radius: 14px;
    box-shadow: inset 0 0 0 1px #ffffff1c;
    background: #08080899;
}
nav::before {
    content: "";
    position: absolute;
    width: calc(50% - 4px);
    border-radius: 10px;
    inset: 4px auto 4px 4px;
    background: #ffffff20;
    box-shadow:
        inset 0 0 0 1px #ffffff13,
        0 2px 3px #0002;
    transition: transform 0.24s var(--ease);
}
nav.settings::before {
    transform: translateX(100%);
}
a {
    position: relative;
    justify-content: center;
    width: 136px;
    height: 32px;
    gap: 7px;
    font-weight: 560;
    font-size: 13px;
    color: var(--secondary);
    border-radius: 10px;
}
a svg.lucide {
    width: 16px;
}
a:hover,
.router-link-active {
    color: var(--text);
}
main {
    grid-row: 2;
    grid-column: 1;
    overflow-y: auto;
}
main:has(.welcome, .home) {
    grid-row: 1/3;
}
footer {
    grid-row: 3;
    gap: 12px;
    color: var(--muted);
    font-size: 12px;
}
footer span {
    gap: 10px;
}
.window:has(.config) footer {
    background: var(--bar);
    border-top: 1px solid var(--line);
}
footer svg.lucide {
    width: 15px;
}
footer button.text-button {
    margin-left: auto;
    color: var(--secondary);
    margin-right: -8px;
}
i {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: currentColor;
}
.version {
    font-variant-numeric: tabular-nums;
}
.guide h3,
.guide p.between {
    margin-top: 20px;
}
.guide p {
    margin-top: 8px;
    color: var(--secondary);
}
.guide p.warning {
    color: var(--secondary);
    margin-top: 16px;
}
kbd {
    background: var(--control);
    border-radius: 6px;
    padding: 3px 8px;
}
@media (max-height: 700px) {
    .window {
        grid-template-rows: 60px minmax(0, 1fr) 42px;
    }
}
</style>
