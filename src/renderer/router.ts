import { createMemoryHistory, createRouter, type RouteRecordRaw } from "vue-router";

import Home from "./views/Home.vue";
import SetupUI from "./views/SetupUI.vue";
import Blank from "./views/Blank.vue";
import Config from "./views/Config.vue";

export const routes: RouteRecordRaw[] = [
    { path: "/", name: "Loading", component: Blank },
    { path: "/home", name: "Home", component: Home },
    { path: "/setup", name: "SetupUI", component: SetupUI },
    { path: "/configuration", name: "Configuration", component: Config },
];

export const router = createRouter({
    history: createMemoryHistory(),
    routes,
});
