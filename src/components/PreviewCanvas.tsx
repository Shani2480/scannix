import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Image as KImage, Layer, Rect, Shape, Stage, Transformer } from "react-konva";
import type Konva from "konva";
import { Check, Crop } from "lucide-react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useApp } from "@/store";

const PAD = 40;
/** The brief's signal orange; canvas colours can't read CSS variables. */
const SIGNAL = "#FF6200";
const MIN_MM = 5;

interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

function usePreviewImage(version: number | undefined) {
  const [img, setImg] = useState<HTMLImageElement | null>(null);
  useEffect(() => {
    if (!version) return setImg(null);
    let alive = true;
    const el = new window.Image();
    el.crossOrigin = "anonymous";
    el.onload = () => alive && setImg(el);
    el.src = `${convertFileSrc("preview", "scannix")}?v=${version}`;
    return () => {
      alive = false;
    };
  }, [version]);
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

/** The flatbed preview with a selection the next flatbed scan is limited to. */
export function PreviewCanvas() {
  const { preview, area, setArea, closePreview } = useApp();
  const img = usePreviewImage(preview?.version);
  const box = useRef<HTMLDivElement>(null);
  const { w, h } = useSize(box);
  const rectRef = useRef<Konva.Rect>(null);
  const trRef = useRef<Konva.Transformer>(null);
  const [draft, setDraft] = useState<{ x0: number; y0: number; b: Box } | null>(null);

  const iw = img?.width ?? 1;
  const ih = img?.height ?? 1;
  const mmPerPx = preview ? (preview.info.widthMm ?? 216) / iw : 1;
  const scale = img && w ? Math.min((w - PAD * 2) / iw, (h - PAD * 2 - 56) / ih) : 1;
  const ox = (w - iw * scale) / 2;
  const oy = (h - 56 - ih * scale) / 2;

  const toBox = useCallback(
    (a: typeof area): Box | null => (a ? { x: (a.xMm ?? 0) / mmPerPx, y: (a.yMm ?? 0) / mmPerPx, w: (a.widthMm ?? 0) / mmPerPx, h: (a.heightMm ?? 0) / mmPerPx } : null),
    [mmPerPx],
  );
  const commit = (b: Box) => {
    const c = clampBox(b, iw, ih);
    if (c.w * mmPerPx < MIN_MM || c.h * mmPerPx < MIN_MM) return;
    const r = (v: number) => Math.round(v * mmPerPx * 10) / 10;
    setArea({ xMm: r(c.x), yMm: r(c.y), widthMm: r(c.w), heightMm: r(c.h) });
  };

  const sel = draft?.b ?? toBox(area);

  useEffect(() => {
    if (trRef.current && rectRef.current && !draft) {
      trRef.current.nodes([rectRef.current]);
      trRef.current.getLayer()?.batchDraw();
    }
  }, [area, draft, img]);

  /** Client coordinates → image pixels, clamped to the glass. */
  const toImage = (clientX: number, clientY: number) => {
    const r = box.current!.getBoundingClientRect();
    return { x: Math.min(iw, Math.max(0, (clientX - r.left - ox) / scale)), y: Math.min(ih, Math.max(0, (clientY - r.top - oy) / scale)) };
  };

  const onDown = (e: Konva.KonvaEventObject<PointerEvent>) => {
    // Start a new selection unless the press is on the current one or its handles.
    if (e.target === rectRef.current || e.target.getParent() === trRef.current) return;
    const p = toImage(e.evt.clientX, e.evt.clientY);
    setDraft({ x0: p.x, y0: p.y, b: { x: p.x, y: p.y, w: 0, h: 0 } });
  };

  // While drawing, follow the pointer anywhere on screen so overshooting the edge is fine.
  const drawing = !!draft;
  const x0 = draft?.x0 ?? 0;
  const y0 = draft?.y0 ?? 0;
  useEffect(() => {
    if (!drawing) return;
    const move = (e: PointerEvent) => {
      const p = toImage(e.clientX, e.clientY);
      setDraft({ x0, y0, b: { x: Math.min(x0, p.x), y: Math.min(y0, p.y), w: Math.abs(p.x - x0), h: Math.abs(p.y - y0) } });
    };
    const up = () => setDraft((d) => (d && commit(d.b), null));
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, { once: true });
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [drawing, x0, y0, scale, ox, oy]);

  /** Arrows move the area 1 mm (Shift 10 mm); Alt+arrows resize; Delete clears; A selects all. */
  const onKey = (e: React.KeyboardEvent) => {
    const step = (e.shiftKey ? 10 : 1) / mmPerPx;
    const dirs: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    const cur = toBox(area);
    if (e.key in dirs) {
      e.preventDefault();
      e.stopPropagation();
      const [dx, dy] = dirs[e.key];
      const b = cur ?? { x: iw * 0.1, y: ih * 0.1, w: iw * 0.8, h: ih * 0.8 };
      if (e.altKey) commit({ ...b, w: b.w + dx * step, h: b.h + dy * step });
      else commit({ ...b, x: Math.min(iw - b.w, Math.max(0, b.x + dx * step)), y: Math.min(ih - b.h, Math.max(0, b.y + dy * step)) });
    } else if ((e.key === "Delete" || e.key === "Backspace") && area) {
      e.preventDefault();
      e.stopPropagation();
      setArea(null);
    } else if (e.key.toLowerCase() === "a" && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      commit({ x: 0, y: 0, w: iw, h: ih });
    }
  };

  const fromNode = (n: Konva.Rect): Box => {
    const b = { x: n.x(), y: n.y(), w: n.width() * n.scaleX(), h: n.height() * n.scaleY() };
    n.scale({ x: 1, y: 1 });
    return b;
  };

  if (!preview) return null;
  const sizeLabel = area ? `${Math.round(area.widthMm ?? 0)} × ${Math.round(area.heightMm ?? 0)} mm` : null;
  const where = area ? `, ${Math.round(area.xMm ?? 0)} mm from the left and ${Math.round(area.yMm ?? 0)} mm from the top` : "";

  return (
    <div
      ref={box}
      className="absolute inset-0 outline-none focus-visible:ring-[3px] focus-visible:ring-[var(--ring)] focus-visible:ring-inset"
      tabIndex={0}
      role="group"
      aria-roledescription="scan area selector"
      aria-label={
        sizeLabel
          ? `Scan area ${sizeLabel}${where}. Arrow keys move it, Alt with arrows resizes, Delete uses the whole glass.`
          : "Flatbed preview. Drag to choose a scan area, or press A to select the whole glass and then use the arrow keys."
      }
      onKeyDown={onKey}
    >
      {img && w > 0 && (
        <Stage width={w} height={h} onPointerDown={onDown} className="cursor-crosshair">
          <Layer x={ox} y={oy} scaleX={scale} scaleY={scale}>
            <Rect width={iw} height={ih} fill="black" shadowColor="black" shadowBlur={30 / scale} shadowOpacity={0.35} shadowOffsetY={8 / scale} listening={false} />
            <KImage image={img} width={iw} height={ih} />
            {sel && (
              <>
                {/* Dim what's outside the selection: one shape with a hole, so there are no seams. */}
                <Shape
                  listening={false}
                  fill="rgba(0,0,0,0.45)"
                  sceneFunc={(ctx, shape) => {
                    ctx.beginPath();
                    ctx.rect(0, 0, iw, ih);
                    ctx.rect(sel.x, sel.y, sel.w, sel.h);
                    ctx.closePath();
                    ctx._context.fillStyle = "rgba(0,0,0,0.45)";
                    ctx._context.fill("evenodd");
                    void shape;
                  }}
                />
                <Rect
                  ref={rectRef}
                  x={sel.x}
                  y={sel.y}
                  width={sel.w}
                  height={sel.h}
                  stroke={SIGNAL}
                  strokeWidth={2 / scale}
                  dash={draft ? [6 / scale, 4 / scale] : undefined}
                  fill="rgba(255,98,0,0.06)"
                  draggable={!draft}
                  dragBoundFunc={(pos) => {
                    // pos is in stage pixels.
                    const bw = sel.w * scale;
                    const bh = sel.h * scale;
                    return { x: Math.min(ox + iw * scale - bw, Math.max(ox, pos.x)), y: Math.min(oy + ih * scale - bh, Math.max(oy, pos.y)) };
                  }}
                  onDragEnd={(e) => commit(fromNode(e.target as Konva.Rect))}
                  onTransformEnd={(e) => commit(fromNode(e.target as Konva.Rect))}
                  onMouseEnter={(e) => (e.target.getStage()!.container().style.cursor = "move")}
                  onMouseLeave={(e) => (e.target.getStage()!.container().style.cursor = "crosshair")}
                />
                {!draft && (
                  <Transformer
                    ref={trRef}
                    rotateEnabled={false}
                    keepRatio={false}
                    flipEnabled={false}
                    borderEnabled={false}
                    anchorSize={9}
                    anchorCornerRadius={2}
                    anchorStroke={SIGNAL}
                    anchorFill="white"
                    ignoreStroke
                    boundBoxFunc={(old, nb) => {
                      // Boxes here are in stage pixels.
                      const inside = nb.x >= ox - 0.5 && nb.y >= oy - 0.5 && nb.x + nb.width <= ox + iw * scale + 0.5 && nb.y + nb.height <= oy + ih * scale + 0.5;
                      const big = nb.width / scale * mmPerPx >= MIN_MM && nb.height / scale * mmPerPx >= MIN_MM;
                      return inside && big ? nb : old;
                    }}
                  />
                )}
              </>
            )}
          </Layer>
        </Stage>
      )}

      <div className="absolute top-4 left-4 flex items-center gap-2">
        <span className="frost-float eyebrow px-2.5 py-1">Preview</span>
      </div>
      <button
        type="button"
        onClick={closePreview}
        className="frost-float absolute top-4 right-4 flex h-8 items-center gap-1.5 px-3 text-[12.5px] hover:bg-signal-soft"
        title="Back to your pages (Esc)"
      >
        <Check className="size-3.5 text-signal" /> Done
      </button>

      <div className="frost-float absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 p-1 text-[12.5px]">
        <Crop className="mx-1.5 size-4 text-signal" aria-hidden />
        {sizeLabel ? (
          <>
            <span className="px-1">
              Scans only <span className="font-mono tabular-nums">{sizeLabel}</span>
            </span>
            <button type="button" className="h-7 rounded-[6px] px-2.5 text-muted-foreground hover:bg-signal-soft hover:text-foreground" onClick={() => setArea(null)}>
              Use the whole glass
            </button>
          </>
        ) : (
          <span className="px-1 pr-2 text-muted-foreground">Drag across the preview to scan only part of the glass. The area stays until you clear it.</span>
        )}
      </div>
    </div>
  );
}

function clampBox(b: Box, iw: number, ih: number): Box {
  const x = Math.max(0, Math.min(iw, b.x));
  const y = Math.max(0, Math.min(ih, b.y));
  return { x, y, w: Math.max(0, Math.min(iw - x, b.w)), h: Math.max(0, Math.min(ih - y, b.h)) };
}
