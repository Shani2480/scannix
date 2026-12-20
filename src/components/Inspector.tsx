import { useEffect, useState } from "react";
import { AlertTriangle, ChevronRight, Crop, Eye, FileImage, Layers, PlugZap, RefreshCw, RotateCcw, ScanLine, Settings2, SlidersHorizontal, Sparkles, Square, StopCircle, X } from "lucide-react";
import type { ColorMode, FailReason, InputSource } from "@/lib/bindings";
import { clock, cn, plural } from "@/lib/utils";
import { failTitle, useApp, type GroupingKind, type PaperKind } from "@/store";
import { Card, SegTrack, SettingRow, Slider, Switch } from "./controls";
import { useHint } from "./Hint";
import { PagePanel } from "./PagePanel";

const SOURCE_LABEL: Record<InputSource, string> = { flatbed: "Glass", adf: "Feeder", adfDuplex: "Two-sided" };

const mm = (v: number | null) => Math.round(v ?? 0);
const COLOR_SHORT: Record<ColorMode, string> = { color: "Colour", grayscale: "Grey", blackWhite: "B & W" };
const PAPER_SHORT: Record<PaperKind, string> = { auto: "Auto", a4: "A4", a5: "A5", letter: "Letter", photo10x15: "10×15", custom: "Custom" };

/** Flatbed only: a quick preview to choose part of the glass. */
function PreviewRow() {
  const { previewScan, showPreview, progress, area, setArea, preview, previewOpen } = useApp();
  const canShow = !!preview && !previewOpen;
  const hint = useHint("preview-area", "left", !preview);
  const btn =
    "flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-50";
  return (
    <div className="grid gap-2">
      {hint.bubble}
      <div className="flex flex-wrap items-center gap-2">
        <button
          ref={hint.ref}
          type="button"
          onClick={() => (canShow ? showPreview() : void previewScan())}
          disabled={!!progress}
          title={canShow ? "Show the last preview" : "Preview the glass (Ctrl Shift ↵)"}
          className={btn}
        >
          <Eye className="size-3.5 text-muted-foreground" /> {canShow ? "Show preview" : "Preview"}
        </button>
        {preview && (
          <button type="button" onClick={() => void previewScan()} disabled={!!progress} title="Preview again (Ctrl Shift ↵)" aria-label="Preview again" className={cn(btn, "px-2")}>
            <RefreshCw className="size-3.5 text-muted-foreground" />
          </button>
        )}
        {!preview && <kbd className="font-mono text-[10.5px] text-muted-foreground">Ctrl ⇧ ↵</kbd>}
      </div>
      {area ? (
        <span className="animate-fade flex h-7 w-fit max-w-full items-center gap-1.5 rounded-full bg-signal-soft pr-1 pl-2.5 text-[11.5px]">
          <Crop className="size-3 shrink-0 text-signal" aria-hidden />
          <span className="whitespace-nowrap">
            Scans only <span className="font-mono tabular-nums">{mm(area.widthMm)}×{mm(area.heightMm)} mm</span>
          </span>
          <button type="button" aria-label="Use the whole glass" title="Use the whole glass" onClick={() => setArea(null)} className="grid size-5 shrink-0 place-items-center rounded-full hover:bg-foreground/10">
            <X className="size-3" />
          </button>
        </span>
      ) : (
        <span className="text-[11.5px] leading-snug text-muted-foreground">Preview to scan only part of the glass, such as one photo.</span>
      )}
    </div>
  );
}

function SourceCard() {
  const { caps, prefs, setPref } = useApp();
  const has = (s: InputSource) => !!caps?.sources.some((x) => x.source === s);
  return (
    <Card title="Source" icon={<Square />}>
      <SegTrack<InputSource>
        label="Paper source"
        value={prefs.source}
        onChange={(v) => setPref("source", v)}
        options={(["flatbed", "adf", "adfDuplex"] as InputSource[]).map((s) => ({
          value: s,
          label: SOURCE_LABEL[s],
          disabled: !has(s),
          title: has(s) ? undefined : "This scanner can't turn pages itself.",
        }))}
      />
      {prefs.source === "flatbed" && has("flatbed") && <PreviewRow />}
      {caps && !has("adfDuplex") && has("adf") && prefs.source !== "flatbed" && (
        <small className="text-[11.5px] leading-snug text-muted-foreground">
          This scanner can't turn pages itself. Choose Feeder and switch on two-sided scanning to do it in two passes.
        </small>
      )}
    </Card>
  );
}

