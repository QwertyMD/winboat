<template>
    <div class="harbor">
        <canvas ref="display" aria-hidden="true"></canvas>
    </div>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import { useDebounceFn, useDocumentVisibility, useElementVisibility, useResizeObserver } from "@vueuse/core";
import { harbor } from "../lib/harbor";

const props = defineProps<{ night?: boolean }>();
const display = ref<HTMLCanvasElement>();
const visible = useElementVisibility(display);
const visibility = useDocumentVisibility();
let time = 0;
let draw: ReturnType<typeof harbor> | undefined;

function paint() {
    const canvas = display.value;
    if (!canvas?.clientHeight) return;
    draw = harbor(canvas, props.night ?? false);
    draw(time);
}
// Avoid rerolling the terrain every frame during a window resize.
const resize = useDebounceFn(paint, 100);
useResizeObserver(display, () => (draw ? resize() : paint()));
watch(() => props.night, paint);
watch(
    () => visible.value && visibility.value === "visible",
    (animate, _, cleanup) => {
        if (!animate) return;
        // Pixel steps are intentional. Keep the scene clock outside Vue's reactivity.
        const timer = window.setInterval(() => {
            time += 0.05;
            draw?.(time);
        }, 50);
        cleanup(() => clearInterval(timer));
    },
);
</script>

<style scoped>
.harbor {
    position: relative;
    min-width: 0;
    overflow: hidden;
    background: var(--bg);
}
canvas {
    width: 100%;
    height: 100%;
    position: absolute;
    display: block;
    object-fit: cover;
    image-rendering: pixelated;
}
.harbor::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(to bottom, #090d23db, #090d2359 14%, transparent 30%, transparent 68%, var(--bg));
}
</style>
