import { create } from "zustand";
import { Channel } from "@tauri-apps/api/core";
import { toast } from "sonner";
import {
  commands,
  type ColorMode,
  type DuplexMode,
  type GroupingRule,
  type InputSource,
  type PaperSize,
  type Preview,
  type SavedScanner,
  type ScanArea,
  type ScanEvent,
  type ScanRequest,
  type ScanResult,
  type ScannerCapabilities,
  type ScannerInfo,
  type ScannerStatus,
  type Session,
} from "@/lib/bindings";
import { plural } from "@/lib/utils";

export type Theme = "system" | "light" | "dark";
export type Glass = "auto" | "full" | "reduced" | "opaque";
export type GroupingKind = GroupingRule["kind"];
export type PaperKind = PaperSize["kind"];

/** Inspector choices, remembered between runs. */
export interface ScanPrefs {
  scannerId: string | null;
  source: InputSource;
  dpi: number;
  colorMode: ColorMode;
  paper: PaperKind;
  manualDuplex: boolean;
  reverseEven: boolean;
  rotateEven180: boolean;
  skipBlanks: boolean;
  sensitivity: number;
  grouping: GroupingKind;
  everyN: number;
  theme: Theme;
  glass: Glass;
}

const DEFAULT_PREFS: ScanPrefs = {
  scannerId: null,
  source: "flatbed",
  dpi: 300,
  colorMode: "color",
  paper: "auto",
  manualDuplex: false,
  reverseEven: true,
  rotateEven180: false,
  skipBlanks: true,
  sensitivity: 0.5,
  grouping: "activeGroup",
  everyN: 2,
  theme: "system",
  glass: "auto",
};

const PREFS_KEY = "scannix.prefs.v1";

