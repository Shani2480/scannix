import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Image as KImage, Layer, Rect, Stage } from "react-konva";
import type Konva from "konva";
import { Maximize, Minus, Plus, RotateCcw, RotateCw, ScanLine } from "lucide-react";
import { pageUrl } from "@/lib/utils";
import { useApp } from "@/store";
import { PreviewCanvas } from "./PreviewCanvas";
import { useHint } from "./Hint";

const MIN_ZOOM = 0.05;
const MAX_ZOOM = 8;
const PAD = 40;

function useImage(src: string | null) {
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  useEffect(() => {
    if (!src) return setImg(null);
    let alive = true;
    const el = new window.Image();
    el.crossOrigin = "anonymous";
    el.onload = () => alive && setImg(el);
    el.src = src;
    return () => {
      alive = false;
    };
  }, [src]);
  return img;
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
  const { session, selectedPage, preview, previewOpen, rotate } = useApp();
  const scanning = useApp((s) => !!s.progress);
  const page = session?.pages.find((p) => p.id === selectedPage) ?? null;
  const img = useImage(page ? pageUrl(page.id, "view", page.edits.quarterTurns) : null);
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

  // Shortcuts: Ctrl + / Ctrl - / Ctrl 0.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || (e.target as HTMLElement).tagName === "INPUT") return;
      if (e.key === "=" || e.key === "+") (e.preventDefault(), zoomAt(1.25));
      else if (e.key === "-") (e.preventDefault(), zoomAt(0.8));
      else if (e.key === "0") (e.preventDefault(), fit());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const rotateHint = useHint("rotate", "top", !!page);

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
          draggable
          x={view.x}
          y={view.y}
          scaleX={view.scale}
          scaleY={view.scale}
          onWheel={onWheel}
          onDragEnd={(e) => e.target === stage.current && setView((v) => ({ ...v, x: e.target.x(), y: e.target.y() }))}
          className="cursor-grab active:cursor-grabbing"
        >
          <Layer listening={false}>
            {img && (
              <>
                <Rect width={img.width} height={img.height} fill="black" shadowColor="black" shadowBlur={30 / view.scale} shadowOpacity={0.35} shadowOffsetY={8 / view.scale} />
                <KImage image={img} width={img.width} height={img.height} imageSmoothingEnabled={view.scale < 1.5} />
              </>
            )}
          </Layer>
        </Stage>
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
          <span className="px-2 font-mono text-[11px] whitespace-nowrap text-muted-foreground tabular-nums">
            {page.dpi} dpi · {Math.round((page.widthPx / page.dpi) * 25.4)}×{Math.round((page.heightPx / page.dpi) * 25.4)} mm
          </span>
        </div>
      )}
    </main>
  );
}
