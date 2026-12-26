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
        dynamicCpu: true,
        cpuPriority: "balanced",
        cpuCores: 4,
        dynamicMemory: true,
        ramMinGb: 2,
        ramGb: 8,
        dynamicStorage: true,
        diskSpaceGb: 256,
        diskBus: "auto",
        autoGrowDisk: true,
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
        mode: "shared",
        hostGpuUuid: null,
        hybridMode: false,
        vramReserveMib: 0,
        hostWindowMib: 0,
        driverInstalled: false,
        displayDriverInstalled: false,
        vendorIdentityStaged: false,
        attachDriversIso: true,
    },
    rdp: {
        scale: 100,
        smartcardEnabled: false,
        rdpMonitoringEnabled: false,
        multiMonitor: MultiMonitorMode.None,
        rdpArgs: [],
    },
    passedThroughDevices: [],
    advancedFeatures: false,
    disableAnimations: false,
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
