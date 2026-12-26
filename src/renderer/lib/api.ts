import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as dialogOpen } from "@tauri-apps/plugin-dialog";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import type {
    AppConfig,
    CpuPriority,
    DiskSpaceInfo,
    GpuOverview,
    GpuRuntimeProgressEvent,
    HostSpecs,
    HostUsbDevice,
    InstallConfiguration,
    InstallProgressEvent,
    MemoryInfo,
    SharedGpuRuntime,
    VmStateSnapshot,
} from "../../types";

export const api = {
    getHostUsername: () => invoke<string>("get_host_username"),
    getHostSpecs: () => invoke<HostSpecs>("get_host_specs_cmd"),
    getMemoryInfo: () => invoke<MemoryInfo>("get_memory_info_cmd"),
    getDiskSpace: (path: string) => invoke<DiskSpaceInfo>("get_disk_space_cmd", { path }),
    checkPathWritable: (path: string) => invoke<boolean>("check_path_writable_cmd", { path }),
    getLogPaths: () => invoke<[string, string]>("get_log_paths"),
    isInstalled: () => invoke<boolean>("is_installed_cmd"),
    getConfig: () => invoke<AppConfig>("get_config_cmd"),
    saveConfig: (newConfig: AppConfig) => invoke<void>("save_config_cmd", { newConfig }),
    startInstall: (installConfig: InstallConfiguration) => invoke<void>("start_install_cmd", { installConfig }),

    getVmState: () => invoke<VmStateSnapshot>("get_vm_state_cmd"),
    startVm: () => invoke<string>("start_vm_cmd"),
    stopVm: (force = false) => invoke<string>("stop_vm_cmd", { force }),
    restartVm: () => invoke<string>("restart_vm_cmd"),
    pauseVm: () => invoke<void>("pause_vm_cmd"),
    unpauseVm: () => invoke<void>("unpause_vm_cmd"),
    openWindowsDesktop: () => invoke<void>("open_windows_desktop_cmd"),
    openWindowsRdp: () => invoke<void>("open_windows_rdp_cmd"),
    openVmConsole: () => invoke<void>("open_vm_console_cmd"),
    resetWinboat: () => invoke<void>("reset_winboat_cmd"),

    getGpuOverview: () => invoke<GpuOverview>("get_gpu_overview_cmd"),
    installSharedGpuRuntime: () => invoke<SharedGpuRuntime>("install_shared_gpu_runtime_cmd"),
    buildGuestDriversIso: () => invoke<string>("build_guest_drivers_iso_cmd"),

    setCpuPriority: (priority: CpuPriority) => invoke<void>("set_cpu_priority_cmd", { priority }),
    reclaimDiskSpace: () => invoke<string>("reclaim_disk_space_cmd"),
    expandDiskCeiling: (addGb: number) => invoke<number>("expand_disk_ceiling_cmd", { addGb }),

    listUsbDevices: () => invoke<HostUsbDevice[]>("list_usb_devices_cmd"),
    addUsbPassthrough: (device: HostUsbDevice) => invoke<void>("add_usb_passthrough_cmd", { device }),
    removeUsbPassthrough: (vendorId: number, productId: number) =>
        invoke<void>("remove_usb_passthrough_cmd", { vendorId, productId }),

    onVmStateUpdated: (cb: (snapshot: VmStateSnapshot) => void): Promise<UnlistenFn> =>
        listen<VmStateSnapshot>("vm-state-updated", event => cb(event.payload)),
    onInstallProgress: (cb: (progress: InstallProgressEvent) => void): Promise<UnlistenFn> =>
        listen<InstallProgressEvent>("install-progress", event => cb(event.payload)),
    onGpuRuntimeProgress: (cb: (progress: GpuRuntimeProgressEvent) => void): Promise<UnlistenFn> =>
        listen<GpuRuntimeProgressEvent>("gpu-runtime-progress", event => cb(event.payload)),

    pickDirectory: async (title: string, defaultPath?: string): Promise<string | null> => {
        const res = await dialogOpen({ title, directory: true, multiple: false, defaultPath });
        return typeof res === "string" ? res : null;
    },
    pickFile: async (
        title: string,
        filters?: Array<{ name: string; extensions: string[] }>,
    ): Promise<string | null> => {
        const res = await dialogOpen({ title, directory: false, multiple: false, filters });
        return typeof res === "string" ? res : null;
    },
    openExternalUrl: (url: string) => openUrl(url),
    openLocalPath: (path: string) => openPath(path),
};
