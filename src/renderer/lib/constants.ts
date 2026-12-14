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
export const MIN_VM_RAM_GB = 2;
export const RECOMMENDED_VM_RAM_GB = 4;
export const MIN_DISK_GB = 32;

export const WINDOWS_LANGUAGES: Record<string, string> = {
    "🇬🇧 English": "English",
    "🇩🇪 German": "German",
    "🇫🇷 French": "French",
    "🇪🇸 Spanish": "Spanish",
    "🇮🇹 Italian": "Italian",
    "🇵🇹 Portuguese": "Portuguese",
    "🇵🇱 Polish": "Polish",
    "🇷🇺 Russian": "Russian",
    "🇯🇵 Japanese": "Japanese",
    "🇰🇷 Korean": "Korean",
    "🇨🇳 Chinese": "Chinese",
    "🇹🇷 Turkish": "Turkish",
    "🇺🇦 Ukrainian": "Ukrainian",
};

export const HOST_VNC_PORT = 5900;
export const HOST_API_PORT = 47271;
export const HOST_RDP_PORT = 47273;
export const HOST_UPDATE_PORT = 47274;