function BatchCard() {
  const { prefs, setPref } = useApp();
  const feeder = prefs.source === "adf";
  const duplexHint = useHint("manual-duplex", "left", feeder && !prefs.manualDuplex);
  const separatorHint = useHint("blank-separator", "left", prefs.grouping !== "blankSeparator");
  return (
    <Card title="Two-sided & batches" icon={<Layers />}>
      {duplexHint.bubble}
      {separatorHint.bubble}
      {feeder && (
        <div ref={duplexHint.ref}>
          <SettingRow title="Two-sided on this feeder" hint="Scan the fronts, turn the stack over, scan the backs.">
            <Switch label="Two-sided on this feeder" checked={prefs.manualDuplex} onChange={(v) => setPref("manualDuplex", v)} />
          </SettingRow>
        </div>
      )}
      <SettingRow title="Set blank pages aside" hint="They wait in Skipped blanks.">
        <Switch label="Set blank pages aside" checked={prefs.skipBlanks} onChange={(v) => setPref("skipBlanks", v)} />
      </SettingRow>
      {prefs.skipBlanks && (
        <div className="animate-fade grid gap-1 pl-0.5">
          <span className="text-[11.5px] text-muted-foreground">Counts as blank</span>
          <Slider
            label="Blank page sensitivity"
            value={prefs.sensitivity}
            min={0}
            max={1}
            step={0.05}
            onChange={(v) => setPref("sensitivity", v)}
            format={(v) => (v < 0.34 ? "Empty only" : v < 0.67 ? "Normal" : "Faint too")}
          />
        </div>
      )}
      {prefs.source !== "flatbed" && (
        <SettingRow title="Set possible duplicates aside" hint="A sheet fed twice waits in Possible duplicates.">
          <Switch label="Set possible duplicates aside" checked={prefs.skipDuplicates} onChange={(v) => setPref("skipDuplicates", v)} />
        </SettingRow>
      )}
      <div className="grid gap-1.5">
        <label className="text-[13px]" htmlFor="grouping">
          Sort pages into documents
        </label>
        <div className="flex gap-2">
          <select
            ref={separatorHint.ref}
            id="grouping"
            className="field min-w-0 flex-1"
            value={prefs.grouping}
            onChange={(e) => setPref("grouping", e.target.value as GroupingKind)}
          >
            <option value="activeGroup">All into the selected group</option>
            <option value="everyNPages">New group every few pages</option>
            <option value="blankSeparator">New group at each blank sheet</option>
          </select>
          {prefs.grouping === "everyNPages" && (
            <input
              type="number"
              min={1}
              max={999}
              aria-label="Pages per group"
              value={prefs.everyN}
              onChange={(e) => setPref("everyN", Math.max(1, Number(e.target.value) || 1))}
              className="field w-16 text-center font-mono tabular-nums"
            />
          )}
        </div>
        {prefs.grouping === "blankSeparator" && (
          <small className="text-[11.5px] leading-snug text-muted-foreground">
            Put an empty sheet between documents. In two-sided scans a sheet counts as a separator only when both sides are empty.
          </small>
        )}
      </div>
    </Card>
  );
}

/** Automatic clean-up while scanning. */
function CleanupCard() {
  const { prefs, setPref } = useApp();
  const flatbed = prefs.source === "flatbed";
  return (
    <Card title="Clean-up" icon={<Sparkles />}>
      {flatbed ? (
        <>
          <SettingRow title="Find separate items" hint="After scanning, frame each photo or receipt for splitting.">
            <Switch label="Find separate items" checked={prefs.findItems} onChange={(v) => setPref("findItems", v)} />
          </SettingRow>
          <SettingRow title="Revive photo colour" hint="Photos cut from the glass get their colour back.">
            <Switch label="Revive photo colour" checked={prefs.reviveOnScan} onChange={(v) => setPref("reviveOnScan", v)} />
          </SettingRow>
          <SettingRow title="Clean documents" hint="Documents and receipts cut from the glass get white paper and crisp text.">
            <Switch label="Clean documents" checked={prefs.cleanOnScan} onChange={(v) => setPref("cleanOnScan", v)} />
          </SettingRow>
        </>
      ) : (
        <>
          <SettingRow title="Straighten pages" hint="Fixes pages that went in crooked and trims the edges.">
            <Switch label="Straighten pages" checked={prefs.autoStraighten} onChange={(v) => setPref("autoStraighten", v)} />
          </SettingRow>
          <SettingRow title="Clean documents" hint="White paper and crisp text as the pages arrive.">
            <Switch label="Clean documents" checked={prefs.cleanOnScan} onChange={(v) => setPref("cleanOnScan", v)} />
          </SettingRow>
        </>
      )}
    </Card>
  );
}

