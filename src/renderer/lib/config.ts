import { reactive } from "vue";
import { MultiMonitorMode, type AppConfig } from "../../types";
import { api } from "./api";

const defaultConfig: AppConfig = {
    vm: {
        installed: false,
        installFolder: "",
        diskPath: "",
        diskFormat: "qcow2",
        windowsVersion: "11",
        windowsLanguage: "English",
        cpuCores: 4,
        ramGb: 8,
        diskSpaceGb: 64,
        username: "winboat",
        password: "",
        sharedFolderEnabled: false,
        sharedFolderPath: "",
        useVirtio: false,
        displayAdapter: "virtio",
        vncEnabled: true,
        enableTpm: true,
        windowsIsoPath: null,
        virtioIsoPath: null,
        installCompleted: false,
        extraQemuArgs: [],
    },
    gpu: {
        enabled: false,
        pciBdf: null,
        includeGroupMembers: true,
        useSupergfxctl: true,
        autoSwitchToVfio: false,
        restoreIntegratedOnStop: false,
        hideKvm: true,
        hideHypervisorBit: false,
        injectAcpiBattery: true,
        customAcpiTablePath: null,
        vbiosRomPath: null,
        disableVirtualDisplayWhenPassthrough: false,
    },
    rdp: {
        scale: 100,
        scaleDesktop: 100,
        smartcardEnabled: false,
        rdpMonitoringEnabled: false,
        multiMonitor: MultiMonitorMode.None,
        rdpArgs: [],
    },
    passedThroughDevices: [],
    customApps: [],
    advancedFeatures: false,
    disableAnimations: false,
    appsSortOrder: "name",
};

export class WinboatConfig {
    private static instance: WinboatConfig | null = null;
    config: AppConfig = reactive(structuredClone(defaultConfig));
    loaded = false;

    static getInstance(): WinboatConfig {
        WinboatConfig.instance ??= new WinboatConfig();
        return WinboatConfig.instance;
    }

    async refresh(): Promise<AppConfig> {
        const remote = await api.getConfig();
        Object.assign(this.config, remote);
        this.loaded = true;
        return this.config;
    }

    async save(): Promise<void> {
        await api.saveConfig(JSON.parse(JSON.stringify(this.config)) as AppConfig);
    }
}
