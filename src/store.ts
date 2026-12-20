import { create } from "zustand";
import { Channel } from "@tauri-apps/api/core";
import { toast } from "sonner";
import {
  commands,
  type AppSettings,
  type ColorMode,
  type DetectedRegion,
  type DuplexMode,
  type EditResult,
  type ExportEvent,
  type ExportOptions,
  type ExportSummary,
  type FailReason,
  type GroupingRule,
  type HistoryState,
  type OcrSupport,
  type Redaction,
  type ButtonSupport,
  type AiStatus,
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
  type WorkflowPreset,
  MaskStroke,
} from "@/lib/bindings";
import { newerThan, plural } from "@/lib/utils";
import { cropFromShown, fullEdits, toPageEdits, type Edits, type Rect } from "@/lib/edits";

export type Theme = "system" | "light" | "dark";
export type Glass = "auto" | "full" | "reduced" | "opaque";
export type GroupingKind = GroupingRule["kind"];
export type PaperKind = PaperSize["kind"];
export type SettingsSection = "appearance" | "scanning" | "scanners" | "hints" | "updates";
export type InspectorTab = "scan" | "page";
/** The scanner-button listener is registered once (init can run twice in development). */
let buttonListener = false;
let aiListener = false;

export type PageTool = "straighten" | "detect" | "split" | "ocr" | "orient" | "redact-find";

/** The Tesseract language to use: the chosen one if installed, else English, else the first. */
export function ocrLang(ocr: OcrSupport | null | undefined, chosen: string | null): string | null {
  if (!ocr) return null;
  return chosen && ocr.languages.includes(chosen) ? chosen : (ocr.languages.find((l) => l === "eng") ?? ocr.languages[0] ?? null);
}

/** Inspector and appearance choices, saved in settings.json (`prefs`). */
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
  /** The Quality card shows its controls rather than a one-line summary. */
  qualityOpen: boolean;
  /** Straighten feeder pages and crop the background as they arrive. */
  autoStraighten: boolean;
  /** After a flatbed scan, look for separate items on the glass. */
  findItems: boolean;
  /** Clean feeder pages, and documents and receipts cut from the glass, as documents. */
  cleanOnScan: boolean;
  /** Revive the colour of photos cut from the glass. */
  reviveOnScan: boolean;
  /** Set feeder pages that repeat an earlier page of the scan aside. */
  skipDuplicates: boolean;
  /** Split items into a group per kind (Photos, Receipts …) rather than in place. */
  splitByKind: boolean;
  /** Tesseract language for "Read text". */
  ocrLanguage: string | null;
  /** Sender names corrected in smart file names, by what the sender was recognised by. */
  senders: Record<string, string>;
  /** Scan when a button on the scanner is pressed (while Scannix is open). */
  buttonScan: boolean;
  /** Preset a button press scans with; null = the current settings. */
  buttonPreset: string | null;
  /** Millimetre rulers along the canvas. */
  rulers: boolean;
  /** Last export choices (Quick export repeats them). */
  exportOptions: ExportOptions;
  exportFolder: string | null;
  /** Export every document, or only the one with the selected page. */
  exportScope: "all" | "current";
}

export const DEFAULT_PREFS: ScanPrefs = {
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
  qualityOpen: false,
  autoStraighten: true,
  findItems: false,
  cleanOnScan: false,
  reviveOnScan: false,
  skipDuplicates: true,
  splitByKind: false,
  ocrLanguage: null,
  senders: {},
  buttonScan: false,
  buttonPreset: null,
  rulers: false,
  exportOptions: {
    format: "pdf",
    mode: "perGroup",
    pdf: { pageSize: { kind: "auto" }, compression: "jpeg", jpegQuality: 85, ocrTextLayer: false, bookmarksPerGroup: true },
    quality: 90,
    filenameTemplate: "{group}_{YYYY-MM-DD}",
  },
  exportFolder: null,
  exportScope: "all",
};

const DEFAULT_SETTINGS: Required<AppSettings> = {
  setupDone: false,
  hintsEnabled: true,
  dismissedHints: [],
  checkUpdates: true,
  aiModels: false,
  lastSeenVersion: null,
  prefs: null,
};

/**
 * A copy of the prefs in localStorage, read before the backend answers so the theme doesn't
 * flash on start. settings.json is the real store (localStorage was the only one before 0.3.0).
 */
const PREFS_KEY = "scannix.prefs.v1";

function cachedPrefs(): { prefs: ScanPrefs; found: boolean } {
  try {
    const raw = localStorage.getItem(PREFS_KEY);
    return { prefs: { ...DEFAULT_PREFS, ...JSON.parse(raw ?? "{}") }, found: raw !== null };
  } catch {
    return { prefs: DEFAULT_PREFS, found: false };
  }
}

export interface ScanProgress {
  /** A flatbed preview rather than a real scan. */
  preview?: boolean;
  pass: number;
  passes: number;
  page: number;
  fraction: number;
  /** Pages finished in this job so far. */
  done: number;
  startedAt: number;
}

export interface Failure {
  reason: FailReason;
  message: string;
}

export interface UpdateState {
  status: "idle" | "checking" | "none" | "available" | "downloading" | "error";
  version?: string;
  notes?: string;
  date?: string;
  /** 0–1 while downloading, when the size is known. */
  progress?: number;
  error?: string;
}

