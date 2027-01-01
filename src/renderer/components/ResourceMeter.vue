<template>
    <section class="resource">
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
            :aria-valuenow="percent ?? undefined"
            :title="percent === null ? undefined : percent.toFixed(1) + '%'"
        >
            <div
                :style="{
                    background: tint,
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
    align-content: center;
    padding: clamp(14px, 2.4vh, 26px) 0;
    border-bottom: 1px solid var(--line);
}
h3 {
    font-size: 16px;
}
h3 svg.lucide {
    color: var(--secondary);
    width: 19px;
    height: 19px;
}
.reading {
    display: flex;
    gap: 5px;
    align-items: baseline;
    color: var(--secondary);
    font-size: 14px;
    font-variant-numeric: tabular-nums;
}
strong {
    font-weight: 550;
    font-size: 21px;
    line-height: 1;
    color: var(--text);
    letter-spacing: -0.03em;
}
.detail {
    color: var(--muted);
    margin-left: 4px;
    font-size: 13px;
}
.track {
    background: #323539;
    margin: 13px 0 9px;
    mask: repeating-linear-gradient(90deg, #000 0 calc(2% - 2px), transparent 0 2%);
}
.track div {
    height: 11px;
    transform-origin: left;
    transition: transform 0.35s var(--ease);
}
.details {
    font-size: 13px;
    color: var(--muted);
}
@media (max-height: 700px) {
    .resource {
        padding: 12px 0;
    }
    .track {
        margin: 9px 0 7px;
    }
}
</style>
