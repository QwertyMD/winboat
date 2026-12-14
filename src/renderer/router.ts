import { createMemoryHistory, createRouter, type RouteRecordRaw } from "vue-router";

import Home from "./views/Home.vue";
import SetupUI from "./views/SetupUI.vue";
import Apps from "./views/Apps.vue";
import Blank from "./views/Blank.vue";
import Config from "./views/Config.vue";

export const routes: RouteRecordRaw[] = [
    { path: "/", name: "Loading", component: Blank, meta: { icon: "line-md:loading-loop" } },
    { path: "/home", name: "Home", component: Home, meta: { icon: "fluent:home-32-filled" } },
    { path: "/setup", name: "SetupUI", component: SetupUI, meta: { icon: "fluent-mdl2:install-to-drive" } },
    { path: "/apps", name: "Apps", component: Apps, meta: { icon: "fluent:apps-32-filled" } },
    { path: "/configuration", name: "Configuration", component: Config, meta: { icon: "icon-park-outline:config" } },
];

export const router = createRouter({
    history: createMemoryHistory(),
    routes,
});
