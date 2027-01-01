<template>
    <div class="harbor">
        <canvas ref="display" aria-hidden="true"></canvas>
        <button
            v-if="!reduced && !paused"
            :title="enabled ? 'Pause animation' : 'Play animation'"
            @click="enabled = !enabled"
        >
            <Pause v-if="enabled" /><Play v-else />
        </button>
    </div>
</template>

<script setup lang="ts">
import { ref, watch, onMounted, onUnmounted } from "vue";
import { Pause, Play } from "@lucide/vue";
import { harbor } from "../lib/harbor";

const props = defineProps<{ night?: boolean; paused?: boolean }>();
const display = ref<HTMLCanvasElement>();
const media = matchMedia("(prefers-reduced-motion: reduce)");
const reduced = ref(media.matches);
const enabled = ref(localStorage.getItem("winboat-motion") !== "off");
const visible = ref(false);
const hidden = ref(document.hidden);
let time = 0;
let draw: ReturnType<typeof harbor>;
const observer = new IntersectionObserver(([entry]) => (visible.value = entry.isIntersecting));
function visibility() {
    hidden.value = document.hidden;
}
function motion() {
    reduced.value = media.matches;
}
function paint() {
    const canvas = display.value!;
    draw = harbor(canvas, props.night);
    draw(time);
}

onMounted(() => {
    paint();
    observer.observe(display.value!);
    document.addEventListener("visibilitychange", visibility);
    media.addEventListener("change", motion);
});
onUnmounted(() => {
    observer.disconnect();
    document.removeEventListener("visibilitychange", visibility);
    media.removeEventListener("change", motion);
});
watch(
    () => props.night,
    () => {
        paint();
        if (enabled.value && !reduced.value)
            display.value!.animate([{ opacity: 0.6 }, { opacity: 1 }], { duration: 300, easing: "ease-out" });
    },
);
watch(enabled, value => localStorage.setItem("winboat-motion", value ? "on" : "off"));
watch(
    () => visible.value && !hidden.value && enabled.value && !reduced.value && !props.paused,
    (animate, _, cleanup) => {
        if (!animate) return;
        // Pixel steps are intentional. Keep the scene clock outside Vue's reactivity.
        const timer = window.setInterval(() => {
            time += 0.05;
            draw(time);
        }, 50);
        cleanup(() => clearInterval(timer));
    },
);
</script>

<style scoped>
.harbor {
    position: relative;
    background: #0c151c;
    border-radius: 8px;
    overflow: hidden;
    box-shadow:
        0 0 0 1px #000,
        0 1px 0 1px #ffffff1f;
}
canvas {
    width: 100%;
    aspect-ratio: 1.6;
    display: block;
    image-rendering: pixelated;
}
button {
    position: absolute;
    right: 12px;
    bottom: 12px;
    width: 30px;
    min-height: 30px;
    padding: 0;
    color: white;
    background: #06142499;
    border-color: #ffffff47;
}
button svg.lucide {
    width: 14px;
    height: 14px;
    fill: currentColor;
}
</style>
