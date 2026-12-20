import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Group, Image as KImage, Layer, Rect, Stage } from "react-konva";
import type Konva from "konva";
import { Check, Maximize, Minus, Plus, RotateCcw, RotateCw, Ruler, ScanLine, X } from "lucide-react";
import { cn, pageUrl, plural } from "@/lib/utils";
import { boxOf, cropFromShown, cropToShown, editsKey, fullEdits, pointFromShown, type Rect as FRect } from "@/lib/edits";
import { CropOverlay, RedactOverlay, RestoreOverlay, SplitOverlay } from "./CanvasOverlays";
import { Rulers } from "./Rulers";
import { useApp } from "@/store";
import { PreviewCanvas } from "./PreviewCanvas";
import { useHint } from "./Hint";

const MIN_ZOOM = 0.05;
const MAX_ZOOM = 8;
const PAD = 40;

/** Loads `src`; keeps showing the previous image (and its `meta`) until the new one is ready. */
function useImage<M>(src: string | null, meta: M) {
  const [state, setState] = useState<{ img: HTMLImageElement; meta: M; src: string } | null>(null);
  const metaRef = useRef(meta);
  metaRef.current = meta;
  useEffect(() => {
    if (!src) return setState(null);
    let alive = true;
    const el = new window.Image();
    el.crossOrigin = "anonymous";
    const m = metaRef.current;
    el.onload = () => alive && setState({ img: el, meta: m, src });
    el.src = src;
    return () => {
      alive = false;
    };
  }, [src]);
  return state;
}

function useSize(ref: React.RefObject<HTMLElement | null>) {
  const [size, setSize] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return size;
}

function EmptyState() {
  const { scan, prefs, progress } = useApp();
  return (
    <div className="absolute inset-0 grid place-items-center">
      <div className="animate-rise grid max-w-sm justify-items-center gap-4 text-center">
        <svg width="148" height="112" viewBox="0 0 148 112" aria-hidden className="text-muted-foreground">
          <rect x="30" y="14" width="62" height="82" rx="7" transform="rotate(-9 61 55)" fill="var(--detect)" opacity="0.35" />
          <rect x="52" y="18" width="62" height="82" rx="7" transform="rotate(5 83 59)" fill="var(--card)" stroke="var(--hairline)" />
          <g transform="rotate(5 83 59)" fill="currentColor" opacity="0.35">
            <rect x="61" y="32" width="36" height="4" rx="2" />
            <rect x="61" y="42" width="44" height="3" rx="1.5" />
            <rect x="61" y="50" width="40" height="3" rx="1.5" />
            <rect x="61" y="58" width="44" height="3" rx="1.5" />
          </g>
          <rect x="14" y="56" width="120" height="6" rx="3" fill="var(--signal)" className="animate-breathe" />
        </svg>
        <div className="grid gap-1.5">
          <h2 className="font-heading text-2xl font-semibold text-balance">
            Ready when your <span className="text-signal">pages</span> are.
          </h2>
          <p className="text-sm text-muted-foreground">
            Put photos on the glass or a stack in the feeder, then press Scan. Every scan is stored untouched, exactly as the scanner made it.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void scan()}
          disabled={!prefs.scannerId || !!progress}
          className="cta-glow inline-flex h-10 items-center gap-2 rounded-lg bg-primary px-5 text-sm font-medium text-primary-foreground disabled:opacity-50"
        >
          <ScanLine className="size-4" /> Scan
        </button>
      </div>
    </div>
  );
}

