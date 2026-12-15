export type DisplayAdapter = "virtio" | "std" | "none";

export enum MultiMonitorMode {
    None = "None",
    MultiMon = "MultiMon",
    Span = "Span",
}

export type VmStatus = "Stopped" | "Starting" | "Running" | "Paused" | "Error";

export type RdpArg = {
    original?: string;
    newArg: string;
    isReplacement: boolean;
};

export type UsbPassthroughConfig = {
    vendorId: number;
    productId: number;
    manufacturer: string | null;
    product: string | null;
};

export type HostUsbDevice = {
    vendorId: number;
    productId: number;
    vendorIdHex: string;
    productIdHex: string;
    busNumber: number;
    deviceAddress: number;
    manufacturer: string | null;
    product: string | null;
    isMtp: boolean;
    displayName: string;
};

export type WinApp = {
    id?: string;
    Name: string;
    Path: string;
    Args: string;
    Icon: string;
    Source: string;
    Usage?: number;
};

export type VmConfig = {
    installed: boolean;
    installFolder: string;
    diskPath: string;
    diskFormat: string;
    windowsVersion: string;
    windowsLanguage: string;
    cpuCores: number;
    ramGb: number;
    diskSpaceGb: number;
    username: string;
    password: string;
    sharedFolderEnabled: boolean;
    sharedFolderPath: string;
    useVirtio: boolean;
    displayAdapter: DisplayAdapter;
    vncEnabled: boolean;
    enableTpm: boolean;
    windowsIsoPath?: string | null;
    virtioIsoPath?: string | null;
    installCompleted: boolean;
    extraQemuArgs: string[];
};

export type GpuConfig = {
    enabled: boolean;
    pciBdf?: string | null;
    includeGroupMembers: boolean;
    useSupergfxctl: boolean;
    autoSwitchToVfio: boolean;
    restoreIntegratedOnStop: boolean;
    hideKvm: boolean;
    hideHypervisorBit: boolean;
    injectAcpiBattery: boolean;
    customAcpiTablePath?: string | null;
    vbiosRomPath?: string | null;
    disableVirtualDisplayWhenPassthrough: boolean;
};

export type RdpConfig = {
    scale: number;
    scaleDesktop: number;
    smartcardEnabled: boolean;
    rdpMonitoringEnabled: boolean;
    multiMonitor: MultiMonitorMode;
    rdpArgs: RdpArg[];
};

export type AppConfig = {
    vm: VmConfig;
    gpu: GpuConfig;
    rdp: RdpConfig;
    passedThroughDevices: UsbPassthroughConfig[];
    customApps: WinApp[];
    advancedFeatures: boolean;
    disableAnimations: boolean;
    appsSortOrder: string;
};

export type HostSpecs = {
    cpuCores: number;
    ramGb: number;
    availableRamGb: number;
    kvmEnabled: boolean;
    qemuInstalled: boolean;
    qemuVersion: string | null;
    qemuImgInstalled: boolean;
    ovmfCodePath: string | null;
    ovmfVarsPath: string | null;
    swtpmInstalled: boolean;
    smbdInstalled: boolean;
    freeRdp3Installed: boolean;
    freeRdpCommand: string | null;
    supergfxctlInstalled: boolean;
    virtioIsoPath: string | null;
};

export type MemoryInfo = {
    totalGb: number;
    availableGb: number;
};

export type DiskSpaceInfo = {
    freeGb: number;
    totalGb: number;
};

export type Metrics = {
    cpu: {
        usage: number;
        frequency: number;
    };
    ram: {
        used: number;
        total: number;
        percentage: number;
    };
    disk: {
        used: number;
        total: number;
        percentage: number;
    };
};

export type VmStateSnapshot = {
    status: VmStatus | null;
    isOnline: boolean;
    rdpConnected: boolean;
    metrics: Metrics;
    isUpdatingGuestServer: boolean;
};

export type PciFunction = {
    bdf: string;
    pciClass: string;
    vendorId: string;
    deviceId: string;
    subsystemVendor: string;
    subsystemDevice: string;
    driver: string | null;
    iommuGroup: number;
    name: string;
    isVga: boolean;
    isAudio: boolean;
};

export type GpuDevice = {
    primary: PciFunction;
    vendor: "nvidia" | "intel" | "amd" | "other";
    name: string;
    iommuGroup: number;
    isolated: boolean;
    isBootVga: boolean;
    isMobileNvidia: boolean;
    groupMembers: PciFunction[];
    groupBlockers: string[];
};

export type GpuTopology = {
    iommuEnabled: boolean;
    iommuGroupCount: number;
    isLaptopChassis: boolean;
    gpus: GpuDevice[];
};

export type SupergfxConfigAudit = {
    exists: boolean;
    vfioEnable: boolean;
    vfioSave: boolean;
    hotplugType: string | null;
    alwaysReboot: boolean;
    warnings: string[];
};

export type SupergfxStatus = {
    installed: boolean;
    daemonRunning: boolean;
    currentMode: string | { Unknown: string };
    supportedModes: Array<string | { Unknown: string }>;
    pendingMode: string | { Unknown: string } | null;
    pendingAction: string | null;
    powerStatus: string | null;
    logoutRequired: boolean;
    configAudit: SupergfxConfigAudit;
    error: string | null;
};

export type SwitchModeResult = {
    ok: boolean;
    outcome: string;
    message: string;
    logoutRequired: boolean;
    rebootRequired: boolean;
};

export type VfioReadiness = {
    vfioControlExists: boolean;
    groupDevicePath: string;
    groupDeviceExists: boolean;
    groupDeviceAccessible: boolean;
    allGroupMembersBoundToVfio: boolean;
    memlockLimitBytes: number | null;
    memlockSufficient: boolean;
    issues: string[];
    setupCommands: string[];
};

export type GpuOverview = {
    topology: GpuTopology;
    selectedGpu: GpuDevice | null;
    supergfx: SupergfxStatus;
    vfio: VfioReadiness | null;
    recommendedSupergfxdConf: string;
};

export type InstallConfiguration = {
    windowsVersion: string;
    windowsLanguage: string;
    cpuCores: number;
    ramGb: number;
    installFolder: string;
    diskSpaceGb: number;
    username: string;
    password: string;
    windowsIsoPath?: string | null;
    virtioIsoPath?: string | null;
    existingDiskPath?: string | null;
    sharedFolderPath?: string | null;
};

export type InstallProgressEvent = {
    state: string;
    message: string;
};
