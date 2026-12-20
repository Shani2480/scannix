import { useEffect, useState, type ReactNode } from "react";
import {
  AlertCircle,
  Bookmark,
  Check,
  BookmarkPlus,
  Download,
  ExternalLink,
  Keyboard,
  Loader2,
  Lock,
  Palette,
  Plus,
  RefreshCw,
  ScanLine,
  Search,
  SlidersHorizontal,
  ScanText,
  Sparkles,
  Trash2,
  Wand2,
  X,
} from "lucide-react";
import type { WorkflowPreset } from "@/lib/bindings";
import { releaseNotes } from "@/lib/releaseNotes";
import { HINTS } from "@/lib/hints";
import { cn } from "@/lib/utils";
import { presetMatches, useApp, type Glass, type SettingsSection } from "@/store";
import { Modal } from "./Modal";
import { useHint } from "./Hint";
import { LookPicker, SegTrack, SettingRow, Switch } from "./controls";

const SECTIONS: { id: SettingsSection; label: string; icon: ReactNode; title: string; intro: string; keywords: string }[] = [
  { id: "appearance", label: "Appearance", icon: <Palette className="size-4" />, title: "Appearance", intro: "How Scannix looks. Changes apply at once.", keywords: "theme dark light glass transparency look" },
  { id: "scanning", label: "Scanning", icon: <SlidersHorizontal className="size-4" />, title: "Scanning", intro: "Presets and optional smart features.", keywords: "preset presets ai models smart split deskew straighten crop items ocr text tesseract language" },
  { id: "scanners", label: "Scanners", icon: <ScanLine className="size-4" />, title: "Scanners", intro: "Scanners Scannix found, the ones you added by address, and the scanner's own buttons.", keywords: "scanner network usb sane address ip forget add button buttons press" },
  { id: "hints", label: "Feature hints", icon: <Sparkles className="size-4" />, title: "Feature hints", intro: "Small “New: …” notes that point out features you may not know yet.", keywords: "hints tips new help" },
  { id: "updates", label: "Updates & about", icon: <Download className="size-4" />, title: "Updates & about", intro: "Version, what's new, and new releases.", keywords: "update version release notes about license" },
];

function AppearancePage() {
  const { prefs, setPref, softwareRendering } = useApp();
  return (
    <div className="settings-grid">
      <section className="settings-card wide">
        <h4>Theme</h4>
        <LookPicker value={prefs.theme} onChange={(v) => setPref("theme", v)} />
      </section>
      <section className="settings-card wide">
        <h4>Glass effects</h4>
        <SegTrack<Glass>
          label="Glass effects"
          value={prefs.glass}
          onChange={(v) => setPref("glass", v)}
          options={[
            { value: "auto", label: "Auto" },
            { value: "full", label: "Full" },
            { value: "reduced", label: "Reduced" },
            { value: "opaque", label: "Opaque" },
          ]}
        />
        <p>
          Frosted bars and menus let the page show through softly. Auto follows your system's transparency setting
          {softwareRendering ? " and uses reduced glass, because this session draws without the graphics card." : "."}
        </p>
      </section>
    </div>
  );
}

