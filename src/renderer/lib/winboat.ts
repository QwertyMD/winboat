import { ref, type Ref } from "vue";
import type { Metrics, VmStatus } from "../../types";
import { api } from "./api";
import { WinboatConfig } from "./config";

export class Winboat {
    private static instance: Winboat | null = null;

    isOnline: Ref<boolean> = ref(false);
    vmStatus: Ref<VmStatus> = ref("Stopped");
    vmActionLoading: Ref<boolean> = ref(false);
    lastError: Ref<string | null> = ref(null);
    lastNotice: Ref<string | null> = ref(null);
    hostRamRssMb: Ref<number> = ref(0);
    ramActualMb: Ref<number> = ref(0);
    ramCeilingMb: Ref<number> = ref(0);
    balloonActive: Ref<boolean> = ref(false);
    diskHostActualMb: Ref<number> = ref(0);
    diskVirtualCeilingMb: Ref<number> = ref(0);
    activeCpuThreads: Ref<number> = ref(0);
    sharedGpuActive: Ref<boolean> = ref(false);
    gpuDriversInstalled: Ref<boolean> = ref(false);
    gpuRestartNeeded: Ref<boolean> = ref(false);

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
        this.hostRamRssMb.value = snapshot.hostRamRssMb;
        this.ramActualMb.value = snapshot.ramActualMb;
        this.ramCeilingMb.value = snapshot.ramCeilingMb;
        this.balloonActive.value = snapshot.balloonActive;
        this.diskHostActualMb.value = snapshot.diskHostActualMb;
        this.diskVirtualCeilingMb.value = snapshot.diskVirtualCeilingMb;
        this.activeCpuThreads.value = snapshot.activeCpuThreads;
        this.sharedGpuActive.value = snapshot.sharedGpuActive;
        this.gpuDriversInstalled.value = snapshot.gpuDriversInstalled;
        this.gpuRestartNeeded.value = snapshot.gpuRestartNeeded;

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

    async openDesktop(): Promise<void> {
        this.lastError.value = null;
        try {
            await api.openWindowsDesktop();
        } catch (e) {
            this.lastError.value = String(e);
        }
    }

    async openRdp(): Promise<void> {
        this.lastError.value = null;
        try {
            await api.openWindowsRdp();
        } catch (e) {
            this.lastError.value = String(e);
        }
    }

    async openVnc(): Promise<void> {
        this.lastError.value = null;
        try {
            await api.openVmConsole();
            if (this.sharedGpuActive.value && this.isOnline.value) {
                this.lastNotice.value =
                    "VNC shows only the boot screen once Windows uses the shared GPU display. Click Desktop for the live Windows screen, or set GPU Mode to 'virtual' and restart the VM to use VNC.";
            }
        } catch (e) {
            this.lastError.value = String(e);
        }
    }

    async resetWinboat(): Promise<void> {
        await api.resetWinboat();
    }
}
