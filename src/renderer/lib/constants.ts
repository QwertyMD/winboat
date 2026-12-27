export const WINDOWS_VERSIONS: Record<string, string> = {
    "11": "Windows 11 Pro",
    "11l": "Windows 11 LTSC 2024",
    "11e": "Windows 11 Enterprise",
    "10": "Windows 10 Pro",
    "10l": "Windows 10 LTSC 2021",
    "10e": "Windows 10 Enterprise",
    custom: "Custom Windows",
};

export type WindowsVersionKey = keyof typeof WINDOWS_VERSIONS;

export const MIN_HOST_RAM_GB = 4;
export const MIN_VM_RAM_GB = 4;
/** Kept for Linux. The backend holds the shared GPU VM to the same limits. */
export const HOST_RESERVED_RAM_GB = 4;
