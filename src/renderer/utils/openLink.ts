import { api } from "../lib/api";

export function openLink(link: string) {
    if (link.startsWith("http")) {
        void api.openExternalUrl(link);
    } else {
        void api.openLocalPath(link);
    }
}

export function openAnchorLink(e: MouseEvent) {
    e.preventDefault();
    const target = e.currentTarget as HTMLAnchorElement | null;
    const href = target?.getAttribute("href");
    if (href) {
        openLink(href);
    }
}

export async function openQemuLogFile() {
    const [, qemuLog] = await api.getLogPaths();
    await api.openLocalPath(qemuLog);
}
