export type DisplayAdapter = "virtio" | "std" | "none";
export type CpuPriority = "low" | "balanced" | "high";
export type DiskBus = "auto" | "nvme" | "virtioblk" | "ahci";
export type GpuMode = "shared" | "virtual";
export type GpuVendor = "nvidia" | "amd" | "intel" | "other";
export type GpuDeviceType = "discrete" | "integrated" | "other";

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

export type VmConfig = {
    installed: boolean;
    installFolder: string;
    diskPath: string;
    diskFormat: string;
    windowsVersion: string;
    windowsLanguage: string;
    dynamicCpu: boolean;
    cpuPriority: CpuPriority;
    cpuCores: number;
    dynamicMemory: boolean;
    ramMinGb: number;
    ramGb: number;
    dynamicStorage: boolean;
    diskSpaceGb: number;
    diskBus: DiskBus;
    autoGrowDisk: boolean;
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
    mode: GpuMode;
    hostGpuUuid?: string | null;
    hybridMode: boolean;
    vramReserveMib: number;
    hostWindowMib: number;
    driverInstalled: boolean;
    displayDriverInstalled: boolean;
    vendorIdentityStaged: boolean;
    attachDriversIso: boolean;
};

export type RdpConfig = {
    scale: number;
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
    advancedFeatures: boolean;
    disableAnimations: boolean;
};

export type HostSpecs = {
    cpuCores: number;
    logicalCpus: number;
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
    vulkaninfoInstalled: boolean;
    systemdScopeAvailable: boolean;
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
    hostRamRssMb: number;
    ramActualMb: number;
    ramCeilingMb: number;
    balloonActive: boolean;
    diskHostActualMb: number;
    diskVirtualCeilingMb: number;
    activeCpuThreads: number;
    sharedGpuActive: boolean;
};

export type HostGpu = {
    name: string;
    vendor: GpuVendor;
    vendorIdHex: string;
    deviceIdHex: string;
    deviceType: GpuDeviceType;
    vulkanUuid: string | null;
    driverName: string | null;
    driverInfo: string | null;
    vramMib: number;
    pciBdf: string | null;
};

export type SharedGpuRuntime = {
    installed: boolean;
    source: string | null;
    version: string | null;
    backend: string;
    qemuBinary: string | null;
    qemuDataDir: string | null;
    daemonBinary: string | null;
    screenBinary?: string | null;
    checkBinary: string | null;
    displayDriverDir: string | null;
    guestScriptsDir: string | null;
    nvidiaDriverReady: boolean;
    nvidiaDriverVersion: string | null;
    missingItems: string[];
};

export type GpuOverview = {
    gpus: HostGpu[];
    selectedGpu: HostGpu | null;
    runtime: SharedGpuRuntime;
    resolvedVramReserveMib: number;
    resolvedHostWindowMib: number;
    physAddressBits: number;
    driversIsoReady: boolean;
};

export type GpuRuntimeProgressEvent = {
    stage: string;
    message: string;
};

export type InstallConfiguration = {
    windowsVersion: string;
    windowsLanguage: string;
    dynamicCpu: boolean;
    cpuCores: number;
    dynamicMemory: boolean;
    ramGb: number;
    dynamicStorage: boolean;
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