function loadPrefs(): ScanPrefs {
  try {
    return { ...DEFAULT_PREFS, ...JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") };
  } catch {
    return DEFAULT_PREFS;
  }
}

export interface ScanProgress {
  /** A flatbed preview rather than a real scan. */
  preview?: boolean;
  pass: number;
  passes: number;
  page: number;
  fraction: number;
}

interface AppStore {
  version: string;
  softwareRendering: boolean;
  session: Session | null;
  scanners: ScannerInfo[];
  /** A scanner search is running. */
  discovering: boolean;
  /** Scanners added by address (can be forgotten). */
  saved: SavedScanner[];
  /** Why SANE (USB) scanning is unavailable, if it is. */
  saneNote: string | null;
  /** The latest flatbed preview (kept after closing); `version` busts the image cache. */
  preview: { info: Preview; version: number } | null;
  /** The preview is on the canvas. */
  previewOpen: boolean;
  /** Area chosen on the preview, in mm; used for flatbed scans. */
  area: ScanArea | null;
  addScannerOpen: boolean;
  caps: ScannerCapabilities | null;
  prefs: ScanPrefs;
  selectedPage: string | null;
  progress: ScanProgress | null;
  /** Manual duplex: number of fronts waiting for the flip, or null. */
  awaitingFlip: number | null;
  setPref: <K extends keyof ScanPrefs>(key: K, value: ScanPrefs[K]) => void;
  init: () => Promise<void>;
  selectScanner: (id: string) => Promise<void>;
  refreshScanners: () => Promise<void>;
  /** Resolves false when the dialog was cancelled meanwhile. */
  addScanner: (address: string, allowSelfSigned: boolean) => Promise<boolean>;
  cancelAddScanner: () => void;
  removeScanner: (id: string) => Promise<void>;
  setAddScannerOpen: (open: boolean) => void;
  pollStatus: () => Promise<void>;
  previewScan: () => Promise<void>;
  setArea: (area: ScanArea | null) => void;
  closePreview: () => void;
  showPreview: () => void;
  selectPage: (id: string | null) => void;
  scan: () => Promise<void>;
  continueDuplex: () => Promise<void>;
  discardDuplex: () => Promise<void>;
  cancel: () => void;
  edit: (fn: () => Promise<Session>) => Promise<void>;
  /** Kept pages in reading order (all groups). */
  orderedPages: () => string[];
  stepPage: (delta: number) => void;
  deletePage: (id: string) => Promise<void>;
}

/** Real scanners first, then other drivers for the same scanner, then the virtual ones. */
export function scannerRank(s: ScannerInfo) {
  return s.transport === "mock" ? 2 : s.duplicateOf ? 1 : 0;
}

function buildRequest(p: ScanPrefs, area: ScanArea | null): ScanRequest {
  const duplex: DuplexMode =
    p.source === "adfDuplex"
      ? { kind: "hardware" }
      : p.manualDuplex && p.source === "adf"
        ? { kind: "manual", reverseEven: p.reverseEven, rotateEven180: p.rotateEven180 }
        : { kind: "off" };
  const grouping: GroupingRule =
    p.grouping === "everyNPages" ? { kind: "everyNPages", n: Math.max(1, p.everyN) } : ({ kind: p.grouping } as GroupingRule);
  return {
    scannerId: p.scannerId!,
    settings: {
      source: p.source,
      dpi: p.dpi,
      colorMode: p.colorMode,
      paper: { kind: p.paper } as PaperSize,
      area: p.source === "flatbed" ? area : null,
      preview: false,
    },
    duplex,
    blank: { skipBlanks: p.skipBlanks, sensitivity: p.sensitivity },
    grouping,
  };
}

/** Bumped on every add and on cancel, so a late answer to a cancelled add is ignored. */
let addAttempt = 0;

export const useApp = create<AppStore>((set, get) => {
  /** Channel that applies scan events to the store. */
  const channel = () => {
    const ch = new Channel<ScanEvent>();
    ch.onmessage = (e) => {
      switch (e.event) {
        case "passStarted":
          set({ progress: { pass: e.pass, passes: e.passes, page: 1, fraction: 0 } });
          break;
        case "pageProgress":
          set((s) => ({ progress: s.progress && { ...s.progress, page: e.page, fraction: e.fraction ?? 0 } }));
          break;
        case "sessionChanged": {
          const prev = get().session;
          const newest = e.session.pages.at(-1);
          const isNewKept = newest && !e.session.skippedBlanks.includes(newest.id) && !prev?.pages.some((p) => p.id === newest.id);
          set({ session: e.session, ...(isNewKept ? { selectedPage: newest.id } : {}) });
          break;
        }
        default:
          break;
      }
    };
    return ch;
  };

  const report = (r: ScanResult) => {
    set({ progress: null });
    if (r.kind === "awaitingFlip") {
      set({ awaitingFlip: r.fronts });
    } else if (r.kind === "completed") {
      set({ awaitingFlip: null });
      const extra = r.skipped ? ` · ${plural(r.skipped, "blank page")} set aside` : "";
      toast.success(`${plural(r.kept, "page")} scanned${extra}`);
    } else {
      toast("Scan cancelled", { description: "Pages scanned before you stopped are kept." });
    }
  };

  const fail = (e: unknown) => {
    set({ progress: null });
    toast.error("The scan stopped", { description: String(e) });
  };

  return {
    version: "",
    softwareRendering: false,
    session: null,
    scanners: [],
    discovering: false,
    saved: [],
    saneNote: null,
    preview: null,
    previewOpen: false,
    area: null,
    addScannerOpen: false,
    caps: null,
    prefs: loadPrefs(),
    selectedPage: null,
    progress: null,
    awaitingFlip: null,

    setPref: (key, value) => {
      const prefs = { ...get().prefs, [key]: value };
      localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
      set({ prefs });
    },

    init: async () => {
      const [info, session] = await Promise.all([commands.appInfo(), commands.getSession()]);
      const firstKept = session.groups.flatMap((g) => g.pages).at(-1) ?? null;
      set({ version: info.version, softwareRendering: info.softwareRendering, saneNote: info.saneNote, session, selectedPage: firstKept });
      // The session shows at once; the network search takes a moment.
      await get().refreshScanners();
      if (info.demo) void import("@/lib/demo").then((m) => m.runDemo(info.demo!));
    },

    refreshScanners: async () => {
      if (get().discovering) return;
      set({ discovering: true });
      try {
        const [found, saved] = await Promise.all([commands.listScanners(), commands.savedScanners()]);
        const scanners = [...found].sort((a, b) => scannerRank(a) - scannerRank(b));
        set({ scanners, saved });
        const { scannerId } = get().prefs;
        const current = scanners.find((s) => s.id === scannerId);
        // Keep the chosen scanner; otherwise prefer a real one over the virtual ones.
        const pick = current ?? scanners[0];
        if (pick && (pick.id !== scannerId || !get().caps)) await get().selectScanner(pick.id);
      } finally {
        set({ discovering: false });
      }
    },

    addScanner: async (address, allowSelfSigned) => {
      const attempt = ++addAttempt;
      // Errors go back to the dialog, which shows them inline.
      const info = await commands.addScanner(address, allowSelfSigned);
      if (attempt !== addAttempt) {
        // Cancelled while looking: don't keep a scanner the user walked away from.
        if (!get().saved.some((s) => s.id === info.id)) await commands.removeScanner(info.id);
        return false;
      }
      set({ addScannerOpen: false });
      const [found, saved] = await Promise.all([commands.listScanners(), commands.savedScanners()]);
      set({ scanners: [...found].sort((a, b) => scannerRank(a) - scannerRank(b)), saved });
      await get().selectScanner(info.id);
      toast.success(`${info.name} added`);
      return true;
    },

    cancelAddScanner: () => {
      addAttempt++;
      set({ addScannerOpen: false });
    },

    removeScanner: async (id) => {
      const record = get().saved.find((s) => s.id === id);
      const name = get().scanners.find((s) => s.id === id)?.name ?? record?.name ?? "Scanner";
      const wasCurrent = get().prefs.scannerId === id;
      await commands.removeScanner(id);
      if (wasCurrent) set({ caps: null });
      set({ scanners: get().scanners.filter((s) => s.id !== id), saved: get().saved.filter((x) => x.id !== id) });
      const next = wasCurrent ? get().scanners[0] : undefined;
      if (next) await get().selectScanner(next.id);
      toast(`${name} forgotten`, {
        description: next ? `Now using ${next.name}.` : undefined,
        action: record
          ? { label: "Undo", onClick: () => void get().addScanner(record.baseUrl, record.acceptInvalidCerts).catch((e) => toast.error(String(e))) }
          : undefined,
      });
    },

    setAddScannerOpen: (open) => set({ addScannerOpen: open }),

    pollStatus: async () => {
      const { prefs, progress, scanners } = get();
      if (progress || !prefs.scannerId) return;
      const s = scanners.find((x) => x.id === prefs.scannerId);
      if (!s || s.transport === "mock") return;
      let status: ScannerStatus;
      try {
        status = await commands.scannerStatus(s.id);
      } catch {
        status = "offline";
      }
      if (status !== s.status) set({ scanners: get().scanners.map((x) => (x.id === s.id ? { ...x, status } : x)) });
    },

    previewScan: async () => {
      const { prefs, progress, caps } = get();
      if (progress || !prefs.scannerId || !caps?.sources.some((s) => s.source === "flatbed")) return;
      set({ progress: { preview: true, pass: 1, passes: 1, page: 1, fraction: 0 } });
      try {
        const info = await commands.previewScan(prefs.scannerId, buildRequest(prefs, null).settings, channel());
        set({ progress: null });
        if (info) {
          if (prefs.source !== "flatbed") get().setPref("source", "flatbed");
          set({ preview: { info, version: Date.now() }, previewOpen: true, selectedPage: null });
        }
      } catch (e) {
        set({ progress: null });
        toast.error("The preview stopped", { description: String(e) });
      }
    },

    setArea: (area) => set({ area }),

    closePreview: () => set({ previewOpen: false }),

    showPreview: () => {
      if (get().preview) set({ previewOpen: true, selectedPage: null });
    },

    selectScanner: async (id) => {
      if (id !== get().prefs.scannerId) {
        if (get().area) toast("Scan area cleared", { description: "The area belonged to the previous scanner's preview." });
        set({ preview: null, previewOpen: false, area: null });
      }
      get().setPref("scannerId", id);
      try {
        const caps = await commands.scannerCapabilities(id);
        set({ caps });
        // Keep choices valid for this scanner.
        const { prefs, setPref } = get();
        const src = caps.sources.find((s) => s.source === prefs.source) ?? caps.sources[0];
        if (src.source !== prefs.source) setPref("source", src.source);
        if (!src.resolutions.includes(prefs.dpi)) {
          setPref("dpi", src.resolutions.reduce((a, b) => (Math.abs(b - 300) < Math.abs(a - 300) ? b : a)));
        }
      } catch (e) {
        set({ caps: null });
        toast.error("Couldn't read the scanner's abilities", { description: String(e) });
      }
    },

    selectPage: (id) => set(id ? { selectedPage: id, previewOpen: false } : { selectedPage: id }),

    scan: async () => {
      const { prefs, progress } = get();
      if (progress || !prefs.scannerId) return;
      set({ progress: { pass: 1, passes: 1, page: 1, fraction: 0 }, awaitingFlip: null });
      try {
        report(await commands.startScan(buildRequest(prefs, get().area), channel()));
      } catch (e) {
        fail(e);
      }
    },

    continueDuplex: async () => {
      const { prefs, awaitingFlip: fronts } = get();
      set({ awaitingFlip: null, progress: { pass: 2, passes: 2, page: 1, fraction: 0 } });
      try {
        const r = await commands.continueManualDuplex(prefs.reverseEven, prefs.rotateEven180, channel());
        report(r);
        // The fronts are kept on a stopped second pass: offer the flip step again.
        if (r.kind === "cancelled") set({ awaitingFlip: fronts });
      } catch (e) {
        fail(e);
        set({ awaitingFlip: fronts });
      }
    },

    discardDuplex: async () => {
      set({ awaitingFlip: null });
      await commands.discardManualDuplex();
      toast("Two-sided scan discarded");
    },

    cancel: () => {
      void commands.cancelScan();
    },

    orderedPages: () => get().session?.groups.flatMap((g) => g.pages) ?? [],

    stepPage: (delta) => {
      const ids = get().orderedPages();
      if (!ids.length) return;
      const i = ids.indexOf(get().selectedPage ?? "");
      set({ selectedPage: ids[Math.min(ids.length - 1, Math.max(0, i < 0 ? 0 : i + delta))] });
    },

    deletePage: async (id) => {
      const ids = get().orderedPages();
      const i = ids.indexOf(id);
      const next = ids[i + 1] ?? ids[i - 1] ?? null;
      await get().edit(() => commands.deletePage(id));
      if (get().selectedPage === id) set({ selectedPage: next });
    },

    edit: async (fn) => {
      try {
        set({ session: await fn() });
      } catch (e) {
        toast.error(String(e));
      }
    },
  };
});
