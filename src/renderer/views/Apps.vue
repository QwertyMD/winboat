<template>
    <div>
        <dialog ref="addCustomAppDialog">
            <h3 class="mb-2">{{ currentAppForm.Source === "custom" ? "Edit App" : "Add App" }}</h3>
            <div class="flex flex-row gap-5 mt-4 w-[35vw]">
                <div class="flex flex-col flex-none gap-2 justify-center items-center">
                    <div class="relative">
                        <img
                            alt="Icon for current app"
                            v-if="currentAppForm.Icon"
                            :src="currentAppForm.Icon"
                            class="size-24"
                        />
                        <Icon v-else class="size-24 text-neutral-400" icon="mdi:image"></Icon>
                        <button
                            @click="pickCustomAppIcon"
                            class="flex absolute top-0 left-0 flex-col gap-1 justify-center items-center w-full h-full rounded-xl opacity-0 backdrop-blur-sm transition duration-200 bg-black/50 hover:opacity-100"
                        >
                            <Icon icon="mdi:pencil" class="size-10"></Icon>
                            <x-label>Change Icon</x-label>
                        </button>
                    </div>
                </div>
                <div class="flex flex-col gap-0.5 justify-center w-full">
                    <x-label>Name</x-label>
                    <x-input
                        :value="currentAppForm.Name"
                        class="!max-w-full"
                        @input="(e: any) => { currentAppForm.Name = e.target.value; customAppName = e.target.value; }"
                        type="text"
                    />

                    <x-label class="mt-4">Path</x-label>
                    <x-input
                        :value="currentAppForm.Path"
                        type="text"
                        class="!max-w-full"
                        @input="(e: any) => { currentAppForm.Path = e.target.value; customAppPath = e.target.value; }"
                    />

                    <x-label class="mt-2">Arguments</x-label>
                    <x-input
                        :value="currentAppForm.Args"
                        type="text"
                        class="!max-w-full"
                        placeholder="Optional"
                        @input="(e: any) => (currentAppForm.Args = e.target.value)"
                    />
                </div>
            </div>

            <div class="flex flex-col gap-1 mt-2">
                <div
                    class="flex flex-row gap-2 items-center my-0 font-semibold text-red-500"
                    v-for="(error, k) of customAppAddErrors"
                    :key="k"
                >
                    <Icon icon="fluent:warning-32-filled" class="inline size-4"></Icon>
                    <p class="!my-0">{{ error }}</p>
                </div>
            </div>

            <footer>
                <x-button @click="cancelAddCustomApp" id="cancel-button">
                    <x-label>Cancel</x-label>
                </x-button>
                <x-button
                    toggled
                    id="add-button"
                    :disabled="customAppAddErrors.length > 0 || (orginalAppForm?.Source === 'custom' && isSame)"
                    @click="saveApp"
                >
                    <x-label>{{ currentAppForm.Source === "custom" ? "Save" : "Create New" }}</x-label>
                </x-button>
            </footer>
        </dialog>

        <div
            class="flex justify-between items-center mb-6"
            :class="{
                'opacity-50 pointer-events-none': winboat.vmStatus.value !== 'Running' || !winboat.isOnline.value,
            }"
        >
            <x-label class="text-neutral-300">Apps</x-label>
            <div class="flex flex-row gap-2 justify-center items-center">
                <x-button class="flex flex-row gap-1 items-center" @click="refreshApps">
                    <Icon icon="mdi:refresh" class="size-4"></Icon>
                    <x-label>Refresh</x-label>
                </x-button>

                <x-button class="flex flex-row gap-1 items-center" @click="openAddAppDialog()">
                    <x-icon href="#add" class="qualifier"></x-icon>
                    <x-label class="qualifier">Add Custom</x-label>
                </x-button>
                <x-select
                    @change="
                        (e: any) => {
                            sortBy = e.detail.newValue;
                            wbConfig.config.appsSortOrder = e.detail.newValue;
                            void wbConfig.save();
                        }
                    "
                    :disabled="!winboat.isOnline.value"
                >
                    <x-menu>
                        <x-menuitem value="name" :toggled="sortBy === 'name'">
                            <x-icon href="#sort" class="qualifier"></x-icon>
                            <x-label><span class="qualifier">Sort By: </span>Name</x-label>
                        </x-menuitem>
                        <x-menuitem value="usage" :toggled="sortBy === 'usage'">
                            <x-icon href="#sort" class="qualifier"></x-icon>
                            <x-label><span class="qualifier">Sort By: </span>Usage</x-label>
                        </x-menuitem>
                    </x-menu>
                </x-select>
                <x-select
                    @change="(e: any) => (filterBy = e.detail.newValue)"
                    :disabled="!winboat.isOnline.value"
                    class="flex flex-row-reverse gap-1 items-center justify-center"
                >
                    <Icon icon="mdi:filter-outline" style="width: 17; height: 17"></Icon>
                    <x-menu>
                        <x-menuitem value="all" toggled>
                            <x-label><span class="qualifier">Filter: </span>All</x-label>
                        </x-menuitem>
                        <x-menuitem v-for="(label, value) in AllSources" :key="value" :value="value">
                            <x-label><span class="qualifier">Filter: </span>{{ label }}</x-label>
                        </x-menuitem>
                    </x-menu>
                </x-select>

                <x-input
                    id="search-term"
                    class="m-0 w-64 max-w-64"
                    type="text"
                    maxlength="32"
                    :value="searchInput"
                    @input="(e: any) => (searchInput = e.target.value)"
                    :disabled="!winboat.isOnline.value"
                >
                    <x-icon href="#search"></x-icon>
                    <x-label>Search</x-label>
                </x-input>
            </div>
        </div>
        <div v-if="winboat.isOnline.value" class="px-2">
            <TransitionGroup
                v-if="apps.length"
                name="apps"
                tag="x-card"
                class="grid gap-4 bg-transparent border-none app-grid"
            >
                <x-card
                    v-for="app of computedApps"
                    :key="app.id"
                    class="flex relative flex-row gap-2 justify-between items-center p-2 my-0 cursor-pointer generic-hover bg-neutral-800/55 border border-white/10"
                    :class="{
                        'bg-gradient-to-r from-yellow-600/20 bg-neutral-800/20': app.Source === 'custom',
                        'app-launching': launchingAppId === app.id,
                    }"
                    @click="handleLaunchApp(app)"
                    @contextmenu="openContextMenu($event, app)"
                >
                    <div class="flex flex-row items-center gap-2 w-[85%]">
                        <img
                            class="rounded-md size-10"
                            :src="`data:image/png;charset=utf-8;base64,${app.Icon}`"
                            alt="App Icon"
                        />
                        <x-label class="truncate text-ellipsis">{{ app.Name }}</x-label>
                    </div>
                    <Icon icon="cuida:caret-right-outline"></Icon>
                </x-card>
            </TransitionGroup>
            <div v-else class="flex justify-center items-center mt-40">
                <x-throbber class="w-16 h-16"></x-throbber>
            </div>
            <WBContextMenu key="contextMenu" ref="contextMenuRef" @hide="onContextMenuHide">
                <WBMenuItem @click="launchApp">
                    <Icon class="size-4" icon="mdi:play-circle-outline"></Icon>
                    <x-label>Launch</x-label>
                </WBMenuItem>
                <WBMenuItem @click="contextMenuTarget && openEditAppDialog(contextMenuTarget)">
                    <Icon class="size-4" icon="mdi:pencil-outline"></Icon>
                    <x-label>Edit</x-label>
                </WBMenuItem>
                <WBMenuItem v-if="contextMenuTarget?.Source === 'custom'" @click="removeCustomApp">
                    <Icon class="size-4" icon="mdi:trash-can-outline"></Icon>
                    <x-label>Remove</x-label>
                </WBMenuItem>
            </WBContextMenu>
        </div>
        <div v-else class="px-2 mt-32">
            <div class="flex flex-col gap-4 justify-center items-center">
                <Icon class="text-violet-400 size-32" icon="fluent-mdl2:plug-disconnected"></Icon>
                <h1 class="text-xl font-semibold w-[30vw] text-center leading-16">
                    <span v-if="winboat.vmStatus.value === 'Stopped'">
                        The WinBoat VM is not running, please start it to view your apps list.
                    </span>
                    <span v-else>
                        The WinBoat Guest API is not online yet. Wait for Windows to finish booting or open the VNC Console.
                    </span>
                </h1>
            </div>
        </div>
    </div>