interface AppStore {
  version: string;
  softwareRendering: boolean;
  demo: boolean;
  session: Session | null;
  history: HistoryState;
  settings: Required<AppSettings>;
  presets: WorkflowPreset[];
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
  /** Ids of the items found on the preview that the user left out of "Scan these items". */
  previewSkipped: string[];
  /** The area was set by "Scan these items" (not drawn), so the items still lead on the preview. */
  areaFromItems: boolean;
  /** Items chosen on the preview whose frames are fitted to the next flatbed scan. */
  pendingFit: { items: DetectedRegion[]; area: ScanArea } | null;
  addScannerOpen: boolean;
  setupOpen: boolean;
  settingsSection: SettingsSection | null;
  /** Show "What's new" for versions newer than this one. */
  whatsNewSince: string | null;
  update: UpdateState;
  caps: ScannerCapabilities | null;
  prefs: ScanPrefs;
  selectedPage: string | null;
  progress: ScanProgress | null;
  /** The last scan stopped with a problem the user can fix; shown as a recovery card. */
  failure: Failure | null;
  /** Manual duplex: number of fronts waiting for the flip, or null. */
  awaitingFlip: number | null;
  inspectorTab: InspectorTab;
  /** What the system's Tesseract can do; null = not installed, undefined = not asked yet. */
  ocr: OcrSupport | null | undefined;
  /** Items found on a page, being reviewed before the split. */
  split: { page: string; items: DetectedRegion[] } | null;
  /** The canvas shows the crop frame. */
  cropping: boolean;
  /** Drawing black boxes on the page. */
  redacting: boolean;
  /** The dust & scratch brush is out. */
  restoring: boolean;
  restoreBrush: { erase: boolean; size: number };
  /** Sensitive text found on the selected page, waiting to be blacked out or skipped. */
  redactFound: { page: string; items: Redaction[] } | null;
  /** The canvas shows the scan as it came (held down). */
  comparing: boolean;
  /** A page tool is working. */
  working: PageTool | null;
  exportOpen: boolean;
  /** The Library view (every exported file) takes the place of the scanning screen. */
  libraryOpen: boolean;
  /** What listening to the scanner's buttons found (null: not asked yet). */
  buttonSupport: ButtonSupport | null;
  /** AI photo restore models: allowed, downloaded, loaded. */
  aiStatus: AiStatus | null;
  aiProgress: { done: number; total: number } | null;
  /** A running export: pages done of all. */
  exporting: { done: number; pages: number; files: number } | null;
  lastExport: ExportSummary | null;
  /** Edits being dragged on a slider, before they're saved (one Undo step per drag). */
  draft: { page: string; edits: Edits } | null;
  setPref: <K extends keyof ScanPrefs>(key: K, value: ScanPrefs[K]) => void;
  setPrefs: (patch: Partial<ScanPrefs>) => void;
  updateSettings: (patch: Partial<AppSettings>) => void;
  /** Turn "Optional AI models" on (and download photo restore) or off. */
  setAiModels: (on: boolean) => Promise<void>;
  refreshAi: () => Promise<void>;
  downloadAi: () => Promise<void>;
  cancelAiDownload: () => void;
  removeAi: () => Promise<void>;
  init: () => Promise<void>;
  finishSetup: () => void;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
  closeWhatsNew: () => void;
  dismissHint: (id: string) => void;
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
  togglePreviewItem: (id: string) => void;
  pickAllItems: () => void;
  /** Scan only the area around the items chosen on the preview, then review them for the split. */
  scanItems: () => Promise<void>;
  closePreview: () => void;
  showPreview: () => void;
  selectPage: (id: string | null) => void;
  scan: () => Promise<void>;
  dismissFailure: () => void;
  continueDuplex: () => Promise<void>;
  discardDuplex: () => Promise<void>;
  cancel: () => void;
  /** Run an edit command and apply its result; errors become a toast. */
  edit: (fn: () => Promise<EditResult>) => Promise<boolean>;
  undo: () => Promise<void>;
  redo: () => Promise<void>;
  /** Kept pages in reading order (all groups). */
  orderedPages: () => string[];
  stepPage: (delta: number) => void;
  deletePage: (id: string) => Promise<void>;
  deleteGroup: (id: string) => Promise<void>;
  mergeGroup: (id: string) => Promise<void>;
  /** Move a page to `index` in `group` (index counted before the page is taken out). */
  movePage: (page: string, group: string, index: number | null) => Promise<void>;
  /** Move the selected page one place earlier or later, across group edges. */
  movePageBy: (delta: -1 | 1) => Promise<void>;
  rotate: (quarterTurns: number) => Promise<void>;
  setInspectorTab: (tab: InspectorTab) => void;
  /** Change the selected page's edits; slider drags are saved once they settle. */
  setEdits: (patch: Partial<Edits>, label: string) => void;
  resetEdits: (what: "tone" | "geometry") => Promise<void>;
  straighten: () => Promise<void>;
  setCropping: (on: boolean) => void;
  setRedacting: (on: boolean) => void;
  setRestoring: (on: boolean) => void;
  setRestoreBrush: (b: Partial<{ erase: boolean; size: number }>) => void;
  addRestoreStroke: (s: MaskStroke) => Promise<void>;
  /** Look for BSN, IBAN, email, phone numbers and dates of birth on the selected page. */
  findSensitive: () => Promise<void>;
  /** Black out areas on the selected page (one Undo step). */
  addRedactions: (items: Redaction[], label?: string) => Promise<void>;
  removeRedactions: (ids: string[] | "all") => Promise<void>;
  skipFound: (id: string | "all") => void;
  /** Remember a corrected sender for smart file names. */
  learnSender: (key: string, name: string) => void;
  /** Save a crop drawn on the canvas (fractions of the shown, uncropped page); null removes it. */
  commitCrop: (shown: Rect | null) => Promise<void>;
  setComparing: (on: boolean) => void;
  findItems: (page?: string) => Promise<void>;
  updateItem: (id: string, corners: DetectedRegion["corners"]) => void;
  removeItem: (id: string) => void;
  cancelSplit: () => void;
  applySplit: () => Promise<void>;
  readText: () => Promise<void>;
  turnUpright: () => Promise<void>;
  setExportOpen: (open: boolean) => void;
  setLibraryOpen: (open: boolean) => void;
  /** Listen to the chosen scanner's buttons when button scanning is on (or stop). */
  syncButtons: () => Promise<void>;
  /** A button on the scanner was pressed: scan into a new document. */
  onScannerButton: (press: { scannerId: string; button: string }) => Promise<void>;
  /** Groups an export covers with the current scope. */
  exportGroups: () => string[];
  runExport: () => Promise<void>;
  /** Export again with the last settings to the last folder (Ctrl Shift E). */
  quickExport: () => Promise<void>;
  cancelExport: () => void;
  applyPreset: (p: WorkflowPreset) => void;
  savePreset: (name: string) => Promise<void>;
  renamePreset: (p: WorkflowPreset, name: string) => Promise<void>;
  deletePreset: (p: WorkflowPreset) => Promise<void>;
  checkForUpdates: (manual: boolean) => Promise<void>;
  installUpdate: () => Promise<void>;
}