function QualityCard() {
  const area = useApp((s) => (s.prefs.source === "flatbed" ? s.area : null));
  const { caps, prefs, setPref } = useApp();
  const src = caps?.sources.find((s) => s.source === prefs.source);
  const dpis = (src?.resolutions ?? [150, 300, 600]).filter((d) => d >= 150).slice(0, 4);
  const modes = src?.colorModes ?? ["color", "grayscale", "blackWhite"];
  const paperLabel = area ? `${mm(area.widthMm)}×${mm(area.heightMm)} mm` : prefs.paper === "auto" ? null : PAPER_SHORT[prefs.paper];
  const summary = [`${prefs.dpi} dpi`, COLOR_SHORT[prefs.colorMode], paperLabel].filter(Boolean).join(" · ");
  const open = prefs.qualityOpen;
  return (
    <Card
      title="Quality"
      icon={<SlidersHorizontal />}
      action={
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? "quality-body" : undefined}
          onClick={() => setPref("qualityOpen", !open)}
          className="-my-1 -mr-1.5 flex h-7 min-w-0 items-center gap-1.5 rounded-[6px] px-1.5 text-[11.5px] font-normal tracking-normal text-muted-foreground normal-case transition-colors hover:bg-signal-soft hover:text-foreground"
        >
          {!open && <span className="truncate tabular-nums">{summary}</span>}
          {open && <span>Hide</span>}
          <ChevronRight className={cn("!size-3.5 shrink-0 transition-transform duration-200", open && "rotate-90")} />
        </button>
      }
    >
      {open && (
      <div id="quality-body" className="animate-fade grid gap-3">
      <div className="grid gap-1.5">
        <span className="text-[11.5px] text-muted-foreground">Resolution (dpi)</span>
        <SegTrack<number> label="Resolution" value={prefs.dpi} onChange={(v) => setPref("dpi", v)} options={dpis.map((d) => ({ value: d, label: <span className="font-mono">{d}</span> }))} />
      </div>
      <div className="grid gap-1.5">
        <span className="text-[11.5px] text-muted-foreground">Colour</span>
        <SegTrack<ColorMode>
          label="Colour mode"
          value={prefs.colorMode}
          onChange={(v) => setPref("colorMode", v)}
          options={(["color", "grayscale", "blackWhite"] as ColorMode[]).map((m) => ({
            value: m,
            label: m === "color" ? "Colour" : m === "grayscale" ? "Grey" : "B & W",
            disabled: !modes.includes(m),
          }))}
        />
      </div>
      <div className="grid gap-1.5">
        <label className="text-[11.5px] text-muted-foreground" htmlFor="paper">
          Paper size
        </label>
        <select
          id="paper"
          className="field disabled:opacity-60"
          value={area ? "area" : prefs.paper}
          disabled={!!area}
          title={area ? "The area chosen on the preview decides the size" : undefined}
          onChange={(e) => setPref("paper", e.target.value as PaperKind)}
        >
          {area && <option value="area">Preview area · {mm(area.widthMm)} × {mm(area.heightMm)} mm</option>}
          <option value="auto">Auto (whole area)</option>
          <option value="a4">A4 · 210 × 297 mm</option>
          <option value="a5">A5 · 148 × 210 mm</option>
          <option value="letter">Letter · 216 × 279 mm</option>
          <option value="photo10x15">Photo · 10 × 15 cm</option>
        </select>
      </div>
      </div>
      )}
    </Card>
  );
}