</template>

<script setup lang="ts">
import { Icon } from "@iconify/vue";
import { computed, onMounted, onUnmounted, ref, useTemplateRef, watch, nextTick } from "vue";
import { Winboat } from "../lib/winboat";
import { WinboatConfig } from "../lib/config";
import { api } from "../lib/api";
import type { WinApp } from "../../types";
import WBContextMenu from "../components/WBContextMenu.vue";
import WBMenuItem from "../components/WBMenuItem.vue";
import { AppIcons, DEFAULT_ICON } from "../data/appicons";
import { debounce } from "../utils/debounce";

const winboat = Winboat.getInstance();
const wbConfig = WinboatConfig.getInstance();
const apps = ref<WinApp[]>([]);
const searchInput = ref("");
const sortBy = ref("name");
const filterBy = ref("all");
const addCustomAppDialog = useTemplateRef("addCustomAppDialog");
const customAppName = ref("");
const customAppPath = ref("");
const customAppIcon = ref(`data:image/png;base64,${AppIcons[DEFAULT_ICON]}`);
const orginalAppForm = ref<WinApp | null>(null);
const currentAppForm = ref<WinApp>({
    Name: "",
    Path: "",
    Args: "",
    Icon: "",
    Source: "",
});

const AllSources = computed(() => {
    const sourceList: Record<string, string> = {};
    const sourceMap: Record<string, string> = {
        system: "System",
        winreg: "Windows Registry",
        startmenu: "Start Menu",
        uwp: "Microsoft Store",
        internal: "Internal",
    };

    for (const app of apps.value) {
        sourceList[app.Source] = sourceMap[app.Source] || app.Source;
    }
    return sourceList;
});

