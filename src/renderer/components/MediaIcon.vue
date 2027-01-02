<template>
    <svg style="filter: grayscale(1)" aria-hidden="true" viewBox="0 0 32 32" shape-rendering="crispEdges">
        <ellipse cx="16" cy="29" rx="12" ry="2" fill="#080b19" opacity=".6" />
        <g v-if="disk">
            <path fill="#080d21" d="M7 4h18v2h2v6h2v6h2v10H1V18h2v-6h2V6h2z" />
            <path fill="#777fab" d="M7 5h18v2h1v5h2v6h2v8H2v-8h2v-6h2V7h1z" />
            <path fill="#414975" d="M3 20h26v5H3z" />
            <path fill="#bec8ea" d="M7 5h18v3h1v5h2v5h1v2H3v-2h1v-5h2V8h1z" />
            <path fill="#f6f3ff" d="M7 5h18v1H7zM3 19h26v1H3zM6 8h1v5H6zM4 13h1v5H4z" />
            <path fill="#8794c2" d="M10 7h12v3h1v4h1v3H8v-3h1v-4h1z" />
            <path fill="#616c9d" d="M10 7h12v1H10zm1 5h10v1H11zm-4 3h1v2H7zm17 0h1v2h-1z" />
            <path fill="#d6e2ff" d="M11 9h10v2H11zm0 5h6v1h-6z" />
            <path fill="#191e40" d="M4 21h24v4H4z" />
            <path fill="#555d89" d="M5 22h12v1H5z" />
            <path fill="#45d9bd" d="M22 22h4v2h-4z" />
            <path fill="#90ffdf" d="M22 22h3v1h-3z" />
        </g>
        <g v-else>
            <path
                fill="#594690"
                d="M11 3h10v1h3v2h2v2h2v3h2v10h-1v3h-2v2h-2v2h-3v1h-2v1h-9v-1H8v-2H6v-2H4v-3H2V12h1V9h2V7h2V5h2V4h2z"
            />
            <path
                fill="#ad91f4"
                d="M11 2h10v1h3v2h2v2h2v3h1v3h1v5h-1v3h-1v2h-2v2h-2v2h-3v1H11v-1H8v-2H6v-2H4v-3H3v-2H2v-6h1V9h1V7h2V5h2V3h3z"
            />
            <path
                fill="#7ebaff"
                d="M11 2h8v4h-1v4h-1v5h-4v-4h-2V8H9V5H8V3h3zM17 16h3v2h4v2h4v3h-2v2h-2v2h-3v1h-3v-5h-1z"
            />
            <path fill="#7ce9ff" d="M11 2h4v6h1v5h-2V9h-2V6h-1zM18 17h2v2h3v2h4v2h-1v2h-2v2h-3v-4h-1v-3h-2z" />
            <path fill="#ffe0ed" d="M18 13h3v-2h3V9h4v2h1v2h-5v1h-6zM3 18h4v-1h5v2h-2v2H8v2H4v-3H3z" />
            <path fill="#fff1b3" d="M4 20h3v-1h3v2H8v2H4zM24 11h4v1h-4z" />
            <path
                fill="#ebe3ff"
                d="M11 2h10v1H11zM8 3h3v1H8zM6 5h2v1H6zM4 7h2v1H4zM3 9h1v3H3zM2 12h1v6H2zM21 3h3v1h-3zM17 20h1v5h-1zM11 12h2v-2h6v2h2v6h-2v2h-6v-2h-2z"
            />
            <path fill="#7264aa" d="M12 13h2v-2h4v2h2v4h-2v2h-4v-2h-2z" />
            <path fill="#171b35" d="M14 13h4v4h-4z" />
        </g>
    </svg>
</template>
<script setup lang="ts">
defineProps<{ disk: boolean }>();
</script>
