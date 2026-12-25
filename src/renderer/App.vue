<template>
    <main
        class="overflow-hidden relative w-screen h-screen"
        :class="{ 'disable-animations': animationsDisabled }"
    >
        <!-- Decoration -->
        <div
            class="gradient-ball-left pointer-events-none absolute -z-10 left-0 bottom-0 translate-x-[-35%] translate-y-[35%] w-[70vw] aspect-square opacity-35"
        ></div>
        <div
            class="gradient-ball-right pointer-events-none absolute -z-10 right-0 top-0 translate-x-[35%] translate-y-[-35%] w-[70vw] aspect-square opacity-35"
        ></div>

        <!-- Titlebar -->
        <x-titlebar
            data-tauri-drag-region
            @buttonclick="handleTitleBarEvent"
            class="bg-neutral-900/90"
        >
            <x-label data-tauri-drag-region>WinBoat</x-label>
        </x-titlebar>

        <!-- Main Layout / SetupUI -->
        <div
            v-if="$route.name !== 'SetupUI'"
            class="flex flex-row h-[calc(100vh-2rem)]"
        >
            <x-nav class="flex flex-col flex-none gap-0.5 w-72 bg-neutral-900/65 border-r border-white/10">
                <div
                    v-if="winboat.rdpConnected.value"
                    class="w-full bg-gradient-to-r from-indigo-500 via-indigo-400 to-blue-500 text-white !mt-0 py-1 shadow-md shadow-indigo-500/50 transition-all duration-300 hover:brightness-105 flex flex-row items-center justify-center gap-2"
                >
                    <Icon class="size-5" icon="mdi:remote-desktop"></Icon>
                    <span class="font-semibold text-center"> RDP Session Active </span>
                </div>
                <div class="flex flex-row gap-4 items-center p-4">
                    <img class="w-16 rounded-full" src="/img/pfp.svg" alt="Profile" />
                    <div>
                        <x-label class="text-lg font-semibold">{{ hostUsername }}</x-label>
                        <x-label class="text-[0.8rem]">Dynamic KVM Host</x-label>
                    </div>
                </div>
                <RouterLink
                    v-for="route of routes.filter(
                        (r: RouteRecordRaw) => !['SetupUI', 'Loading'].includes(String(r.name)),
                    )"
                    :to="route.path"
                    :key="route.path"
                >
                    <x-navitem :toggled="$route.path === route.path">
                        <Icon class="mr-4 w-5 h-5" :icon="(route.meta!.icon as string)" />
                        <x-label>{{ route.name }}</x-label>
                    </x-navitem>
                </RouterLink>
                <div class="flex flex-col justify-end items-center p-4 h-full">
                    <p class="text-xs text-neutral-500">WinBoat v{{ appVer }} {{ isDev ? "Dev" : "Prod" }}</p>
                </div>
            </x-nav>
            <div class="px-5 flex-grow max-h-[calc(100vh-2rem)] overflow-y-auto py-4">
                <div class="flex flex-row gap-2 items-center my-6">
                    <Icon class="w-6 h-6 opacity-60" icon="icon-park-solid:toolkit"></Icon>
                    <h1 class="my-0 text-2xl font-semibold opacity-60">WinBoat</h1>
                    <Icon class="w-6 h-6" icon="bitcoin-icons:caret-right-filled"></Icon>
                    <Icon class="w-6 h-6" :icon="($route.meta.icon as string)"></Icon>
                    <h1 class="my-0 text-2xl font-semibold">
                        {{ $route.name }}
                    </h1>
                </div>
                <router-view v-slot="{ Component }">
                    <transition mode="out-in" name="fade">
                        <component :is="Component" />
                    </transition>
                </router-view>
            </div>
        </div>

        <div v-else class="w-full h-[calc(100vh-2rem)]">
            <RouterView />
        </div>
    </main>
</template>

<script setup lang="ts">
import { type RouteRecordRaw, RouterLink, useRouter } from "vue-router";
import { routes } from "./router";
import { Icon } from "@iconify/vue";
import { computed, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./lib/api";
import { Winboat } from "./lib/winboat";
import { WinboatConfig } from "./lib/config";

const $router = useRouter();
const appVer = import.meta.env.VITE_APP_VERSION;
const isDev = import.meta.env.DEV;
const hostUsername = ref("user");
const winboat = Winboat.getInstance();
const wbConfig = WinboatConfig.getInstance();

const animationsDisabled = computed(() => wbConfig.config.disableAnimations);

onMounted(async () => {
    hostUsername.value = await api.getHostUsername();
    const installed = await api.isInstalled();
    if (installed) {
        await winboat.init();
        $router.push("/home");
    } else {
        $router.push("/setup");
    }
});

async function handleTitleBarEvent(e: CustomEvent) {
    const win = getCurrentWindow();
    switch (e.detail) {
        case "close":
            await win.close();
            break;
        case "maximize":
            await win.toggleMaximize();
            break;
        case "minimize":
            await win.minimize();
            break;
    }
}
</script>

<style>
dialog::backdrop {
    pointer-events: none;
    backdrop-filter: blur(8px);
}

.gradient-ball-left {
    border-radius: 99999px;
    background: radial-gradient(
        circle at center,
        rgba(62, 136, 246, 0.35) 0%,
        rgba(46, 228, 227, 0.16) 40%,
        rgba(116, 80, 219, 0) 70%
    );
}

.gradient-ball-right {
    border-radius: 99999px;
    background: radial-gradient(
        circle at center,
        rgba(116, 80, 219, 0.35) 0%,
        rgba(62, 180, 246, 0.16) 40%,
        rgba(46, 228, 227, 0) 70%
    );
}

.fade-enter-active,
.fade-leave-active {
    transition: all 0.2s ease;
}

.fade-enter-from,
.fade-leave-to {
    opacity: 0;
}

.disable-animations,
.disable-animations *,
.disable-animations *::before,
.disable-animations *::after {
    animation: none !important;
    transition: none !important;
}
</style>