/** Real scanners first, then other drivers for the same scanner, then the virtual ones. */
export function scannerRank(s: ScannerInfo) {
  return s.transport === "mock" ? 2 : s.duplicateOf ? 1 : 0;
}

export function buildRequest(p: ScanPrefs, area: ScanArea | null): ScanRequest {
  const duplex: DuplexMode =
    p.source === "adfDuplex"
      ? { kind: "hardware" }
      : p.manualDuplex && p.source === "adf"
        ? { kind: "manual", reverseEven: p.reverseEven, rotateEven180: p.rotateEven180 }
        : { kind: "off" };
  const grouping: GroupingRule =
    p.grouping === "everyNPages" ? { kind: "everyNPages", n: Math.max(1, p.everyN) } : ({ kind: p.grouping } as GroupingRule);
  return {
    scannerId: p.scannerId ?? "",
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
    autoStraighten: p.autoStraighten,
    cleanDocuments: p.cleanOnScan,
    findDuplicates: p.skipDuplicates,
  };
}

/** The inspector choices a preset stands for. */
export function prefsFromPreset(p: WorkflowPreset): Partial<ScanPrefs> {
  const manual = p.duplex.kind === "manual" ? p.duplex : null;
  return {
    source: p.scan.source,
    dpi: p.scan.dpi,
    colorMode: p.scan.colorMode,
    paper: p.scan.paper.kind,
    manualDuplex: !!manual,
    ...(manual ? { reverseEven: manual.reverseEven, rotateEven180: manual.rotateEven180 } : {}),
    skipBlanks: p.blank.skipBlanks,
    sensitivity: p.blank.sensitivity ?? 0.5,
    grouping: p.grouping.kind,
    ...(p.grouping.kind === "everyNPages" ? { everyN: p.grouping.n } : {}),
    autoStraighten: p.ai.enabled && p.ai.autoStraighten,
    findItems: p.ai.enabled && p.ai.splitMultiple,
    cleanOnScan: p.ai.enabled && !!p.ai.cleanDocuments,
    reviveOnScan: p.ai.enabled && !!p.ai.revivePhotos,
  };
}

/** The inspector currently matches this preset (so the header can name it). */
export function presetMatches(p: WorkflowPreset, prefs: ScanPrefs): boolean {
  const want = prefsFromPreset(p);
  return (Object.keys(want) as (keyof ScanPrefs)[]).every((k) => {
    if (k === "sensitivity") return !want.skipBlanks || Math.abs((want.sensitivity ?? 0) - prefs.sensitivity) < 0.001;
    if ((k === "reverseEven" || k === "rotateEven180") && !want.manualDuplex) return true;
    if (k === "manualDuplex" && want.source !== "adf") return true;
    return want[k] === prefs[k];
  });
}

const FAIL_TITLE: Record<FailReason, string> = {
  paperJam: "Paper jam",
  coverOpen: "The cover is open",
  feederEmpty: "The feeder is empty",
  busy: "The scanner is busy",
  unreachable: "Can't reach the scanner",
  other: "The scan stopped",
};
export const failTitle = (r: FailReason) => FAIL_TITLE[r];

/** Bumped on every add and on cancel, so a late answer to a cancelled add is ignored. */
let addAttempt = 0;
let saveTimer: number | undefined;
let draftTimer: number | undefined;

