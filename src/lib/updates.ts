/**
 * In-app updates through the Tauri updater (signed releases on GitHub). An AppImage replaces
 * itself; installed packages (deb / rpm / Arch / Flatpak) only get a link to the download page,
 * because the system's package manager owns them.
 */
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands } from "@/lib/bindings";

export const RELEASES_URL = "https://github.com/Shani2480/scannix/releases/latest";

let pending: Update | null = null;

export interface FoundUpdate {
  version: string;
  notes?: string;
  date?: string;
}

/** Ask the release server for a newer version. `null` = up to date. */
export async function checkUpdate(): Promise<FoundUpdate | null> {
  try {
    pending = await check({ timeout: 15000 });
  } catch (e) {
    const s = String(e);
    // No release published yet (or offline): say it plainly.
    if (/404|Not Found|valid release JSON/i.test(s)) throw new Error("No published release was found yet.");
    if (/network|dns|connect|timed out/i.test(s)) throw new Error("Couldn't reach the release server. Check your internet connection.");
    throw e;
  }
  if (!pending) return null;
  return { version: pending.version, notes: pending.body ?? undefined, date: pending.date?.slice(0, 10) };
}

export async function canSelfUpdate() {
  return (await commands.updateSupport()).selfUpdate;
}

/** Download, install and restart (AppImage), or open the download page (packages). */
export async function installUpdate(onProgress: (fraction: number | undefined) => void) {
  if (!(await canSelfUpdate())) {
    await openUrl(RELEASES_URL);
    return;
  }
  if (!pending) throw new Error("Check for updates first.");
  let total = 0;
  let got = 0;
  await pending.downloadAndInstall((e) => {
    if (e.event === "Started") total = e.data.contentLength ?? 0;
    else if (e.event === "Progress") {
      got += e.data.chunkLength;
      onProgress(total ? got / total : undefined);
    }
  });
  await relaunch();
}

export function openReleasePage() {
  return openUrl(RELEASES_URL);
}
