import { Crop, Eye, Layers, RefreshCw, ScanLine, Settings2, SlidersHorizontal, Square, StopCircle, X } from "lucide-react";
import type { ColorMode, InputSource } from "@/lib/bindings";
import { cn } from "@/lib/utils";
import { useApp, type GroupingKind, type PaperKind } from "@/store";
import { Card, SegTrack, SettingRow, Slider, Switch } from "./controls";

const SOURCE_LABEL: Record<InputSource, string> = { flatbed: "Glass", adf: "Feeder", adfDuplex: "Two-sided" };

const mm = (v: number | null) => Math.round(v ?? 0);

/** Flatbed only: a quick preview to choose part of the glass. */
function PreviewRow() {
  const { previewScan, showPreview, progress, area, setArea, preview, previewOpen } = useApp();
  const canShow = !!preview && !previewOpen;
  const btn =
    "flex h-8 items-center gap-1.5 rounded-lg border border-[var(--hairline)] px-3 text-[12.5px] transition-colors hover:bg-signal-soft disabled:opacity-50";
  return (
    <div className="grid gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <button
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
  return (
    <Card title="Two-sided & batches" icon={<Layers />}>
      {feeder && (
        <SettingRow title="Two-sided on this feeder" hint="Scan the fronts, turn the stack over, scan the backs.">
          <Switch label="Two-sided on this feeder" checked={prefs.manualDuplex} onChange={(v) => setPref("manualDuplex", v)} />
        </SettingRow>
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
      <div className="grid gap-1.5">
        <label className="text-[13px]" htmlFor="grouping">
          Sort pages into documents
        </label>
        <div className="flex gap-2">
          <select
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

function QualityCard() {
  const area = useApp((s) => (s.prefs.source === "flatbed" ? s.area : null));
  const { caps, prefs, setPref } = useApp();
  const src = caps?.sources.find((s) => s.source === prefs.source);
  const dpis = (src?.resolutions ?? [150, 300, 600]).filter((d) => d >= 150).slice(0, 4);
  const modes = src?.colorModes ?? ["color", "grayscale", "blackWhite"];
  return (
    <Card title="Quality" icon={<SlidersHorizontal />}>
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
    </Card>
  );
}

function ScanFooter() {
  const { progress, scan, cancel, prefs, caps } = useApp();
  const area = useApp((s) => (s.prefs.source === "flatbed" ? s.area : null));
  const ready = !!prefs.scannerId && !!caps;
  if (progress) {
    const pct = Math.max(2, Math.round(progress.fraction * 100));
    return (
      <div className="glass-card animate-fade grid gap-2.5 p-3.5" aria-live="polite">
        <div className="flex items-baseline gap-2">
          <span className="eyebrow">{progress.preview ? "Previewing" : progress.passes > 1 ? `Pass ${progress.pass} of ${progress.passes}` : "Scanning"}</span>
          {!progress.preview && <span className="ml-auto font-heading text-xl font-semibold tabular-nums">Page {progress.page}</span>}
        </div>
        <div className="relative h-1.5 overflow-hidden rounded-full bg-foreground/[.08]">
          <div className="h-full rounded-full bg-signal transition-[width] duration-300 ease-out" style={{ width: `${pct}%` }} />
          <div className="animate-shimmer absolute inset-y-0 left-0 w-1/3 bg-gradient-to-r from-transparent via-white/40 to-transparent" />
        </div>
        <button
          type="button"
          onClick={cancel}
          className="flex h-9 items-center justify-center gap-2 rounded-lg border border-[var(--hairline)] text-[13px] transition-colors hover:bg-destructive/10 hover:text-destructive"
        >
          <StopCircle className="size-4" /> Stop
        </button>
        <p className="text-center text-[11px] text-muted-foreground">{progress.preview ? "A preview is never added to your pages." : "Pages already scanned are kept."}</p>
      </div>
    );
  }
  return (
    <button
      type="button"
      onClick={() => void scan()}
      disabled={!ready}
      title="Scan (Ctrl Enter)"
      className={cn(
        "cta-glow flex h-12 shrink-0 items-center justify-center gap-2 rounded-xl bg-primary font-medium text-primary-foreground transition-[filter,opacity] hover:brightness-110 disabled:opacity-50",
      )}
    >
      <ScanLine className="size-5" /> Scan
      {area && <span className="text-[12px] font-normal opacity-85">· {mm(area.widthMm)}×{mm(area.heightMm)} mm</span>}
      <kbd className="ml-1 rounded-[4px] bg-black/15 px-1.5 py-px font-mono text-[10.5px] font-normal">Ctrl ↵</kbd>
    </button>
  );
}

export function Inspector() {
  return (
    <aside className="flex w-[296px] shrink-0 flex-col gap-2">
      <div className="flex items-center gap-1.5 px-1 pt-1">
        <Settings2 className="size-3.5 text-muted-foreground" />
        <h2 className="eyebrow">Scan settings</h2>
      </div>
      <div className="-mr-1 flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto pr-1 pb-1 [&>*:nth-child(2)]:[animation-delay:40ms] [&>*:nth-child(3)]:[animation-delay:80ms]">
        <SourceCard />
        <BatchCard />
        <QualityCard />
      </div>
      <ScanFooter />
    </aside>
  );
}