export const useApp = create<AppStore>((set, get) => {
  /** Channel that applies scan events to the store. */
  const channel = () => {
    const ch = new Channel<ScanEvent>();
    ch.onmessage = (e) => {
      switch (e.event) {
        case "passStarted":
          set((s) => ({ progress: s.progress && { ...s.progress, pass: e.pass, passes: e.passes, page: 1, fraction: 0 } }));
          break;
        case "pageProgress":
          set((s) => ({ progress: s.progress && { ...s.progress, page: e.page, fraction: e.fraction ?? 0 } }));
          break;
        case "sessionChanged": {
          const prev = get().session;
          const newest = e.session.pages.at(-1);
          const isNew = !!newest && !prev?.pages.some((p) => p.id === newest.id);
          const isNewKept = isNew && !e.session.skippedBlanks.includes(newest!.id) && !(e.session.skippedDuplicates ?? []).includes(newest!.id);
          set((s) => ({
            session: e.session,
            ...(isNewKept ? { selectedPage: newest!.id, previewOpen: false } : {}),
            progress: s.progress && isNew ? { ...s.progress, done: s.progress.done + 1 } : s.progress,
          }));
          break;
        }
        default:
          break;
      }
    };
    return ch;
  };

  const startProgress = (extra: Partial<ScanProgress> = {}): ScanProgress => ({
    pass: 1,
    passes: 1,
    page: 1,
    fraction: 0,
    done: 0,
    startedAt: Date.now(),
    ...extra,
  });

  const refreshHistory = async () => set({ history: await commands.historyState() });

  const report = (r: ScanResult) => {
    set({ progress: null });
    void refreshHistory();
    if (r.kind === "awaitingFlip") {
      set({ awaitingFlip: r.fronts });
    } else if (r.kind === "completed") {
      set({ awaitingFlip: null });
      const aside = [r.skipped ? plural(r.skipped, "blank page") : "", r.duplicates ? plural(r.duplicates, "possible duplicate") : ""].filter(Boolean).join(" and ");
      const extra = aside ? ` · ${aside} set aside` : "";
      toast.success(`${plural(r.kept, "page")} scanned${extra}`, {
        action: r.kept + r.skipped + r.duplicates ? { label: "Undo", onClick: () => void get().undo() } : undefined,
      });
      const { prefs, selectedPage, pendingFit } = get();
      set({ pendingFit: null });
      if (r.kept === 1 && prefs.source === "flatbed" && selectedPage && pendingFit) void fitChosenItems(selectedPage, pendingFit);
      else if (r.kept === 1 && prefs.source === "flatbed" && prefs.findItems && selectedPage) void get().findItems(selectedPage);
    } else if (r.kind === "failed") {
      set({ failure: { reason: r.reason, message: r.message } });
    } else {
      toast("Scan cancelled", { description: "Pages scanned before you stopped are kept." });
    }
  };

  /** Items chosen on the preview → their frames on the sharp scan, ready to review and split. */
  const fitChosenItems = async (page: string, fit: { items: DetectedRegion[]; area: ScanArea }) => {
    set({ working: "detect", cropping: false, inspectorTab: "page" });
    try {
      const items = await commands.fitItems(page, fit.items, fit.area);
      set({ split: items.length ? { page, items } : null });
    } catch (e) {
      toast.error("Couldn't place the items on the scan", { description: String(e) });
    } finally {
      set({ working: null });
    }
  };

  const persist = () => {
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      void commands.saveSettings(get().settings).catch((e) => toast.error("Couldn't save settings", { description: String(e) }));
    }, 250);
  };

  const applyResult = (r: EditResult) => {
    const { selectedPage } = get();
    const stillThere = !!selectedPage && r.session.pages.some((p) => p.id === selectedPage);
    set({ session: r.session, history: r.history, ...(stillThere ? {} : { selectedPage: r.session.groups.flatMap((g) => g.pages)[0] ?? null }) });
  };

  return {
    version: "",
    softwareRendering: false,
    demo: false,
    session: null,
    history: { undo: null, redo: null },
    settings: DEFAULT_SETTINGS,
    presets: [],
    scanners: [],
    discovering: false,
    saved: [],
    saneNote: null,
    preview: null,
    previewOpen: false,
    area: null,
    previewSkipped: [],
    areaFromItems: false,
    pendingFit: null,
    addScannerOpen: false,
    setupOpen: false,
    settingsSection: null,
    whatsNewSince: null,
    update: { status: "idle" },
    caps: null,
    prefs: cachedPrefs().prefs,
    selectedPage: null,
    progress: null,
    failure: null,
    awaitingFlip: null,
    inspectorTab: "scan",
    ocr: undefined,
    split: null,
    cropping: false,
    redacting: false,
    restoring: false,
    restoreBrush: { erase: false, size: 0.012 },
    redactFound: null,
    comparing: false,
    working: null,
    draft: null,
    exportOpen: false,
    libraryOpen: false,
    buttonSupport: null,
    aiStatus: null,
    aiProgress: null,
    exporting: null,
    lastExport: null,

    setPref: (key, value) => get().setPrefs({ [key]: value } as Partial<ScanPrefs>),

    setPrefs: (patch) => {
      const prefs = { ...get().prefs, ...patch };
      localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
      set({ prefs, settings: { ...get().settings, prefs } });
      persist();
    },

    updateSettings: (patch) => {
      set({ settings: { ...get().settings, ...patch } });
      persist();
    },

    setAiModels: async (on) => {
      set({ settings: { ...get().settings, aiModels: on } });
      window.clearTimeout(saveTimer);
      // Saved first: the app only downloads while this is on.
      await commands.saveSettings(get().settings).catch(() => {});
      if (!on) get().cancelAiDownload();
      await get().refreshAi();
      if (on && get().aiStatus?.state === "absent") await get().downloadAi();
    },

    refreshAi: async () => {
      const aiStatus = await commands.aiStatus().catch((e) => ({ state: "failed" as const, message: String(e) }));
      set({ aiStatus });
    },

    downloadAi: async () => {
      if (!aiListener) {
        aiListener = true;
        const { listen } = await import("@tauri-apps/api/event");
        await listen<{ done: number; total: number }>("ai-progress", (e) => set({ aiProgress: e.payload }));
      }
      set({ aiStatus: { state: "downloading" }, aiProgress: null });
      const aiStatus = await commands.aiDownload().catch((e) => ({ state: "failed" as const, message: String(e) }));
      set({ aiStatus, aiProgress: null });
      if (aiStatus.state === "ready") toast.success("Photo restore is ready", { description: "Turn on AI in Dust & scratches on any photo." });
      else if (aiStatus.state === "failed") toast.error("Photo restore didn't download", { description: aiStatus.message });
    },

    cancelAiDownload: () => void commands.aiCancelDownload(),

    removeAi: async () => {
      const aiStatus = await commands.aiRemove().catch((e) => ({ state: "failed" as const, message: String(e) }));
      set({ aiStatus });
    },

    init: async () => {
      const [info, session, stored, presets, history] = await Promise.all([
        commands.appInfo(),
        commands.getSession(),
        commands.getSettings(),
        commands.listPresets(),
        commands.historyState(),
      ]);
      const settings = { ...DEFAULT_SETTINGS, ...stored } as Required<AppSettings>;
      const cache = cachedPrefs();
      // Before 0.3.0 the prefs lived only in localStorage: move them over, and treat the user
      // as upgrading (no first-run setup; "What's new" once).
      const upgrading = !settings.prefs && cache.found && !info.demo;
      const prefs: ScanPrefs = settings.prefs ? { ...DEFAULT_PREFS, ...(settings.prefs as Partial<ScanPrefs>) } : cache.prefs;
      if (upgrading) settings.setupDone = true;
      let whatsNewSince: string | null = null;
      if (upgrading) whatsNewSince = "0.2.0";
      else if (settings.lastSeenVersion && newerThan(info.version, settings.lastSeenVersion)) whatsNewSince = settings.lastSeenVersion;
      if (!settings.lastSeenVersion || !settings.setupDone) settings.lastSeenVersion = info.version;
      const firstKept = session.groups.flatMap((g) => g.pages).at(-1) ?? null;
      set({
        version: info.version,
        softwareRendering: info.softwareRendering,
        saneNote: info.saneNote,
        demo: !!info.demo,
        session,
        history,
        presets,
        settings: { ...settings, prefs },
        prefs,
        selectedPage: firstKept,
        setupOpen: !settings.setupDone && !info.demo,
        whatsNewSince: settings.setupDone ? whatsNewSince : null,
      });
      localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
      persist();
      void commands.ocrSupport().then((ocr) => set({ ocr }), () => set({ ocr: null }));
      // The session shows at once; the network search takes a moment.
      await get().refreshScanners();
      if (!buttonListener) {
        buttonListener = true;
        void import("@tauri-apps/api/event").then(({ listen }) => listen<{ scannerId: string; button: string }>("scanner-button", (e) => void get().onScannerButton(e.payload)));
      }
      void get().syncButtons();
      void get().refreshAi();
      if (info.demo) void import("@/lib/demo").then((m) => m.runDemo(info.demo!));
      else if (settings.checkUpdates && !import.meta.env.DEV) window.setTimeout(() => void get().checkForUpdates(false), 4000);
    },

    finishSetup: () => {
      set({ setupOpen: false });
      get().updateSettings({ setupDone: true, lastSeenVersion: get().version });
    },

    openSettings: (section = "appearance") => set({ settingsSection: section }),
    closeSettings: () => set({ settingsSection: null }),

    closeWhatsNew: () => {
      set({ whatsNewSince: null });
      get().updateSettings({ lastSeenVersion: get().version });
    },

    dismissHint: (id) => {
      const d = get().settings.dismissedHints;
      if (!d.includes(id)) get().updateSettings({ dismissedHints: [...d, id] });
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
        // Keep the chosen scanner. A scanner that is away keeps its place until the user picks
        // another. Only before any choice is one picked, and never a network scanner the user
        // hasn't added: anything on the network can announce itself as a scanner.
        const trusted = (s: (typeof scanners)[number]) =>
          s.transport !== "escl" || saved.some((v) => v.id === s.id) || (s.address ?? "").startsWith("USB");
        const pick = current ?? (scannerId ? undefined : scanners.find(trusted));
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
      // The problem was fixed at the scanner: the recovery card can go.
      const f = get().failure;
      if (f && status === "idle" && (f.reason === "paperJam" || f.reason === "coverOpen" || f.reason === "unreachable")) set({ failure: null });
    },

    previewScan: async () => {
      const { prefs, progress, caps } = get();
      if (progress || !prefs.scannerId || !caps?.sources.some((s) => s.source === "flatbed")) return;
      set({ progress: startProgress({ preview: true }), failure: null });
      try {
        const info = await commands.previewScan(prefs.scannerId, buildRequest(prefs, null).settings, channel());
        set({ progress: null });
        if (info) {
          if (prefs.source !== "flatbed") get().setPref("source", "flatbed");
          set({ preview: { info, version: Date.now() }, previewOpen: true, selectedPage: null, previewSkipped: [] });
        }
      } catch (e) {
        set({ progress: null });
        toast.error("The preview stopped", { description: String(e) });
      }
    },

    setArea: (area) => set({ area, areaFromItems: false }),

    // Picking items goes back to item mode: a drawn area would otherwise decide the scan.
    togglePreviewItem: (id) =>
      set((s) => ({
        previewSkipped: s.previewSkipped.includes(id) ? s.previewSkipped.filter((x) => x !== id) : [...s.previewSkipped, id],
        ...(s.area && !s.areaFromItems ? { area: null } : {}),
      })),

    pickAllItems: () => set((s) => ({ previewSkipped: [], ...(s.area && !s.areaFromItems ? { area: null } : {}) })),

    scanItems: async () => {
      const { preview, previewSkipped, progress } = get();
      if (!preview || progress) return;
      const items = preview.info.items.filter((r) => !previewSkipped.includes(r.id));
      if (!items.length) return;
      const area = await commands.areaForItems(items, preview.info.widthMm, preview.info.heightMm);
      if (!area) {
        toast.error("Couldn't work out an area around those items", { description: "Drag an area on the preview instead." });
        return;
      }
      set({ area, areaFromItems: true, pendingFit: { items, area } });
      await get().scan();
      // The scan's report used it; a scan that failed leaves nothing to fit.
      set({ pendingFit: null });
    },

    closePreview: () => set({ previewOpen: false }),

    showPreview: () => {
      if (get().preview) set({ previewOpen: true, selectedPage: null });
    },

    selectScanner: async (id) => {
      if (id !== get().prefs.scannerId) {
        if (get().area) toast("Scan area cleared", { description: "The area belonged to the previous scanner's preview." });
        set({ preview: null, previewOpen: false, area: null, areaFromItems: false, previewSkipped: [], pendingFit: null, failure: null });
      }
      get().setPref("scannerId", id);
      if (get().prefs.buttonScan) void get().syncButtons();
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

    selectPage: (id) =>
      set((s) => ({
        ...(id ? { selectedPage: id, previewOpen: false } : { selectedPage: id }),
        ...(id !== s.selectedPage ? { cropping: false, comparing: false, redacting: false, restoring: false, split: s.split?.page === id ? s.split : null } : {}),
      })),

    scan: async () => {
      const { prefs, progress } = get();
      if (progress || !prefs.scannerId) return;
      set({ progress: startProgress(), awaitingFlip: null, failure: null });
      try {
        report(await commands.startScan(buildRequest(prefs, get().area), channel()));
      } catch (e) {
        set({ progress: null, failure: { reason: "other", message: String(e) } });
      }
    },

    dismissFailure: () => set({ failure: null }),

    continueDuplex: async () => {
      const { prefs, awaitingFlip: fronts } = get();
      set({ awaitingFlip: null, progress: startProgress({ pass: 2, passes: 2 }) });
      try {
        const r = await commands.continueManualDuplex(prefs.reverseEven, prefs.rotateEven180, channel());
        if (r.kind === "failed") {
          // The flip step comes back; say why in a toast rather than behind the dialog.
          set({ progress: null, awaitingFlip: fronts });
          toast.error(failTitle(r.reason), { description: `${r.message}. The fronts are kept: fix it and scan the backs again.` });
          return;
        }
        report(r);
        // The fronts are kept on a stopped second pass: offer the flip step again.
        if (r.kind === "cancelled") set({ awaitingFlip: fronts });
      } catch (e) {
        set({ progress: null, awaitingFlip: fronts });
        toast.error("The scan stopped", { description: String(e) });
      }
    },

    discardDuplex: async () => {
      const fronts = get().awaitingFlip;
      set({ awaitingFlip: null });
      await commands.discardManualDuplex();
      toast(`${plural(fronts ?? 0, "front")} discarded`, {
        action: {
          label: "Undo",
          onClick: () =>
            void commands.restoreManualDuplex().then((n) => {
              if (n === null) toast.error("Those fronts can't come back: a new scan has started since.");
              else set({ awaitingFlip: n });
            }),
        },
      });
    },

    cancel: () => {
      void commands.cancelScan();
    },

    edit: async (fn) => {
      try {
        applyResult(await fn());
        return true;
      } catch (e) {
        toast.error(String(e));
        return false;
      }
    },

    undo: async () => {
      if (get().progress) return;
      try {
        const r = await commands.undo();
        if (!r) return;
        applyResult(r.result);
        toast(`Undone: ${r.label}`, { id: "history", action: { label: "Redo", onClick: () => void get().redo() } });
      } catch (e) {
        toast.error(String(e));
      }
    },

    redo: async () => {
      if (get().progress) return;
      try {
        const r = await commands.redo();
        if (!r) return;
        applyResult(r.result);
        toast(`Redone: ${r.label}`, { id: "history" });
      } catch (e) {
        toast.error(String(e));
      }
    },

    orderedPages: () => get().session?.groups.flatMap((g) => g.pages) ?? [],

    stepPage: (delta) => {
      const ids = get().orderedPages();
      if (!ids.length) return;
      const i = ids.indexOf(get().selectedPage ?? "");
      set({ selectedPage: ids[Math.min(ids.length - 1, Math.max(0, i < 0 ? 0 : i + delta))], previewOpen: false });
    },

    deletePage: async (id) => {
      const ids = get().orderedPages();
      const i = ids.indexOf(id);
      const next = ids[i + 1] ?? ids[i - 1] ?? null;
      const wasSelected = get().selectedPage === id;
      const ok = await get().edit(() => commands.deletePage(id));
      if (!ok) return;
      if (wasSelected) set({ selectedPage: next });
      toast("Page deleted", { id: "history", action: { label: "Undo", onClick: () => void get().undo() } });
    },

    deleteGroup: async (id) => {
      const g = get().session?.groups.find((x) => x.id === id);
      const ok = await get().edit(() => commands.deleteGroup(id));
      if (ok && g) {
        toast(`${g.name} deleted`, {
          id: "history",
          description: g.pages.length ? `${plural(g.pages.length, "page")} went with it.` : undefined,
          action: { label: "Undo", onClick: () => void get().undo() },
        });
      }
    },

    mergeGroup: async (id) => {
      const s = get().session;
      const i = s?.groups.findIndex((g) => g.id === id) ?? -1;
      if (!s || i < 1) return;
      const ok = await get().edit(() => commands.mergeGroup(id));
      if (ok) toast(`Merged into ${s.groups[i - 1].name}`, { id: "history", action: { label: "Undo", onClick: () => void get().undo() } });
    },

    movePage: async (page, group, index) => {
      const s = get().session;
      if (!s) return;
      const from = s.groups.find((g) => g.pages.includes(page));
      let at = index;
      if (from && from.id === group && at !== null) {
        const cur = from.pages.indexOf(page);
        if (cur < at) at -= 1; // the page leaves its old place first
        if (cur === at) return;
      }
      await get().edit(() => commands.movePage(page, group, at));
    },

    movePageBy: async (delta) => {
      const { session: s, selectedPage: page, progress } = get();
      if (!s || !page || progress) return;
      const gi = s.groups.findIndex((g) => g.pages.includes(page));
      if (gi < 0) return;
      const g = s.groups[gi];
      const to = g.pages.indexOf(page) + delta;
      if (to >= 0 && to < g.pages.length) {
        await get().edit(() => commands.movePage(page, g.id, to));
      } else {
        const other = s.groups[gi + delta];
        if (other) await get().edit(() => commands.movePage(page, other.id, delta < 0 ? null : 0));
      }
    },

    rotate: async (quarterTurns) => {
      const page = get().selectedPage;
      if (!page || get().progress) return;
      await get().edit(() => commands.rotatePages([page], quarterTurns));
    },

    setInspectorTab: (tab) => set({ inspectorTab: tab }),

    setEdits: (patch, label) => {
      const { session, selectedPage: page, draft } = get();
      const doc = session?.pages.find((p) => p.id === page);
      if (!doc || !page) return;
      const base = draft?.page === page ? draft.edits : fullEdits(doc.edits);
      const edits = { ...base, ...patch };
      set({ draft: { page, edits } });
      window.clearTimeout(draftTimer);
      draftTimer = window.setTimeout(async () => {
        await get().edit(() => commands.setPageEdits(page, toPageEdits(edits), label));
        // Keep a newer draft (the user kept dragging while this one saved).
        if (get().draft?.edits === edits) set({ draft: null });
      }, 320);
    },

    resetEdits: async (what) => {
      const { session, selectedPage: page } = get();
      const doc = session?.pages.find((p) => p.id === page);
      if (!doc || !page) return;
      const e = fullEdits(doc.edits);
      const next: Edits =
        what === "tone" ? { ...e, brightness: 0, contrast: 0, gamma: 1, whiten: false, revive: 0, cleanDocument: false } : { ...e, deskewDeg: 0, crop: null };
      window.clearTimeout(draftTimer);
      set({ draft: null, cropping: false });
      await get().edit(() => commands.setPageEdits(page, toPageEdits(next), what === "tone" ? "Reset tone" : "Reset straighten & crop"));
    },

    straighten: async () => {
      const page = get().selectedPage;
      if (!page || get().working) return;
      set({ working: "straighten", cropping: false });
      const before = get().session?.pages.find((p) => p.id === page)?.edits;
      const ok = await get().edit(() => commands.autoStraighten([page]));
      set({ working: null });
      const after = get().session?.pages.find((p) => p.id === page)?.edits;
      if (ok && JSON.stringify(before) === JSON.stringify(after)) toast("This page already looks straight");
    },

    setCropping: (on) => set({ cropping: on, comparing: false, redacting: false, restoring: false, split: on ? null : get().split }),

    setRedacting: (on) => set({ redacting: on, restoring: false, cropping: false, comparing: false, split: on ? null : get().split }),
    setRestoring: (on) => set({ restoring: on, redacting: false, cropping: false, comparing: false, split: on ? null : get().split }),
    setRestoreBrush: (b) => set({ restoreBrush: { ...get().restoreBrush, ...b } }),
    addRestoreStroke: async (stroke) => {
      const { session, selectedPage: page } = get();
      const doc = session?.pages.find((p) => p.id === page);
      if (!doc || !page) return;
      const e = fullEdits(doc.edits);
      window.clearTimeout(draftTimer);
      set({ draft: null });
      await get().edit(() => commands.setPageEdits(page, toPageEdits({ ...e, restoreStrokes: [...e.restoreStrokes, stroke] }), stroke.erase ? "Keep as scanned" : "Fix by hand"));
    },

    findSensitive: async () => {
      const { selectedPage: page, ocr, prefs } = get();
      if (!page || !ocr || get().working) return;
      const lang = ocrLang(ocr, prefs.ocrLanguage);
      if (!lang) return;
      set({ working: "redact-find", cropping: false, split: null });
      try {
        const items = await commands.suggestRedactions(page, lang);
        if (get().selectedPage !== page) return;
        set({ redactFound: items.length ? { page, items } : null });
        if (!items.length) toast("Nothing sensitive found", { description: "No BSN, bank number, email address, phone number or date of birth. Draw a box over anything else you want to hide." });
      } catch (e) {
        toast.error(String(e));
      } finally {
        set({ working: null });
      }
    },

    addRedactions: async (items, label) => {
      const { session, selectedPage: page } = get();
      const doc = session?.pages.find((p) => p.id === page);
      if (!doc || !page || !items.length) return;
      const e = fullEdits(doc.edits);
      const ok = await get().edit(() => commands.setPageEdits(page, toPageEdits({ ...e, redactions: [...e.redactions, ...items] }), label ?? "Black out"));
      if (ok)
        set((s) => {
          if (s.redactFound?.page !== page) return {};
          const left = s.redactFound.items.filter((f) => !items.some((i) => i.id === f.id));
          return { redactFound: left.length ? { page, items: left } : null };
        });
    },

    removeRedactions: async (ids) => {
      const { session, selectedPage: page } = get();
      const doc = session?.pages.find((p) => p.id === page);
      if (!doc || !page) return;
      const e = fullEdits(doc.edits);
      const redactions = ids === "all" ? [] : e.redactions.filter((r) => !ids.includes(r.id));
      if (redactions.length === e.redactions.length) return;
      await get().edit(() => commands.setPageEdits(page, toPageEdits({ ...e, redactions }), ids === "all" ? "Remove black boxes" : "Remove black box"));
    },

    skipFound: (id) =>
      set((s) => {
        if (!s.redactFound || id === "all") return { redactFound: null };
        const items = s.redactFound.items.filter((f) => f.id !== id);
        return { redactFound: items.length ? { ...s.redactFound, items } : null };
      }),

    learnSender: (key, name) => {
      const senders = { ...get().prefs.senders };
      if (name.trim()) senders[key] = name.trim();
      else delete senders[key];
      get().setPref("senders", senders);
    },

    commitCrop: async (shown) => {
      const { session, selectedPage: page } = get();
      const doc = session?.pages.find((p) => p.id === page);
      set({ cropping: false });
      if (!doc || !page) return;
      const e = fullEdits(doc.edits);
      const full = !shown || (shown.width > 0.995 && shown.height > 0.995);
      const crop = full ? null : cropFromShown(shown!, e.quarterTurns);
      await get().edit(() => commands.setPageEdits(page, toPageEdits({ ...e, crop }), crop ? "Crop" : "Remove crop"));
    },

    setComparing: (on) => set({ comparing: on }),

    findItems: async (pageId) => {
      const page = pageId ?? get().selectedPage;
      if (!page || get().working) return;
      set({ working: "detect", cropping: false, inspectorTab: "page" });
      try {
        const items = await commands.detectItems(page);
        if (items.length < 2) {
          set({ split: null });
          if (!pageId) toast(items.length ? "Only one item found" : "No separate items found", { description: "Splitting needs two or more items with some space between them." });
        } else {
          set({ split: { page, items } });
        }
      } catch (e) {
        toast.error(String(e));
      } finally {
        set({ working: null });
      }
    },

    updateItem: (id, corners) =>
      set((s) => {
        if (!s.split) return {};
        const [p, q] = corners;
        const angleDeg = -(Math.atan2((q.y ?? 0) - (p.y ?? 0), (q.x ?? 0) - (p.x ?? 0)) * 180) / Math.PI;
        return { split: { ...s.split, items: s.split.items.map((r) => (r.id === id ? { ...r, corners, angleDeg } : r)) } };
      }),

    removeItem: (id) =>
      set((s) => {
        if (!s.split) return {};
        const items = s.split.items.filter((r) => r.id !== id);
        return { split: items.length ? { ...s.split, items } : null };
      }),

    cancelSplit: () => set({ split: null }),

    applySplit: async () => {
      const { split, prefs } = get();
      if (!split || get().working) return;
      set({ working: "split" });
      const n = split.items.length;
      const ok = await get().edit(() => commands.applySplit(split.page, split.items, prefs.splitByKind, prefs.reviveOnScan, prefs.cleanOnScan));
      set({ working: null, ...(ok ? { split: null } : {}) });
      if (ok) toast.success(`Split into ${plural(n, "page")}`, { action: { label: "Undo", onClick: () => void get().undo() } });
    },

    readText: async () => {
      const { selectedPage: page, ocr, prefs } = get();
      if (!page || !ocr || get().working) return;
      const lang = prefs.ocrLanguage && ocr.languages.includes(prefs.ocrLanguage) ? prefs.ocrLanguage : (ocr.languages.find((l) => l === "eng") ?? ocr.languages[0]);
      if (!lang) return;
      set({ working: "ocr" });
      await get().edit(() => commands.recogniseText([page], lang));
      set({ working: null });
    },

    setExportOpen: (open) => set({ exportOpen: open }),

    setLibraryOpen: (open) => set({ libraryOpen: open, cropping: false, redacting: false, restoring: false, comparing: false }),

    syncButtons: async () => {
      const { prefs } = get();
      const want = prefs.buttonScan && prefs.scannerId ? prefs.scannerId : null;
      if (!want && get().buttonSupport?.state === "off") return;
      const support = await commands.watchButtons(want);
      set({ buttonSupport: support });
    },

    onScannerButton: async (press) => {
      const s = get();
      if (!s.prefs.buttonScan || press.scannerId !== s.prefs.scannerId) return;
      const busy = !!s.progress || s.awaitingFlip !== null || !!s.exporting || s.setupOpen;
      if (busy) {
        toast("Scanner button pressed", { description: "Scannix is busy right now. Press it again when this is done." });
        return;
      }
      const preset = s.presets.find((p) => p.id === s.prefs.buttonPreset) ?? null;
      if (preset) s.applyPreset(preset);
      set({ libraryOpen: false, exportOpen: false, previewOpen: false });
      const label = new Date().toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
      // An empty current document is used as it is; otherwise a new one.
      const name = `${preset?.name ?? "Button scan"} ${label}`;
      const active = get().session?.groups.find((g) => g.id === get().session?.activeGroup);
      await get().edit(() => (active && !active.pages.length ? commands.renameGroup(active.id, name) : commands.createGroup(name)));
      toast(`Scanning from the scanner's ${press.button === "scan" ? "Scan" : press.button} button`, { description: preset ? `With ${preset.name}, into a new document.` : "Into a new document." });
      void import("@tauri-apps/api/window").then(({ getCurrentWindow, UserAttentionType }) => getCurrentWindow().requestUserAttention(UserAttentionType.Informational)).catch(() => {});
      await get().scan();
    },

    exportGroups: () => {
      const { session, selectedPage, prefs } = get();
      if (!session) return [];
      if (prefs.exportScope === "current" && selectedPage) {
        const g = session.groups.find((g) => g.pages.includes(selectedPage));
        if (g) return [g.id];
      }
      return session.groups.filter((g) => g.pages.length).map((g) => g.id);
    },

    runExport: async () => {
      const { prefs, exporting, ocr } = get();
      if (exporting) return;
      const folder = prefs.exportFolder ?? (await commands.defaultExportFolder());
      if (!folder) return void toast.error("Choose a folder to export to.");
      const groups = get().exportGroups();
      if (!groups.length) return void toast("Nothing to export yet", { description: "Scan some pages first." });
      const ch = new Channel<ExportEvent>();
      ch.onmessage = (e) => {
        if (e.event === "started") set({ exporting: { done: 0, pages: e.pages, files: e.files } });
        else if (e.event === "pageDone") set((s) => ({ exporting: s.exporting && { ...s.exporting, done: e.done } }));
      };
      set({ exporting: { done: 0, pages: 0, files: 0 } });
      const lang = ocr?.languages.includes(prefs.ocrLanguage ?? "") ? prefs.ocrLanguage : (ocr?.languages.find((l) => l === "eng") ?? ocr?.languages[0] ?? null);
      try {
        const r = await commands.startExport({ groups, options: prefs.exportOptions, folder, ocrLanguage: lang, senders: prefs.senders }, ch);
        set({ lastExport: r, exporting: null, exportOpen: false });
        if (!prefs.exportFolder) get().setPref("exportFolder", folder);
        const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
        const show = r.files[0] ? { label: "Show in folder", onClick: () => void revealItemInDir(r.files[0]) } : undefined;
        if (r.cancelled) toast("Export stopped", { description: r.files.length ? `${plural(r.files.length, "file")} finished before you stopped.` : "No files were written.", action: show });
        else toast.success(r.files.length === 1 ? `Exported ${plural(r.pages, "page")}` : `Exported ${plural(r.files.length, "file")}`, { description: folder, action: show });
      } catch (e) {
        set({ exporting: null });
        toast.error("Export failed", { description: String(e) });
      }
    },

    quickExport: async () => {
      if (!get().prefs.exportFolder) return get().setExportOpen(true);
      await get().runExport();
    },

    cancelExport: () => void commands.cancelExport(),

    turnUpright: async () => {
      const page = get().selectedPage;
      if (!page || get().working) return;
      set({ working: "orient" });
      const before = get().session?.pages.find((p) => p.id === page)?.edits.quarterTurns;
      const ok = await get().edit(() => commands.autoOrient([page]));
      set({ working: null });
      if (ok && get().session?.pages.find((p) => p.id === page)?.edits.quarterTurns === before) toast("The text already reads upright");
    },

    applyPreset: (p) => {
      const patch = prefsFromPreset(p);
      const caps = get().caps;
      if (caps && !caps.sources.some((s) => s.source === patch.source)) {
        const twoPass = patch.source === "adfDuplex" && caps.sources.some((s) => s.source === "adf");
        toast(`${p.name} applied`, {
          description: twoPass
            ? "This scanner can't turn pages itself, so it scans both sides in two passes."
            : "This scanner has no feeder, so it uses the glass.",
        });
        patch.source = twoPass ? "adf" : caps.sources[0].source;
        if (twoPass) patch.manualDuplex = true;
      }
      const res = caps?.sources.find((s) => s.source === patch.source)?.resolutions;
      const want = patch.dpi;
      if (res?.length && want && !res.includes(want)) patch.dpi = res.reduce((a, b) => (Math.abs(b - want) < Math.abs(a - want) ? b : a));
      get().setPrefs(patch);
    },

    savePreset: async (name) => {
      set({ presets: await commands.createPreset(name, buildRequest(get().prefs, null), get().prefs.findItems, get().prefs.reviveOnScan) });
      toast.success(`Preset "${name.trim()}" saved`);
    },

    renamePreset: async (p, name) => {
      set({ presets: await commands.savePreset({ ...p, name }) });
    },

    deletePreset: async (p) => {
      set({ presets: await commands.deletePreset(p.id) });
      toast(`Preset "${p.name}" deleted`, {
        action: { label: "Undo", onClick: () => void commands.savePreset(p).then((presets) => set({ presets })) },
      });
    },

    checkForUpdates: async (manual) => {
      const { checkUpdate } = await import("@/lib/updates");
      set({ update: { status: "checking" } });
      try {
        const found = await checkUpdate();
        if (!found) {
          set({ update: { status: "none" } });
          return;
        }
        set({ update: { status: "available", version: found.version, notes: found.notes, date: found.date } });
        if (!manual) {
          toast(`Scannix ${found.version} is available`, {
            duration: 12000,
            action: { label: "See what's new", onClick: () => get().openSettings("updates") },
          });
        }
      } catch (e) {
        set({ update: { status: manual ? "error" : "idle", error: String(e) } });
      }
    },

    installUpdate: async () => {
      const { installUpdate } = await import("@/lib/updates");
      const u = get().update;
      set({ update: { ...u, status: "downloading", progress: undefined } });
      try {
        await installUpdate((progress) => set({ update: { ...get().update, progress } }));
      } catch (e) {
        set({ update: { ...u, status: "error", error: String(e) } });
      }
    },
  };
});
