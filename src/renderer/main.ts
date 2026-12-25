import { createApp } from "vue";
import App from "./App.vue";
import { router } from "./router";
import { MotionPlugin } from "@vueuse/motion";
import "./index.css";
import VueApexCharts from "vue3-apexcharts";

createApp(App)
    .use(router)
    .use(MotionPlugin)
    .use(VueApexCharts as any)
    .mount("#app");
