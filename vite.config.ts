import path from "path";
import vuePlugin from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
import * as packageJson from "./package.json";

export default defineConfig({
    clearScreen: false,
    root: path.join(__dirname, "src", "renderer"),
    publicDir: "public",
    server: {
        port: 1420,
        strictPort: true,
    },
    define: {
        "import.meta.env.VITE_APP_VERSION": JSON.stringify(packageJson.version),
    },
    build: {
        outDir: path.join(__dirname, "dist"),
        emptyOutDir: true,
        chunkSizeWarningLimit: NaN,
        target: "es2022",
    },
    plugins: [
        vuePlugin({
            template: {
                compilerOptions: {
                    isCustomElement: tag => tag.startsWith("x-"),
                },
            },
        }),
    ],
});
