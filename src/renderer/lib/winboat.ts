import { ref, type Ref } from "vue";
import type { Metrics, VmStatus, WinApp } from "../../types";
import { AppIcons } from "../data/appicons";
import { InternalApps } from "../data/internalapps";
import { api } from "./api";
import { WinboatConfig } from "./config";

export const presetApps: WinApp[] = [
    {
        Name: "⚙️ Windows Desktop",
        Icon: AppIcons[InternalApps.WINDOWS_DESKTOP],
        Source: "internal",
        Path: InternalApps.WINDOWS_DESKTOP,
        Args: "",
        Usage: 0,
    },
    {
        Name: "⚙️ Windows Explorer",
        Icon: AppIcons[InternalApps.WINDOWS_EXPLORER],
        Source: "internal",
        Path: "%windir%\\explorer.exe",
        Args: "",
        Usage: 0,
    },
    {
        Name: "⚙️ Windows Settings",
        Icon: AppIcons[InternalApps.WINDOWS_SETTINGS],
        Source: "internal",
        Path: "%windir%\\explorer.exe",
        Args: "ms-settings:",
        Usage: 0,
    },
    {
        Name: "🖥️ VM Console (VNC)",
        Icon: AppIcons[InternalApps.NOVNC_BROWSER],
        Source: "internal",
        Path: "VM_CONSOLE_VNC",
        Args: "",
        Usage: 0,
    },
];

export class Winboat {
    private static instance: Winboat | null = null;

    isOnline: Ref<boolean> = ref(false);
    isUpdatingGuestServer: Ref<boolean> = ref(false);
    vmStatus: Ref<VmStatus> = ref("Stopped");
    vmActionLoading: Ref<boolean> = ref(false);
    lastError: Ref<string | null> = ref(null);
    lastNotice: Ref<string | null> = ref(null);
    rdpConnected: Ref<boolean> = ref(false);
    metrics: Ref<Metrics> = ref<Metrics>({
        cpu: { usage: 0, frequency: 0 },
        ram: { used: 0, total: 0, percentage: 0 },
        disk: { used: 0, total: 0, percentage: 0 },
    });

    #initialized = false;

    static getInstance(): Winboat {
        Winboat.instance ??= new Winboat();
        return Winboat.instance;
    }

    async init(): Promise<void> {
        if (this.#initialized) return;
        this.#initialized = true;

        await WinboatConfig.getInstance().refresh();
        const initial = await api.getVmState();
        this.#applySnapshot(initial);

        await api.onVmStateUpdated(snapshot => {
            this.#applySnapshot(snapshot);
        });
    }

    #applySnapshot(snapshot: Awaited<ReturnType<typeof api.getVmState>>) {
        this.vmStatus.value = snapshot.status ?? "Stopped";
        this.isOnline.value = snapshot.isOnline;
        this.rdpConnected.value = snapshot.rdpConnected;
        this.isUpdatingGuestServer.value = snapshot.isUpdatingGuestServer;

        const cur = this.metrics.value;
        const next = snapshot.metrics;
        if (
            cur.cpu.usage !== next.cpu.usage ||
            cur.cpu.frequency !== next.cpu.frequency ||
            cur.ram.used !== next.ram.used ||
            cur.ram.total !== next.ram.total ||
            cur.ram.percentage !== next.ram.percentage ||
            cur.disk.used !== next.disk.used ||
            cur.disk.total !== next.disk.total ||
            cur.disk.percentage !== next.disk.percentage
        ) {
            this.metrics.value = next;
        }
    }

    async startVm(): Promise<void> {
        this.vmActionLoading.value = true;
        this.lastError.value = null;
        try {
            const msg = await api.startVm();
            this.lastNotice.value = msg;
        } catch (e) {
            this.lastError.value = String(e);
            this.vmStatus.value = "Error";
            throw e;
        } finally {
            this.vmActionLoading.value = false;
        }
    }

    async stopVm(force = false): Promise<void> {
        this.vmActionLoading.value = true;
        this.lastError.value = null;
        try {
            const msg = await api.stopVm(force);
            this.lastNotice.value = msg;
        } catch (e) {
            this.lastError.value = String(e);
            throw e;
        } finally {
            this.vmActionLoading.value = false;
        }
    }

    async restartVm(): Promise<void> {
        this.vmActionLoading.value = true;
        this.lastError.value = null;
        try {
            const msg = await api.restartVm();
            this.lastNotice.value = msg;
        } catch (e) {
            this.lastError.value = String(e);
            throw e;
        } finally {
            this.vmActionLoading.value = false;
        }
    }

    async pauseVm(): Promise<void> {
        this.vmActionLoading.value = true;
        try {
            await api.pauseVm();
        } finally {
            this.vmActionLoading.value = false;
        }
    }

    async unpauseVm(): Promise<void> {
        this.vmActionLoading.value = true;
        try {
            await api.unpauseVm();
        } finally {
            this.vmActionLoading.value = false;
        }
    }

    async getApps(): Promise<WinApp[]> {
        return api.getApps(presetApps);
    }

    async launchApp(app: WinApp): Promise<void> {
        await api.launchApp(app);
    }

    async addCustomApp(app: WinApp): Promise<void> {
        await api.addCustomApp(app);
        await WinboatConfig.getInstance().refresh();
    }

    async updateCustomApp(oldName: string, updated: WinApp): Promise<void> {
        await api.updateCustomApp(oldName, updated);
        await WinboatConfig.getInstance().refresh();
    }

    async removeCustomApp(app: WinApp): Promise<void> {
        await api.removeCustomApp(app.Name);
        await WinboatConfig.getInstance().refresh();
    }

    async resetWinboat(): Promise<void> {
        await api.resetWinboat();
    }
}