/** A small determinate ring for the current page (house style: signal arc, soft glow, ticks). */
function Ring({ value, size = 64, indeterminate = false }: { value: number; size?: number; indeterminate?: boolean }) {
  const r = size / 2 - 5;
  const c = 2 * Math.PI * r;
  return (
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="-rotate-90 drop-shadow-[0_0_6px_var(--signal-soft)]" aria-hidden>
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="currentColor" strokeOpacity={0.08} strokeWidth={4} />
      {Array.from({ length: 24 }, (_, i) => {
        const a = (i / 24) * 2 * Math.PI;
        const [r1, r2] = [r - 7, r - (i % 6 ? 8.5 : 10)];
        return <line key={i} x1={size / 2 + r1 * Math.cos(a)} y1={size / 2 + r1 * Math.sin(a)} x2={size / 2 + r2 * Math.cos(a)} y2={size / 2 + r2 * Math.sin(a)} stroke="currentColor" strokeOpacity={0.18} strokeWidth={1} />;
      })}
      <circle
        cx={size / 2}
        cy={size / 2}
        r={r}
        fill="none"
        stroke="var(--signal)"
        strokeWidth={4}
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={indeterminate ? c * 0.72 : c * (1 - Math.max(0.02, value))}
        className={indeterminate ? "animate-sweep origin-center" : "transition-[stroke-dashoffset] duration-500 ease-out"}
        style={indeterminate ? { transformBox: "fill-box" } : undefined}
      />
    </svg>
  );
}

function useNow(active: boolean) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    if (!active) return;
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active]);
  return now;
}

function JobCard() {
  const { progress, cancel } = useApp();
  const now = useNow(!!progress);
  if (!progress) return null;
  const stage = progress.preview ? "Previewing" : progress.passes > 1 ? (progress.pass === 1 ? "Fronts" : "Backs") : "Scanning";
  return (
    <div className="glass-card animate-fade grid gap-3 p-3.5">
      <span className="sr-only" aria-live="polite">
        {progress.preview ? "Previewing" : `Scanning page ${progress.page}${progress.done ? `, ${progress.done} done` : ""}`}
      </span>
      <div className="flex items-center gap-3" aria-hidden>
        <div className="relative grid place-items-center">
          {/* The scanner reports progress within a page only; before the first update it's unknown. */}
          <Ring value={progress.fraction} indeterminate={progress.fraction <= 0} />
          <span className="absolute font-heading text-[19px] font-semibold tabular-nums">{progress.preview ? "" : progress.page}</span>
          {progress.preview && <Eye className="absolute size-5 text-signal" aria-hidden />}
        </div>
        <div className="grid min-w-0 flex-1 gap-1">
          <span className="eyebrow">{progress.passes > 1 ? `${stage} · pass ${progress.pass} of ${progress.passes}` : stage}</span>
          <span className="text-[13px]">
            {progress.preview ? "The whole glass, quickly" : `Page ${progress.page}${progress.done ? ` · ${plural(progress.done, "page")} done` : ""}`}
          </span>
          <span className="w-fit rounded-full bg-foreground/[.06] px-2 py-px font-mono text-[11px] text-muted-foreground tabular-nums">Elapsed {clock(now - progress.startedAt)}</span>
        </div>
      </div>
      <button
        type="button"
        onClick={cancel}
        className="flex h-9 items-center justify-center gap-2 rounded-lg border border-[var(--hairline)] text-[13px] transition-colors hover:bg-destructive/10 hover:text-destructive"
      >
        <StopCircle className="size-4" /> Stop <kbd className="font-mono text-[10.5px] text-muted-foreground">Esc</kbd>
      </button>
      <p className="text-center text-[11px] text-muted-foreground">
        {progress.preview ? "A preview is never added to your pages." : "Pages already scanned are kept. You can step away."}
      </p>
    </div>
  );
}

const FIX: Record<FailReason, string> = {
  paperJam: "Open the feeder cover, gently pull out the stuck sheet, and put the rest of the stack back. Pages scanned before the jam are kept.",
  coverOpen: "Close the scanner's lid or feeder cover, then try again.",
  feederEmpty: "Load the pages into the feeder, then try again. Or switch to the glass.",
  busy: "Someone else may be using it, or it's still finishing a job. Wait a moment, then try again.",
  unreachable: "Check it's switched on and awake, and on the same network as this computer.",
  other: "",
};

