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
  type ScanEvent,
  type ScanRequest,
  type ScanResult,
  type ScannerCapabilities,
  type ScannerInfo,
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
  caps: ScannerCapabilities | null;
  prefs: ScanPrefs;
  selectedPage: string | null;
  progress: ScanProgress | null;
  /** Manual duplex: number of fronts waiting for the flip, or null. */
  awaitingFlip: number | null;
  setPref: <K extends keyof ScanPrefs>(key: K, value: ScanPrefs[K]) => void;
  init: () => Promise<void>;
  selectScanner: (id: string) => Promise<void>;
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

function buildRequest(p: ScanPrefs): ScanRequest {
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
      area: null,
      preview: false,
    },
    duplex,
    blank: { skipBlanks: p.skipBlanks, sensitivity: p.sensitivity },
    grouping,
  };
}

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
      const [info, session, scanners] = await Promise.all([commands.appInfo(), commands.getSession(), commands.listScanners()]);
      const firstKept = session.groups.flatMap((g) => g.pages).at(-1) ?? null;
      set({ version: info.version, softwareRendering: info.softwareRendering, session, scanners, selectedPage: firstKept });
      const { scannerId } = get().prefs;
      const pick = scanners.find((s) => s.id === scannerId) ?? scanners[0];
      if (pick) await get().selectScanner(pick.id);
      if (info.demo) void import("@/lib/demo").then((m) => m.runDemo(info.demo!));
    },

    selectScanner: async (id) => {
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

    selectPage: (id) => set({ selectedPage: id }),

    scan: async () => {
      const { prefs, progress } = get();
      if (progress || !prefs.scannerId) return;
      set({ progress: { pass: 1, passes: 1, page: 1, fraction: 0 }, awaitingFlip: null });
      try {
        report(await commands.startScan(buildRequest(prefs), channel()));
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