export function PageCanvas() {
  const { session, selectedPage, preview, previewOpen, rotate, draft, cropping, comparing, split, setCropping, commitCrop, cancelSplit, updateItem, setComparing, prefs, setPref, applySplit, working } = useApp();
  const { redacting, redactFound, setRedacting, addRedactions, removeRedactions } = useApp();
  const { restoring, restoreBrush, setRestoring, setRestoreBrush, addRestoreStroke } = useApp();
  const scanning = useApp((s) => !!s.progress);
  const page = session?.pages.find((p) => p.id === selectedPage) ?? null;
  const splitting = !!page && split?.page === page.id && !cropping && !comparing;
  // Comparing and splitting show the scan as it came (only turned); cropping shows it uncropped.
  const mode = !page ? null : comparing || splitting ? "original" : cropping ? "uncropped" : "view";
  const committed = page ? fullEdits(page.edits) : null;
  const loaded = useImage(page && mode ? pageUrl(page.id, mode, editsKey(page.edits)) : null, { tilt: mode === "original" ? 0 : (committed?.deskewDeg ?? 0), mode });
  const img = loaded?.img ?? null;
  // While a tilt slider is dragged, turn the shown image by the difference until the new one arrives.
  const liveTilt = draft && page && draft.page === page.id && loaded && loaded.meta.mode !== "original" ? draft.edits.deskewDeg - loaded.meta.tilt : 0;
  const cropDraft = useRef<FRect | null>(null);
  const [space, setSpace] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const { w, h } = useSize(box);
  const stage = useRef<Konva.Stage>(null);
  const [view, setView] = useState({ scale: 1, x: 0, y: 0 });

  const fit = useCallback(() => {
    if (!img || !w || !h) return;
    const scale = Math.min((w - PAD * 2) / img.width, (h - PAD * 2 - 56) / img.height, 2);
    setView({ scale, x: (w - img.width * scale) / 2, y: (h - 56 - img.height * scale) / 2 });
  }, [img, w, h]);

  useEffect(fit, [fit]);

  const zoomAt = (factor: number, cx = w / 2, cy = h / 2) =>
    setView((v) => {
      const scale = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, v.scale * factor));
      const k = scale / v.scale;
      return { scale, x: cx - (cx - v.x) * k, y: cy - (cy - v.y) * k };
    });

  const onWheel = (e: Konva.KonvaEventObject<WheelEvent>) => {
    e.evt.preventDefault();
    if (e.evt.ctrlKey || e.evt.metaKey) {
      const p = stage.current?.getPointerPosition();
      zoomAt(Math.exp(-e.evt.deltaY * 0.0015), p?.x, p?.y);
    } else {
      setView((v) => ({ ...v, x: v.x - e.evt.deltaX, y: v.y - e.evt.deltaY }));
    }
  };

  // Shortcuts: Ctrl + / Ctrl - / Ctrl 0; Space + drag pans; \ held compares; Enter / Esc for crop and split.
  useEffect(() => {
    const typing = (e: KeyboardEvent) => ["INPUT", "SELECT", "TEXTAREA"].includes((e.target as HTMLElement).tagName);
    const onKey = (e: KeyboardEvent) => {
      if (typing(e) || document.querySelector("[role=dialog]")) return;
      if (e.ctrlKey || e.metaKey) {
        if (e.key === "=" || e.key === "+") (e.preventDefault(), zoomAt(1.25));
        else if (e.key === "-") (e.preventDefault(), zoomAt(0.8));
        else if (e.key === "0") (e.preventDefault(), fit());
        return;
      }
      if (e.key === " " && page && (e.target as HTMLElement).tagName !== "BUTTON") (e.preventDefault(), setSpace(true));
      else if (e.key === "\\" && page && !e.repeat) setComparing(true);
      else if (cropping && e.key === "Enter") (e.preventDefault(), void commitCrop(cropDraft.current));
      else if (cropping && e.key === "Escape") setCropping(false);
      else if (splitting && e.key === "Escape") cancelSplit();
      else if (redacting && (e.key === "Escape" || e.key === "Enter")) setRedacting(false);
      else if (restoring && (e.key === "Escape" || e.key === "Enter")) setRestoring(false);
      else if (restoring && (e.key === "e" || e.key === "E")) setRestoreBrush({ erase: !restoreBrush.erase });
      else if (restoring && e.key === "[") setRestoreBrush({ size: Math.max(0.004, restoreBrush.size / 1.3) });
      else if (restoring && e.key === "]") setRestoreBrush({ size: Math.min(0.06, restoreBrush.size * 1.3) });
    };
    const onUp = (e: KeyboardEvent) => {
      if (e.key === " ") setSpace(false);
      if (e.key === "\\") setComparing(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onUp);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onUp);
    };
  });

  // The crop frame starts at the current crop, or a little inside the page.
  const cropStart: FRect | null =
    cropping && committed ? (committed.crop ? cropToShown(committed.crop, committed.quarterTurns) : { x: 0.04, y: 0.04, width: 0.92, height: 0.92 }) : null;
  useEffect(() => {
    cropDraft.current = cropStart;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [cropping, page?.id]);
  const imgReady = !!img && loaded?.meta.mode === mode;
  // Black boxes and found text, on the page as shown.
  const turns = committed?.quarterTurns ?? 0;
  const found = page && redactFound?.page === page.id ? redactFound.items : [];
  const showRedact = mode === "view" && !draft && (redacting || found.length > 0 || (committed?.redactions.length ?? 0) > 0);

  const rotateHint = useHint("rotate", "top", !!page);

  // What dust & scratch removal fixes, shown while the brush is out.
  const maskUrl = page && restoring && mode === "view" ? pageUrl(page.id, "mask", editsKey(page.edits)) : null;
  const [mask, setMask] = useState<HTMLImageElement | null>(null);
  useEffect(() => {
    if (!maskUrl) return setMask(null);
    const im = new window.Image();
    let live = true;
    im.onload = () => live && setMask(im);
    im.src = maskUrl;
    return () => {
      live = false;
    };
  }, [maskUrl]);

  // 100 % = the page at its real size on a 96 dpi screen.
  const shownWidthInches = page ? (page.edits.quarterTurns % 2 ? page.heightPx : page.widthPx) / page.dpi : 1;
  const zoomPct = img ? Math.round(((view.scale * img.width) / (shownWidthInches * 96)) * 100) : 100;

  return (
    <main ref={box} className="viewport relative min-w-0 flex-1 overflow-hidden rounded-2xl border border-[var(--hairline)]">
      {!page && preview && previewOpen && <PreviewCanvas />}
      {!page && !(preview && previewOpen) && <EmptyState />}
      {page && w > 0 && (
        <Stage
          ref={stage}
          width={w}
          height={h}
          draggable={space || (!cropping && !splitting && !redacting && !restoring)}
          x={view.x}
          y={view.y}
          scaleX={view.scale}
          scaleY={view.scale}
          onWheel={onWheel}
          onDragEnd={(e) => e.target === stage.current && setView((v) => ({ ...v, x: e.target.x(), y: e.target.y() }))}
          className={space ? "cursor-grab active:cursor-grabbing" : cropping || splitting ? "" : "cursor-grab active:cursor-grabbing"}
        >
          <Layer listening={false}>
            {img && (
              <Group x={img.width / 2} y={img.height / 2} offsetX={img.width / 2} offsetY={img.height / 2} rotation={-liveTilt}>
                <Rect width={img.width} height={img.height} fill="black" shadowColor="black" shadowBlur={30 / view.scale} shadowOpacity={0.35} shadowOffsetY={8 / view.scale} />
                <KImage image={img} width={img.width} height={img.height} imageSmoothingEnabled={view.scale < 1.5} />
              </Group>
            )}
          </Layer>
          {imgReady && img && showRedact && committed && (
            <Layer listening={!space}>
              <RedactOverlay
                w={img.width}
                h={img.height}
                scale={view.scale}
                drawing={redacting}
                boxes={committed.redactions.map((r) => ({ id: r.id, r: cropToShown(boxOf(r), turns) }))}
                found={found.map((f) => ({ id: f.id, r: cropToShown(boxOf(f), turns), kind: f.kind }))}
                onDraw={(r) => void addRedactions([{ id: crypto.randomUUID(), ...cropFromShown(r, turns), kind: "manual", text: null }])}
                onRemove={(id) => void removeRedactions([id])}
                onAccept={(id) => void addRedactions(found.filter((f) => f.id === id))}
              />
            </Layer>
          )}
          {imgReady && img && restoring && !draft && committed && (
            <Layer listening={!space}>
              <RestoreOverlay
                w={img.width}
                h={img.height}
                scale={view.scale}
                mask={mask}
                erase={restoreBrush.erase}
                size={restoreBrush.size}
                onStroke={(pts) => {
                  const points: number[] = [];
                  for (let i = 0; i + 1 < pts.length; i += 2) {
                    const p = pointFromShown(pts[i], pts[i + 1], turns);
                    points.push(p.x, p.y);
                  }
                  void addRestoreStroke({ points, radius: restoreBrush.size, erase: restoreBrush.erase });
                }}
              />
            </Layer>
          )}
          {imgReady && img && (cropping || splitting) && (
            <Layer listening={!space}>
              {cropping && cropStart && (
                <CropOverlay key={page.id} w={img.width} h={img.height} scale={view.scale} initial={cropStart} onChange={(r) => (cropDraft.current = r)} />
              )}
              {splitting && split && <SplitOverlay page={page} imgW={img.width} scale={view.scale} items={split.items} onChange={updateItem} />}
            </Layer>
          )}
        </Stage>
      )}
      {page && img && prefs.rulers && !comparing && (
        <Rulers view={view} imgW={img.width} imgH={img.height} mmPerPx={(((committed!.quarterTurns % 2 ? page.heightPx : page.widthPx) / page.dpi) * 25.4 * (mode === "view" && committed!.crop ? (committed!.quarterTurns % 2 ? committed!.crop.height : committed!.crop.width) : 1)) / img.width} />
      )}
      {splitting && split && (
        <div className="animate-rise frost-float absolute bottom-[68px] left-1/2 flex -translate-x-1/2 items-center gap-2 px-3 py-1.5 text-[12.5px] whitespace-nowrap">
          <span className="size-2 rounded-full bg-detect" aria-hidden />
          <span className="pr-1">{plural(split.items.length, "item")} found</span>
          <button type="button" className="flex h-7 items-center gap-1 rounded-md px-2 hover:bg-signal-soft" onClick={cancelSplit}>
            <X className="size-3.5" /> Cancel
          </button>
          <button type="button" disabled={!!working} className="flex h-7 items-center gap-1 rounded-md bg-primary px-2.5 font-medium text-primary-foreground disabled:opacity-60" onClick={() => void applySplit()}>
            <Check className="size-3.5" /> Split into {plural(split.items.length, "page")}
          </button>
        </div>
      )}
      {page && redacting && !comparing && !cropping && (
        <div className="animate-rise frost-float absolute bottom-[68px] left-1/2 flex -translate-x-1/2 items-center gap-2 px-3 py-1.5 text-[12.5px] whitespace-nowrap">
          <span className="size-2 rounded-[2px] bg-foreground" aria-hidden />
          <span className="pr-1">Drag over what to hide · click a box to take it away</span>
          <button type="button" className="flex h-7 items-center gap-1 rounded-md bg-primary px-2.5 font-medium text-primary-foreground" onClick={() => setRedacting(false)}>
            <Check className="size-3.5" /> Done <kbd className="ml-0.5 font-mono text-[10.5px] opacity-80">↵</kbd>
          </button>
        </div>
      )}
      {page && restoring && !comparing && !cropping && (
        <div className="animate-rise frost-float absolute bottom-[68px] left-1/2 flex -translate-x-1/2 items-center gap-1.5 px-2.5 py-1.5 text-[12.5px] whitespace-nowrap">
          <span className="size-2 rounded-full bg-signal" aria-hidden />
          <span className="px-1 text-muted-foreground">Orange gets fixed</span>
          <div role="radiogroup" aria-label="Brush" className="flex rounded-lg bg-[var(--hairline)] p-0.5">
            {([false, true] as const).map((erase) => (
              <button
                key={String(erase)}
                type="button"
                role="radio"
                aria-checked={restoreBrush.erase === erase}
                title={erase ? "Paint over what should stay as scanned (E)" : "Paint over a speck or scratch that was missed (E)"}
                className={cn("h-6 rounded-md px-2 text-[12px] transition-colors", restoreBrush.erase === erase ? "bg-[var(--surface-raised,var(--card))] font-medium shadow-sm" : "text-muted-foreground hover:text-foreground")}
                onClick={() => setRestoreBrush({ erase })}
              >
                {erase ? "Keep" : "Fix"}
              </button>
            ))}
          </div>
          <label className="flex items-center gap-1.5 px-1 text-muted-foreground" title="Brush size ([ and ])">
            <span className="sr-only">Brush size</span>
            <span className="size-1.5 rounded-full bg-current" aria-hidden />
            <input type="range" min={0.004} max={0.06} step={0.002} value={restoreBrush.size} onChange={(e) => setRestoreBrush({ size: Number(e.target.value) })} className="restore-size w-20 accent-[var(--signal)]" aria-label="Brush size" />
            <span className="size-3 rounded-full bg-current" aria-hidden />
          </label>
          <button type="button" className="flex h-7 items-center gap-1 rounded-md bg-primary px-2.5 font-medium text-primary-foreground" onClick={() => setRestoring(false)}>
            <Check className="size-3.5" /> Done <kbd className="ml-0.5 font-mono text-[10.5px] opacity-80">↵</kbd>
          </button>
        </div>
      )}
      {page && (comparing || cropping) && (
        <div className="animate-rise frost-float absolute bottom-[68px] left-1/2 flex -translate-x-1/2 items-center gap-2 px-3 py-1.5 text-[12.5px] whitespace-nowrap">
          {comparing ? (
            <span>Original scan, before clean-up</span>
          ) : (
            <>
              <span className="pr-1">Drag the corners to crop</span>
              <button type="button" className="flex h-7 items-center gap-1 rounded-md px-2 hover:bg-signal-soft" onClick={() => void commitCrop(null)}>
                Whole page
              </button>
              <button type="button" className="flex h-7 items-center gap-1 rounded-md px-2 hover:bg-signal-soft" onClick={() => setCropping(false)}>
                <X className="size-3.5" /> Cancel
              </button>
              <button type="button" className="flex h-7 items-center gap-1 rounded-md bg-primary px-2.5 font-medium text-primary-foreground" onClick={() => void commitCrop(cropDraft.current)}>
                <Check className="size-3.5" /> Crop <kbd className="ml-0.5 font-mono text-[10.5px] opacity-80">↵</kbd>
              </button>
            </>
          )}
        </div>
      )}
      {page && (
        <div className="frost-float absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 p-1">
          <button type="button" className="icon-btn" title="Zoom out (Ctrl −)" aria-label="Zoom out" onClick={() => zoomAt(0.8)}>
            <Minus className="size-4" />
          </button>
          <span className="min-w-12 text-center font-mono text-[12px] tabular-nums">{zoomPct}%</span>
          <button type="button" className="icon-btn" title="Zoom in (Ctrl +)" aria-label="Zoom in" onClick={() => zoomAt(1.25)}>
            <Plus className="size-4" />
          </button>
          <span className="mx-1 h-4 w-px bg-[var(--hairline)]" />
          <button type="button" className="icon-btn" title="Fit to window (Ctrl 0)" aria-label="Fit to window" onClick={fit}>
            <Maximize className="size-4" />
          </button>
          <span className="mx-1 h-4 w-px bg-[var(--hairline)]" />
          <button type="button" className="icon-btn" title="Turn left (Shift R)" aria-label="Turn left" disabled={scanning} onClick={() => void rotate(-1)}>
            <RotateCcw className="size-4" />
          </button>
          <button ref={rotateHint.ref} type="button" className="icon-btn" title="Turn right (R)" aria-label="Turn right" disabled={scanning} onClick={() => void rotate(1)}>
            <RotateCw className="size-4" />
          </button>
          {rotateHint.bubble}
          <span className="mx-1 h-4 w-px bg-[var(--hairline)]" />
          <button type="button" className={"icon-btn" + (prefs.rulers ? " text-signal" : "")} title="Rulers" aria-label="Rulers" aria-pressed={prefs.rulers} onClick={() => setPref("rulers", !prefs.rulers)}>
            <Ruler className="size-4" />
          </button>
          <span className="mx-1 h-4 w-px bg-[var(--hairline)]" />
          <span className="px-2 font-mono text-[11px] whitespace-nowrap text-muted-foreground tabular-nums">
            {page.dpi} dpi · {Math.round((page.widthPx / page.dpi) * 25.4)}×{Math.round((page.heightPx / page.dpi) * 25.4)} mm
          </span>
        </div>
      )}
    </main>
  );
}
