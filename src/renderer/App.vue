<template>
    <div class="window">
        <!-- Decoration -->
        <header data-tauri-drag-region>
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
            <!-- Titlebar -->
            <div v-if="native" class="controls">
                <button title="Minimize" @click="getCurrentWindow().minimize()"><Minus /></button>
                <button title="Toggle maximize" @click="getCurrentWindow().toggleMaximize()"><Square /></button>
                <button title="Close" @click="getCurrentWindow().close()"><X /></button>
            </div>
        </header>

        <!-- Main Layout / SetupUI -->
        <main :key="$route.path">
            <div v-if="startupError" class="center">
                <h1>Couldn’t open WinBoat</h1>
                <p class="error">{{ startupError }}</p>
                <button class="primary" @click="start">Retry</button>
            </div>
            <RouterView v-else />
        </main>
        <footer>
            <span v-if="hostUsername"><UserRound />{{ hostUsername }}<i />Linux host</span>
            <span v-else-if="!native">Browser preview</span>

            <span class="version">WinBoat v{{ appVer }}{{ isDev ? " · Dev" : "" }}</span>
        </footer>
    </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { House, Settings2, UserRound, Minus, Square, X } from "@lucide/vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "@tauri-apps/api/core";
import { api } from "./lib/api";
import { Winboat } from "./lib/winboat";

const router = useRouter();
const route = useRoute();
const installed = computed(() => route.name === "Home" || route.name === "Configuration");
const appVer = import.meta.env.VITE_APP_VERSION;
const isDev = import.meta.env.DEV;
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
    grid-template-rows: 64px minmax(0, 1fr) 38px;
}
header,
footer {
    display: flex;
    align-items: center;
    padding: 0 26px;
    background: var(--bar);
}
header {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    border-bottom: 1px solid var(--line);
}
.brand,
.controls,
nav,
a,
footer span {
    display: flex;
    align-items: center;
}
.brand {
    gap: 11px;
    font-weight: 680;
    font-size: 19px;
    letter-spacing: -0.65px;
}
.brand svg {
    width: 29px;
    color: var(--accent);
    pointer-events: none;
}
nav {
    padding: 3px;
    border-radius: 8px;
    background: #101113;
    position: relative;
    box-shadow: inset 0 0 0 1px #ffffff0a;
}
nav::before {
    content: "";
    position: absolute;
    width: calc(50% - 3px);
    background: #303336;
    border-radius: 6px;
    box-shadow:
        inset 0 0 0 1px #ffffff10,
        0 2px 3px #0004;
    inset: 3px auto 3px 3px;
    transition: transform 0.23s var(--ease);
}
nav.settings::before {
    transform: translateX(100%);
}
a {
    justify-content: center;
    position: relative;
    width: 140px;
    height: 31px;
    gap: 8px;
    font-weight: 530;
    font-size: 13px;
    color: var(--muted);
    transition: color 0.14s;
}
a svg.lucide {
    width: 16px;
}
a:hover,
.router-link-active {
    color: var(--text);
}
.controls {
    grid-column: 3;
    justify-self: end;
    gap: 4px;
    margin-right: -10px;
}
.controls button {
    background: transparent;
    border: none;
    width: 33px;
    min-height: 32px;
    color: var(--secondary);
    padding: 0;
}
.controls button:hover {
    background: var(--hover);
}
.controls button:last-child:hover {
    background: #b83243;
    color: white;
}
.controls button:nth-child(2) svg {
    width: 13px;
}
main {
    overflow-y: auto;
}
footer {
    border-top: 1px solid var(--line);
    gap: 22px;
    color: var(--muted);
    font-size: 12px;
}
footer span {
    gap: 8px;
}
footer svg {
    width: 14px;
}
i {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: currentColor;
}
.version {
    margin-left: auto;
}
@media (max-height: 700px) {
    .window {
        grid-template-rows: 54px minmax(0, 1fr) 32px;
    }
}
</style>
