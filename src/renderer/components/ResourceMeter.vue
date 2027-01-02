<template>
    <section class="resource" :style="{ '--tint': tint }">
        <div class="between">
            <h3 class="row"><component :is="icon" />{{ title }}</h3>
            <div class="reading">
                <strong>{{ value ?? "—" }}</strong>
                <span v-if="value !== null">{{ unit }}</span>
                <span v-if="detail" class="detail">{{ detail }}</span>
            </div>
        </div>
        <div
            class="track"
            :role="percent === null ? undefined : 'meter'"
            :aria-label="title + ' usage'"
            :aria-valuemin="percent === null ? undefined : 0"
            :aria-valuemax="percent === null ? undefined : 100"
            :aria-valuenow="percent === null ? undefined : Math.min(100, Math.max(0, percent))"
            :title="percent === null ? undefined : percent.toFixed(1) + '%'"
        >
            <div
                :style="{
                    transform: 'scaleX(' + Math.min(1, Math.max(0, (percent ?? 0) / 100)) + ')',
                }"
            ></div>
        </div>
        <div class="details"><slot /></div>
    </section>
</template>
<script setup lang="ts">
import type { Component } from "vue";
defineProps<{
    title: string;
    icon: Component;
    tint: string;
    value: string | null;
    unit: string;
    detail?: string;
    percent: number | null;
}>();
</script>
<style scoped>
.resource {
    display: grid;
    align-content: start;
}
.resource > .between {
    min-height: 24px;
}
h3 {
    font-size: 15px;
    gap: 8px;
}
h3 svg.lucide {
    color: var(--tint);
    width: 19px;
    height: 19px;
}
.reading {
    display: flex;
    gap: 4px;
    align-items: baseline;
    flex-wrap: wrap;
    justify-content: end;
    color: var(--secondary);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
}
strong {
    font-weight: 600;
    font-size: 21px;
    line-height: 1;
    color: var(--text);
    letter-spacing: -0.035em;
}
.detail {
    color: var(--muted);
    margin-left: 2px;
    font-size: 12px;
}
.track {
    background: var(--border);
    margin: 14px 0 10px;
    mask: repeating-linear-gradient(90deg, #000 0 calc(2.5% - 2px), transparent 0 2.5%);
}
.track div {
    background: var(--tint);
    height: 13px;
    transform-origin: left;
    transition: transform 0.4s var(--ease);
}
.details {
    font-size: 13px;
    color: var(--muted);
}
@media (max-height: 700px) {
    .track {
        margin: 10px 0 6px;
    }
}
</style>