function PresetLine({ p, current }: { p: WorkflowPreset; current: boolean }) {
  const { renamePreset, deletePreset, applyPreset } = useApp();
  const [name, setName] = useState(p.name);
  const commit = () => {
    if (name.trim() && name.trim() !== p.name) void renamePreset(p, name.trim());
    else setName(p.name);
  };
  return (
    <li className="flex items-center gap-2 rounded-[8px] border border-[var(--hairline)] py-1 pr-1 pl-2.5">
      <Bookmark className={cn("size-3.5 shrink-0", current ? "text-signal" : "text-muted-foreground")} />
      <input
        value={name}
        onChange={(e) => setName(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        aria-label={`Preset name: ${p.name}`}
        maxLength={60}
        className="h-7 min-w-0 flex-1 rounded-[6px] border border-transparent bg-transparent px-1.5 text-[13px] hover:border-[var(--hairline)] focus:border-[var(--hairline)] focus:bg-foreground/[.05]"
      />
      <span className="hidden font-mono text-[10.5px] text-muted-foreground sm:block">
        {p.scan.dpi} dpi · {p.scan.source === "flatbed" ? "glass" : p.scan.source === "adf" ? "feeder" : "two-sided"}
      </span>
      {current ? (
        <span className="rounded-full bg-signal-soft px-2 py-0.5 text-[11px]">In use</span>
      ) : (
        <button type="button" onClick={() => applyPreset(p)} className="h-7 rounded-[6px] px-2 text-[12px] text-muted-foreground transition-colors hover:bg-signal-soft hover:text-foreground">
          Use
        </button>
      )}
      <button type="button" onClick={() => void deletePreset(p)} aria-label={`Delete preset ${p.name}`} className="icon-btn size-7 hover:!text-destructive">
        <Trash2 className="size-3.5" />
      </button>
    </li>
  );
}

function ScanningPage() {
  const { presets, prefs, savePreset, setPref, ocr } = useApp();
  const [name, setName] = useState("");
  return (
    <div className="settings-grid">
      <section className="settings-card wide">
        <h4>
          <Bookmark className="size-4 text-signal" /> Presets
        </h4>
        <p>A preset remembers the source, quality, blank-page and grouping choices. Pick one from the top bar. Edit a name to rename it.</p>
        <ul className="grid gap-1.5">
          {presets.map((p) => (
            <PresetLine key={p.id} p={p} current={presetMatches(p, prefs)} />
          ))}
        </ul>
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) void savePreset(name).then(() => setName(""));
          }}
        >
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Name for the current settings" aria-label="New preset name" maxLength={60} className="field min-w-0 flex-1" />
          <button type="submit" disabled={!name.trim()} className="flex h-9 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-50">
            <BookmarkPlus className="size-3.5 text-signal" /> Save as preset
          </button>
        </form>
      </section>
      <section className="settings-card">
        <h4>
          <Sparkles className="size-4 text-[var(--detect)]" /> Clean-up while scanning
        </h4>
        <SettingRow title="Straighten pages" hint="Fixes feeder pages that went in crooked and trims the edges as they arrive.">
          <Switch label="Straighten pages" checked={prefs.autoStraighten} onChange={(v) => setPref("autoStraighten", v)} />
        </SettingRow>
        <SettingRow title="Find items on the glass" hint="After a glass scan, frame each photo or receipt for splitting.">
          <Switch label="Find items on the glass" checked={prefs.findItems} onChange={(v) => setPref("findItems", v)} />
        </SettingRow>
        <SettingRow title="Clean documents" hint="Cleans feeder pages, and documents and receipts cut from the glass, as they arrive.">
          <Switch label="Clean documents" checked={prefs.cleanOnScan} onChange={(v) => setPref("cleanOnScan", v)} />
        </SettingRow>
        <SettingRow title="Revive photo colour" hint="Revives the colour of photos cut from the glass. Undo it per photo.">
          <Switch label="Revive photo colour" checked={prefs.reviveOnScan} onChange={(v) => setPref("reviveOnScan", v)} />
        </SettingRow>
      </section>
      <section className="settings-card">
        <h4>
          <ScanText className="size-4 text-[var(--detect)]" /> Reading text
        </h4>
        {ocr ? (
          <>
            <p>Uses Tesseract on this computer; nothing is uploaded.</p>
            {ocr.languages.length > 0 ? (
              <label className="grid gap-1.5 text-[13px]">
                Language of your pages
                <select
                  className="field font-mono"
                  value={prefs.ocrLanguage && ocr.languages.includes(prefs.ocrLanguage) ? prefs.ocrLanguage : (ocr.languages.find((l) => l === "eng") ?? ocr.languages[0])}
                  onChange={(e) => setPref("ocrLanguage", e.target.value)}
                >
                  {ocr.languages.map((l) => (
                    <option key={l} value={l}>
                      {l}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p>No text languages are installed yet: add one such as tesseract-data-eng.</p>
            )}
            <p>{ocr.orientation ? "Turn upright is available." : "Install tesseract-data-osd to turn pages upright automatically."}</p>
          </>
        ) : (
          <p>Install Tesseract (with a language such as tesseract-data-eng) to read text from pages. It runs on this computer.</p>
        )}
      </section>
      <AiCard />
    </div>
  );
}

const mb = (bytes: number) => `${Math.round(bytes / 1e6)} MB`;

/** Optional AI models: photo restore (crack finder and fill), downloaded once, run on this computer. */
function AiCard() {
  const { settings, setAiModels, aiStatus, aiProgress, downloadAi, cancelAiDownload, removeAi } = useApp();
  const hint = useHint("ai-restore", "left", !settings.aiModels);
  const st = aiStatus?.state ?? "off";
  const pct = aiProgress ? Math.round((aiProgress.done / Math.max(1, aiProgress.total)) * 100) : 0;
  return (
    <section className="settings-card wide">
      {hint.bubble}
      <SettingRow
        title={
          <span ref={hint.ref} className="flex items-center gap-2 font-heading text-[14px] font-semibold">
            <Wand2 className="size-4 text-[var(--detect)]" /> Optional AI models
          </span>
        }
        hint="Photo restore: finds cracks, tears and scratches on old photos and fills them in realistically. Downloaded once (about 100 MB) and run on this computer; your photos are never uploaded. Off: nothing is downloaded."
      >
        <Switch label="Optional AI models" checked={settings.aiModels} onChange={(v) => void setAiModels(v)} />
      </SettingRow>
      {settings.aiModels && (
        <div className="animate-rise grid gap-2 rounded-xl border border-[var(--hairline)] p-3" aria-live="polite">
          <div className="flex items-center gap-2.5">
            <span className="text-[13px]">Photo restore</span>
            {st === "ready" && (
              <span className="flex items-center gap-1 rounded-full bg-signal-soft px-2 py-px text-[11px]">
                <Check className="size-3 text-signal" /> Ready
              </span>
            )}
            <span className="ml-auto flex items-center gap-2">
              {st === "absent" && (
                <button type="button" className="flex h-8 items-center gap-1.5 rounded-lg bg-primary px-3 text-[12.5px] font-medium text-primary-foreground" onClick={() => void downloadAi()}>
                  <Download className="size-3.5" /> Download · {aiStatus?.state === "absent" ? mb(aiStatus.bytes ?? 0) : ""}
                </button>
              )}
              {st === "failed" && (
                <button type="button" className="flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] hover:bg-signal-soft" onClick={() => void downloadAi()}>
                  <RefreshCw className="size-3.5" /> Try again
                </button>
              )}
              {st === "downloading" && (
                <button type="button" className="flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-[12.5px] text-muted-foreground hover:bg-signal-soft hover:text-foreground" onClick={cancelAiDownload}>
                  <X className="size-3.5" /> Cancel
                </button>
              )}
              {st === "ready" && (
                <button type="button" className="flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-[12.5px] text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive" onClick={() => void removeAi()}>
                  <Trash2 className="size-3.5" /> Remove
                </button>
              )}
            </span>
          </div>
          {st === "downloading" && (
            <div className="grid gap-1">
              <div className="h-1.5 overflow-hidden rounded-full bg-[var(--hairline)]" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label="Downloading photo restore">
                <div className="h-full rounded-full bg-signal transition-[width] duration-300" style={{ width: `${pct}%` }} />
              </div>
              <span className="font-mono text-[11px] text-muted-foreground">{aiProgress ? `${mb(aiProgress.done)} of ${mb(aiProgress.total)}` : "Starting…"}</span>
            </div>
          )}
          {st === "failed" && aiStatus?.state === "failed" && <p className="text-[12px] text-destructive">{aiStatus.message}</p>}
          <p className="text-[11.5px] leading-snug text-muted-foreground">
            {st === "ready" ? "Turn on AI in Dust & scratches (Page panel) for any photo. " : ""}
            Models: crack finder from Microsoft's “Bringing Old Photos Back to Life” and MI-GAN fill by Picsart AI Research, both MIT licensed, checked against their published fingerprints.
          </p>
        </div>
      )}
    </section>
  );
}

function ScannersPage() {
  const { scanners, saved, removeScanner, setAddScannerOpen, refreshScanners, discovering, saneNote, prefs } = useApp();
  const savedIds = new Set(saved.map((s) => s.id));
  return (
    <div className="settings-grid">
      <section className="settings-card wide">
        <div className="flex items-center gap-2">
          <h4>Scanners</h4>
          <button type="button" disabled={discovering} onClick={() => void refreshScanners()} className="ml-auto flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-[12.5px] text-muted-foreground transition-colors hover:bg-signal-soft hover:text-foreground disabled:opacity-60">
            {discovering ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} Search again
          </button>
          <button type="button" onClick={() => setAddScannerOpen(true)} className="flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft">
            <Plus className="size-3.5 text-signal" /> Add by address…
          </button>
        </div>
        <ul className="grid gap-1.5">
          {scanners.map((s) => (
            <li key={s.id} className="flex items-center gap-2.5 rounded-[8px] border border-[var(--hairline)] px-3 py-2">
              <div className="grid min-w-0 flex-1">
                <span className="truncate text-[13px]">
                  {s.name}
                  {s.id === prefs.scannerId && <span className="ml-2 rounded-full bg-signal-soft px-2 py-px text-[10.5px]">In use</span>}
                </span>
                <span className="truncate font-mono text-[11px] text-muted-foreground">
                  {s.transport === "mock" ? "Virtual scanner" : [s.transport === "escl" ? "eSCL" : "SANE", s.address].filter(Boolean).join(" · ")}
                  {s.duplicateOf ? " · same scanner, other connection" : ""}
                </span>
              </div>
              {savedIds.has(s.id) && (
                <button type="button" onClick={() => void removeScanner(s.id)} className="flex h-7 items-center gap-1 rounded-[6px] px-2 text-[12px] text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive">
                  <X className="size-3.5" /> Forget
                </button>
              )}
            </li>
          ))}
        </ul>
        {saneNote && <p>USB scanners that need a driver aren't available: {saneNote}.</p>}
      </section>
      <ButtonsCard />
    </div>
  );
}

/** Scan with a press of the scanner's own button. */
function ButtonsCard() {
  const { prefs, setPref, presets, buttonSupport, syncButtons, scanners } = useApp();
  const scanner = scanners.find((s) => s.id === prefs.scannerId);
  const hint = useHint("scanner-buttons", "left", !prefs.buttonScan);
  const network = scanner?.transport === "escl" && !scanner.address?.startsWith("USB");
  const status = !prefs.buttonScan
    ? null
    : !scanner
      ? "Choose a scanner first."
      : buttonSupport?.state === "listening"
        ? buttonSupport.destination
          ? `Listening to ${scanner.name}. On the scanner, press Scan and choose “${buttonSupport.destination}” as where to send it.`
          : `Listening to ${scanner.name}. Press its Scan button to scan into a new document.`
        : buttonSupport?.state === "noButtons"
          ? network
            ? `${scanner.name} didn't answer as a WS-Scan scanner, so its Scan button can't reach Scannix. Some scanners only send scans to their maker's app.`
            : `${scanner.name} doesn't tell Scannix about its buttons. Many USB scanners do; this one's driver doesn't.`
          : buttonSupport?.state === "scanbd"
            ? "scanbd is running on this computer and already handles the scanner's buttons, so Scannix stays out of its way."
            : buttonSupport?.state === "failed"
              ? `Couldn't listen to the buttons: ${buttonSupport.message}`
              : "Checking the scanner…";
  return (
    <section className="settings-card wide">
      <h4>
        <Keyboard className="size-4 text-[var(--detect)]" /> Scanner buttons
      </h4>
      {hint.bubble}
      <SettingRow
        title={<span ref={hint.ref}>Scan when the scanner's button is pressed</span>}
        hint={network ? "While Scannix is open. For a network scanner, Scannix listens on your local network for the scanner's message, and only accepts it from that scanner." : "While Scannix is open. Each press scans into a new document."}
      >
        <Switch
          label="Scan when the scanner's button is pressed"
          checked={prefs.buttonScan}
          onChange={(v) => {
            setPref("buttonScan", v);
            void syncButtons();
          }}
        />
      </SettingRow>
      {prefs.buttonScan && (
        <div className="animate-rise grid gap-2 border-l-2 border-[var(--hairline)] pl-3">
          <SettingRow title="Scan with" hint="A preset, or whatever is set in the Scan panel at that moment.">
            <select className="field w-auto min-w-40" aria-label="Scan with" value={prefs.buttonPreset ?? ""} onChange={(e) => setPref("buttonPreset", e.target.value || null)}>
              <option value="">Current settings</option>
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </SettingRow>
          {status && (
            <p className="flex items-start gap-1.5" role="status">
              {buttonSupport?.state === "listening" && <span className="mt-1.5 size-2 shrink-0 animate-breathe rounded-full bg-[var(--detect)]" aria-hidden />}
              {status}
            </p>
          )}
        </div>
      )}
    </section>
  );
}

function HintsPage() {
  const { settings, updateSettings } = useApp();
  const seen = settings.dismissedHints.filter((id) => HINTS.some((h) => h.id === id)).length;
  return (
    <div className="settings-grid">
      <section className="settings-card wide">
        <SettingRow title="Show feature hints" hint="One at a time, next to the feature. Tap a hint to put it away for good.">
          <Switch label="Show feature hints" checked={settings.hintsEnabled} onChange={(v) => updateSettings({ hintsEnabled: v })} />
        </SettingRow>
      </section>
      <section className="settings-card wide">
        <div className="flex items-center gap-3">
          <div className="grid flex-1 gap-0.5">
            <h4>Hints you've seen</h4>
            <p>
              {seen} of {HINTS.length} put away.
            </p>
          </div>
          <button
            type="button"
            disabled={!seen}
            onClick={() => updateSettings({ dismissedHints: [], hintsEnabled: true })}
            className="flex h-9 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-50"
          >
            <RefreshCw className="size-3.5" /> Show them again
          </button>
        </div>
        <div className="flex h-1.5 gap-1" aria-hidden>
          {HINTS.map((h) => (
            <span key={h.id} className={cn("flex-1 rounded-full", settings.dismissedHints.includes(h.id) ? "bg-signal" : "bg-foreground/[.08]")} />
          ))}
        </div>
      </section>
    </div>
  );
}

function UpdatesPage() {
  const { version, update, checkForUpdates, installUpdate, settings, updateSettings, demo } = useApp();
  const [selfUpdate, setSelfUpdate] = useState<boolean | null>(null);
  useEffect(() => {
    void import("@/lib/updates").then((m) => m.canSelfUpdate().then(setSelfUpdate));
  }, []);
  const checking = update.status === "checking";
  return (
    <div className="settings-grid">
      <section className="settings-card wide relative overflow-hidden">
        <span className="pointer-events-none absolute -top-16 -right-12 size-48 rounded-full bg-signal opacity-[.08] blur-3xl" aria-hidden />
        <div className="flex items-center gap-4">
          <div className="grid gap-0.5">
            <span className="eyebrow">Installed</span>
            <span className="font-heading text-[34px] leading-none font-semibold tabular-nums">{version}</span>
          </div>
          <div className="ml-auto grid justify-items-end gap-1.5">
            <button
              type="button"
              disabled={checking || update.status === "downloading" || demo}
              onClick={() => void checkForUpdates(true)}
              className="flex h-9 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-60"
            >
              {checking ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />} Check for updates
            </button>
            <span className="text-[11.5px] text-muted-foreground" aria-live="polite">
              {update.status === "none" && "You have the newest version."}
              {checking && "Looking…"}
            </span>
          </div>
        </div>
        {update.status === "error" && (
          <div role="alert" className="animate-rise flex items-center gap-2.5 rounded-xl border border-destructive/30 bg-destructive/[.06] px-3 py-2.5 text-[12.5px]">
            <AlertCircle className="size-4 shrink-0 text-destructive" />
            <span className="flex-1">{update.error}</span>
            <button type="button" onClick={() => void checkForUpdates(true)} className="h-7 rounded-[6px] px-2.5 text-[12px] transition-colors hover:bg-foreground/[.06]">
              Try again
            </button>
          </div>
        )}
        {(update.status === "available" || update.status === "downloading") && (
          <div className="animate-rise grid gap-2.5 rounded-xl border border-signal/40 bg-signal-soft p-3.5">
            <div className="flex items-baseline gap-2">
              <span className="font-heading text-[16px] font-semibold">Scannix {update.version} is available</span>
              {update.date && <span className="ml-auto font-mono text-[11px] text-muted-foreground">{update.date}</span>}
            </div>
            {update.notes && <p className="whitespace-pre-line text-[12.5px] leading-snug text-foreground/80">{update.notes}</p>}
            {update.status === "downloading" ? (
              <div className="grid gap-1.5">
                <div className="h-1.5 overflow-hidden rounded-full bg-foreground/[.08]">
                  <div className={cn("h-full rounded-full bg-signal transition-[width] duration-500", update.progress === undefined && "animate-breathe w-1/3")} style={update.progress !== undefined ? { width: `${Math.max(2, update.progress * 100)}%` } : undefined} />
                </div>
                <span className="text-[11.5px] text-muted-foreground">Downloading… Scannix restarts by itself when it's done. Your pages are kept.</span>
              </div>
            ) : selfUpdate === false ? (
              <div className="flex items-center gap-3">
                <p className="flex-1 text-[12px] text-muted-foreground">Scannix was installed as a package, so your system's software updater installs it, or get it from the download page.</p>
                <button type="button" onClick={() => void import("@/lib/updates").then((m) => m.openReleasePage())} className="flex h-9 items-center gap-1.5 rounded-lg bg-primary px-4 text-[13px] font-medium text-primary-foreground">
                  <ExternalLink className="size-3.5" /> Download page
                </button>
              </div>
            ) : (
              <button type="button" onClick={() => void installUpdate()} className="cta-glow flex h-10 w-fit items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground">
                <Download className="size-4" /> Install and restart
              </button>
            )}
          </div>
        )}
        <SettingRow title="Check when Scannix starts" hint="Only asks GitHub whether there is a newer version. Nothing installs without you.">
          <Switch label="Check when Scannix starts" checked={settings.checkUpdates} onChange={(v) => updateSettings({ checkUpdates: v })} />
        </SettingRow>
      </section>
      <section className="settings-card wide">
        <h4>What's new</h4>
        <div className="grid max-h-[240px] gap-4 overflow-y-auto pr-1">
          {releaseNotes.map((r) => (
            <div key={r.version} className="grid gap-1.5">
              <div className="flex items-baseline gap-2">
                <span className="font-heading text-[14px] font-semibold">{r.version}</span>
                <span className="font-mono text-[10.5px] text-muted-foreground">{r.date}</span>
              </div>
              <ul className="grid gap-1 text-[12.5px] leading-snug text-muted-foreground">
                {r.notes.map((n) => (
                  <li key={n} className="flex gap-2">
                    <span className="mt-[7px] size-1 shrink-0 rounded-full bg-signal" />
                    {n}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </section>
      <section className="settings-card wide">
        <p>Scannix is free software under the GNU GPL, version 3 or later. It works offline, and your scans never leave this computer.</p>
        <p className="text-[12px] text-muted-foreground">
          Optional photo restore uses the crack finder from Microsoft's “Bringing Old Photos Back to Life” (MIT) and MI-GAN by Picsart AI Research (MIT), run with ONNX Runtime (MIT). MI-GAN learned from the Places365 research photo collection.
        </p>
      </section>
    </div>
  );
}

export function SettingsDialog() {
  const { settingsSection, openSettings, closeSettings, version, saved, update } = useApp();
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = SECTIONS.filter((s) => !q || s.label.toLowerCase().includes(q) || s.keywords.includes(q));
  const current = SECTIONS.find((s) => s.id === settingsSection) ?? SECTIONS[0];
  return (
    <Modal open={!!settingsSection} onClose={closeSettings} labelledBy="settings-title" className="h-[min(640px,calc(100vh-48px))] w-full max-w-[940px] overflow-hidden p-0">
      <div className="settings h-full">
        <aside className="settings-nav min-h-0">
          <label className="settings-search">
            <Search className="size-3.5 shrink-0" />
            <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search settings" aria-label="Search settings" className="min-w-0 flex-1 bg-transparent text-[12.5px] text-foreground outline-none placeholder:text-muted-foreground" />
          </label>
          <nav aria-label="Settings sections" className="grid gap-0.5">
            {shown.map((s) => (
              <button key={s.id} type="button" data-autofocus={s.id === current.id ? "" : undefined} className="settings-item text-[13px]" aria-current={s.id === current.id ? "page" : undefined} onClick={() => openSettings(s.id)}>
                {s.icon}
                {s.label}
                {s.id === "scanners" && saved.length > 0 && <span className="count">{saved.length}</span>}
                {s.id === "updates" && update.status === "available" && <span className="ml-auto size-1.5 rounded-full bg-signal" aria-label="Update available" />}
              </button>
            ))}
            {!shown.length && <p className="px-2.5 py-2 text-[12px] text-muted-foreground">Nothing matches “{query}”.</p>}
          </nav>
          <div className="settings-notice mt-auto">
            <Lock className="size-3.5 shrink-0" />
            <span>
              Your scans stay on this computer. <span className="font-mono">v{version}</span>
            </span>
          </div>
        </aside>
        <section className="settings-main min-h-0 overflow-y-auto">
          <header className="flex items-start gap-3">
            <div className="grid flex-1 gap-1">
              <h2 id="settings-title">{current.title}</h2>
              <p className="text-[13px] text-muted-foreground">{current.intro}</p>
            </div>
            <button type="button" onClick={closeSettings} aria-label="Close settings" title="Close (Esc)" className="icon-btn -mt-1 -mr-3">
              <X className="size-4" />
            </button>
          </header>
          <div key={current.id} className="animate-rise">
            {current.id === "appearance" && <AppearancePage />}
            {current.id === "scanning" && <ScanningPage />}
            {current.id === "scanners" && <ScannersPage />}
            {current.id === "hints" && <HintsPage />}
            {current.id === "updates" && <UpdatesPage />}
          </div>
        </section>
      </div>
    </Modal>
  );
}