const computedApps = computed(() => {
    let appsCache = [...apps.value];
    if (filterBy.value !== "all") {
        appsCache = appsCache.filter(app => app.Source === filterBy.value);
    }
    if (searchInput.value) {
        appsCache = appsCache.filter(app => app.Name.toLowerCase().includes(searchInput.value.toLowerCase()));
    }
    if (sortBy.value === "usage") {
        appsCache.sort((a, b) => (b.Usage ?? 0) - (a.Usage ?? 0));
    } else {
        appsCache.sort((a, b) => a.Name.localeCompare(b.Name));
    }
    return appsCache;
});

const onScroll = () => contextMenuRef.value?.hide();

onMounted(async () => {
    sortBy.value = wbConfig.config.appsSortOrder;
    await refreshApps();

    watch(winboat.isOnline, async newVal => {
        if (newVal) await refreshApps();
    });

    watch(customAppPath, async (newVal, oldVal) => {
        await debouncedFetchIcon(newVal, oldVal);
    });

    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onScroll);
});

onUnmounted(() => {
    window.removeEventListener("scroll", onScroll, true);
    window.removeEventListener("resize", onScroll);
});

async function refreshApps() {
    if (!winboat.isOnline.value) return;
    const loaded = await winboat.getApps();
    apps.value = loaded.map(app => ({
        ...app,
        Icon: app.Icon || AppIcons[DEFAULT_ICON],
        id: `${app.Source}:${app.Name}:${app.Path}`,
    }));
}

const debouncedFetchIcon = debounce(async (newVal: string, oldVal: string) => {
    if (newVal !== oldVal && newVal !== "") {
        try {
            const icon = await api.fetchAppIcon(newVal);
            customAppIcon.value = `data:image/png;base64,${icon}`;
            currentAppForm.value.Icon = customAppIcon.value;
        } catch {
            // Keep default icon
        }
    }
}, 500);

const isSame = computed(() => {
    const orig = orginalAppForm.value;
    const curr = currentAppForm.value;
    return orig ? orig.Name === curr.Name && orig.Path === curr.Path && (orig.Args || "") === (curr.Args || "") : false;
});

