<template>
    <div class="setting">
        <component :is="props.icon" />
        <div>
            <h3>{{ props.title }}</h3>
            <p>
                <slot name="desc">{{ props.desc }}</slot>
            </p>
        </div>
        <slot v-if="props.type === 'custom'" />
        <select v-else-if="props.type === 'dropdown'" :aria-label="props.title" v-model="value">
            <option v-for="opt in props.options" :key="opt" :value="opt">{{ opt }}{{ props.unit }}</option>
        </select>
        <button
            v-else
            class="switch"
            role="switch"
            :aria-label="props.title"
            :aria-checked="!!value"
            @click="
                value = !value;
                emit('toggle');
            "
        ></button>
    </div>
</template>

<script setup lang="ts">
import type { Component } from "vue";

type PropsType = {
    /**
     * Previous icon API
     * The icon displayed in the top-left corner of the card. Only accepts Iconify icon name format.
     * @example "fluent:folder-link-32-filled"
     * Now accepts a locally bundled Vue icon component.
     */
    icon: Component;

    /**
     * The title text displayed next to the icon.
     */
    title: string;

    /**
     * The description of the card. It will be displayed as a <p> tag.
     * In case you need more control over how the description is displayed, use the `desc` slot instead.
     */
    desc?: string;

    /**
     * Specifies the nature of the input value.
     * - `dropdown`: Shows a dropdown menu with values defined by the `options` prop.
     * - `switch`: Shows a toggle switch.
     * - `custom`: Shows the default slot content.
     */
    type: "dropdown" | "switch" | "custom";

    /**
     * Can be used to append some text after dropdown selections.
     */
    unit?: string;

    /**
     * Defines dropdown entries in case the `dropdown` type is specified.
     */
    options?: (string | number)[];
};

const props = defineProps<PropsType>();
const emit = defineEmits<{ toggle: [] }>();
const value = defineModel("value");
</script>

<style scoped>
.setting {
    display: grid;
    grid-template-columns: 24px minmax(0, 1fr) auto;
    align-items: center;
    gap: 16px;
    padding: 18px 22px;
}
.setting > :first-child {
    color: var(--accent);
    width: 21px;
    height: 21px;
}
p {
    margin-top: 4px;
    font-size: 13px;
    overflow-wrap: anywhere;
}
select {
    min-width: 150px;
    padding-left: 12px;
}
.switch {
    min-height: 24px;
    padding: 3px;
    width: 44px;
    border: 0;
    border-radius: 20px;
    background: var(--border);
    justify-content: start;
}
.switch::before {
    content: "";
    background: var(--text);
    border-radius: 50%;
    width: 18px;
    height: 18px;
    transition: transform 0.24s var(--ease);
}
.switch[aria-checked="true"] {
    background: var(--accent);
}
.switch[aria-checked="true"]::before {
    transform: translateX(20px);
    background: var(--on-accent);
}
.switch:enabled:hover {
    background: var(--muted);
}
.switch[aria-checked="true"]:enabled:hover {
    background: var(--secondary);
}
</style>