function RecoveryCard() {
  const { failure, dismissFailure, refreshScanners, discovering } = useApp();
  if (!failure) return null;
  const tone = failure.reason === "unreachable" || failure.reason === "other" ? "destructive" : "amber";
  const fix = FIX[failure.reason] || `${failure.message.charAt(0).toUpperCase()}${failure.message.slice(1)}.`;
  return (
    <div
      role="alert"
      className={cn(
        "animate-rise grid gap-2.5 rounded-xl border p-3.5",
        tone === "amber" ? "border-amber-500/40 bg-amber-500/[.07]" : "border-destructive/40 bg-destructive/[.06]",
      )}
    >
      <div className="flex items-start gap-2.5">
        <span className={cn("grid size-8 shrink-0 place-items-center rounded-lg", tone === "amber" ? "bg-amber-500/15 text-amber-700 dark:text-amber-300" : "bg-destructive/12 text-destructive")}>
          {failure.reason === "unreachable" ? <PlugZap className="size-4" /> : <AlertTriangle className="size-4" />}
        </span>
        <div className="grid min-w-0 flex-1 gap-0.5">
          <span className="text-[13.5px] font-medium">{failTitle(failure.reason)}</span>
          <p className="text-[12px] leading-snug text-muted-foreground">{fix}</p>
        </div>
        <button type="button" onClick={dismissFailure} aria-label="Dismiss" className="icon-btn -mt-1 -mr-1 size-6">
          <X className="size-3.5" />
        </button>
      </div>
      {failure.reason === "unreachable" && (
          <button
            type="button"
            disabled={discovering}
            onClick={() => void refreshScanners()}
            className="flex h-8 items-center justify-center gap-1.5 rounded-lg border border-[var(--hairline)] text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-60"
          >
            <RefreshCw className={cn("size-3.5", discovering && "animate-spin")} /> Search again
          </button>
      )}
    </div>
  );
}

function ScanFooter() {
  const { progress, scan, prefs, caps, failure } = useApp();
  const area = useApp((s) => (s.prefs.source === "flatbed" ? s.area : null));
  const ready = !!prefs.scannerId && !!caps;
  if (progress) return <JobCard />;
  return (
    <>
      <RecoveryCard />
      <button
        type="button"
        onClick={() => void scan()}
        disabled={!ready}
        title="Scan (Ctrl Enter)"
        className="cta-glow flex h-12 shrink-0 items-center justify-center gap-2 rounded-xl bg-primary font-medium text-primary-foreground transition-[filter,opacity] hover:brightness-110 disabled:opacity-50"
      >
        {failure ? <RotateCcw className="size-5" /> : <ScanLine className="size-5" />} {failure ? "Try again" : "Scan"}
        {area && <span className="text-[12px] font-normal opacity-85">· {mm(area.widthMm)}×{mm(area.heightMm)} mm</span>}
        <kbd className="ml-1 rounded-[4px] bg-black/15 px-1.5 py-px font-mono text-[10.5px] font-normal">Ctrl ↵</kbd>
      </button>
    </>
  );
}

export function Inspector() {
  const { inspectorTab, setInspectorTab, selectedPage } = useApp();
  const tab = selectedPage ? inspectorTab : "scan";
  return (
    <aside className="flex w-[296px] shrink-0 flex-col gap-2">
      <SegTrack
        label="Inspector"
        value={tab}
        onChange={setInspectorTab}
        options={[
          { value: "scan", label: "Scan", icon: <Settings2 className="size-3.5" /> },
          { value: "page", label: "Page", icon: <FileImage className="size-3.5" />, disabled: !selectedPage, title: selectedPage ? "Straighten, crop and clean up this page" : "Select a page first" },
        ]}
      />
      <div
        key={tab}
        className="-mr-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-1 pb-1 [&>*:nth-child(2)]:[animation-delay:40ms] [&>*:nth-child(3)]:[animation-delay:80ms] [&>*:nth-child(4)]:[animation-delay:120ms] [&>*:nth-child(5)]:[animation-delay:160ms]"
      >
        {tab === "scan" ? (
          <>
            <SourceCard />
            <BatchCard />
            <CleanupCard />
            <QualityCard />
          </>
        ) : (
          <PagePanel />
        )}
      </div>
      <ScanFooter />
    </aside>
  );
}