const customAppAddErrors = computed(() => {
    const errors: string[] = [];
    if (!customAppName.value) errors.push("A valid name is required");
    if (apps.value.some(app => app.Name === customAppName.value) && orginalAppForm.value) {
        if (orginalAppForm.value.Name !== customAppName.value || orginalAppForm.value.Source !== "custom") {
            errors.push("An app with this name already exists");
        }
    }
    if (!customAppPath.value) errors.push("A valid path is required");
    if (!customAppIcon.value) errors.push("A valid icon is required");
    return errors;
});

const launchingAppId = ref<string | null>(null);

function handleLaunchApp(app: WinApp) {
    launchingAppId.value = app.id!;
    void winboat.launchApp(app);
    setTimeout(() => {
        launchingAppId.value = null;
    }, 1200);
}

const contextMenuRef = ref();
const contextMenuTarget = ref<WinApp | null>(null);

async function openContextMenu(event: MouseEvent, app: WinApp) {
    contextMenuTarget.value = app;
    await nextTick();
    contextMenuRef.value?.show(event);
}

function openAddAppDialog() {
    orginalAppForm.value = null;
    customAppName.value = "";
    customAppPath.value = "";
    customAppIcon.value = `data:image/png;base64,${AppIcons[DEFAULT_ICON]}`;
    currentAppForm.value = {
        Name: "",
        Path: "",
        Args: "",
        Icon: customAppIcon.value,
        Source: "custom",
        Usage: 0,
    };
    contextMenuTarget.value = null;
    addCustomAppDialog.value?.showModal();
}

function openEditAppDialog(app: WinApp) {
    orginalAppForm.value = { ...app };
    customAppName.value = app.Name;
    customAppPath.value = app.Path;
    customAppIcon.value = `data:image/png;base64,${app.Icon}`;
    contextMenuTarget.value = app;
    currentAppForm.value = {
        Name: app.Name,
        Path: app.Path,
        Args: app.Args || "",
        Icon: customAppIcon.value,
        Source: app.Source,
        Usage: app.Usage,
    };
    addCustomAppDialog.value?.showModal();
}

async function saveApp() {
    const iconRaw = currentAppForm.value.Icon.replace(/^data:image\/png;base64,/, "");
    const payload: WinApp = {
        Name: currentAppForm.value.Name,
        Path: currentAppForm.value.Path,
        Args: currentAppForm.value.Args,
        Icon: iconRaw,
        Source: "custom",
    };
    if (orginalAppForm.value?.Source === "custom") {
        await winboat.updateCustomApp(orginalAppForm.value.Name, payload);
    } else {
        await winboat.addCustomApp(payload);
    }
    await refreshApps();
    cancelAddCustomApp();
}

function onContextMenuHide() {
    contextMenuTarget.value = null;
}

function launchApp() {
    if (contextMenuTarget.value) void winboat.launchApp(contextMenuTarget.value);
}

async function pickCustomAppIcon() {
    const file = await api.pickFile("Select App Icon", [
        { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "ico"] },
    ]);
    if (!file) return;
    const b64 = await api.resizeIconFile(file);
    customAppIcon.value = `data:image/png;base64,${b64}`;
    currentAppForm.value.Icon = customAppIcon.value;
}

function cancelAddCustomApp() {
    addCustomAppDialog.value?.close();
    customAppName.value = "";
    customAppPath.value = "";
}

async function removeCustomApp() {
    if (!contextMenuTarget.value) return;
    await winboat.removeCustomApp(contextMenuTarget.value);
    await refreshApps();
}
</script>

<style scoped>
.app-grid {
    grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
}
x-menu .qualifier {
    display: none;
}
.app-launching {
    animation: launch-pulse 1.2s ease-out;
}
@keyframes launch-pulse {
    0% {
        transform: scale(1);
    }
    25% {
        transform: scale(0.97);
        box-shadow: 0 0 14px 3px rgba(167, 138, 249, 0.4);
    }
    100% {
        transform: scale(1);
    }
}
</style>
