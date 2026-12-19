import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Group, Image as KImage, Layer, Line, Rect, Shape, Stage, Text, Transformer } from "react-konva";
import type Konva from "konva";
import { Check, Crop, ScanLine } from "lucide-react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { useApp } from "@/store";
import { plural } from "@/lib/utils";
import { useHint } from "./Hint";
import { useCanvasColours } from "./CanvasOverlays";

const PAD = 40;
/** The brief's signal orange; canvas colours can't read CSS variables. */
const SIGNAL = "#FF6200";
const KIND: Record<string, string> = { photo: "Photo", receipt: "Receipt", card: "Card", document: "Document" };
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
  const { preview, area, areaFromItems, setArea, closePreview, previewSkipped, togglePreviewItem, pickAllItems, scanItems, progress } = useApp();
  const colours = useCanvasColours();
  const items = preview?.info.items ?? [];
  const chosen = items.filter((r) => !previewSkipped.includes(r.id));
  /** A drawn area decides the scan; the items step back until one is clicked. */
  const areaMode = !!area && !areaFromItems;
  const [hover, setHover] = useState<string | null>(null);
  const hint = useHint("preview-items", "top", items.length > 0);
  const img = usePreviewImage(preview?.version);
  const box = useRef<HTMLDivElement>(null);
  const { w, h } = useSize(box);
  const rectRef = useRef<Konva.Rect>(null);
  const trRef = useRef<Konva.Transformer>(null);
  const [draft, setDraft] = useState<{ x0: number; y0: number; b: Box; item?: string } | null>(null);
  const draftRef = useRef(draft);
  draftRef.current = draft;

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
    // Start a new selection unless the press is on the current one or its handles. A press on an
    // item that doesn't move picks or leaves out the item; one that moves draws an area.
    if (e.target === rectRef.current || e.target.getParent() === trRef.current) return;
    const p = toImage(e.evt.clientX, e.evt.clientY);
    const item = e.target.hasName("item") ? e.target.id() : undefined;
    setDraft({ x0: p.x, y0: p.y, b: { x: p.x, y: p.y, w: 0, h: 0 }, item });
  };

  // While drawing, follow the pointer anywhere on screen so overshooting the edge is fine.
  const drawing = !!draft;
  const x0 = draft?.x0 ?? 0;
  const y0 = draft?.y0 ?? 0;
  useEffect(() => {
    if (!drawing) return;
    const move = (e: PointerEvent) => {
      const p = toImage(e.clientX, e.clientY);
      setDraft((d) => d && { ...d, b: { x: Math.min(x0, p.x), y: Math.min(y0, p.y), w: Math.abs(p.x - x0), h: Math.abs(p.y - y0) } });
    };
    const up = () => {
      const d = draftRef.current;
      setDraft(null);
      if (!d) return;
      const still = Math.max(d.b.w, d.b.h) * scale < 4;
      if (still && d.item) togglePreviewItem(d.item);
      else commit(d.b);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, { once: true });
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [drawing, x0, y0, scale, ox, oy]);

  /** Arrows move the area 1 mm (Shift 10 mm); Alt+arrows resize; Delete clears; A selects all;
   *  1–9 pick items; Enter scans the picked items. */
  const onKey = (e: React.KeyboardEvent) => {
    const n = Number(e.key);
    if (n >= 1 && n <= items.length && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      return togglePreviewItem(items[n - 1].id);
    }
    if (e.key === "Enter" && chosen.length && !progress && !areaMode) {
      e.preventDefault();
      return void scanItems();
    }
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
          : `Flatbed preview${items.length ? ` with ${plural(items.length, "item")} found, ${chosen.length} picked. Number keys pick items, Enter scans them.` : "."} Drag to choose a scan area, or press A to select the whole glass and then use the arrow keys.`
      }
      onKeyDown={onKey}
    >
      {img && w > 0 && (
        <Stage width={w} height={h} onPointerDown={onDown} className="cursor-crosshair">
          <Layer x={ox} y={oy} scaleX={scale} scaleY={scale}>
            <Rect width={iw} height={ih} fill="black" shadowColor="black" shadowBlur={30 / scale} shadowOpacity={0.35} shadowOffsetY={8 / scale} listening={false} />
            <KImage image={img} width={iw} height={ih} />
            {items.map((r, i) => {
              const on = !previewSkipped.includes(r.id);
              const hot = hover === r.id && !draft;
              const pts = r.corners.flatMap((p) => [(p.x ?? 0) / mmPerPx, (p.y ?? 0) / mmPerPx]);
              // The badge sits on the item's own top-left corner (not its bounding box), clear of its content.
              const c = r.corners.map((p) => ({ x: (p.x ?? 0) / mmPerPx, y: (p.y ?? 0) / mmPerPx }));
              const tl = c.reduce((a, b) => (b.x + b.y < a.x + a.y ? b : a));
              const mid = { x: c.reduce((a, b) => a + b.x, 0) / c.length, y: c.reduce((a, b) => a + b.y, 0) / c.length };
              const toward = Math.hypot(mid.x - tl.x, mid.y - tl.y) || 1;
              const inset = 3 / scale;
              const bx = tl.x + ((mid.x - tl.x) / toward) * inset;
              const by = tl.y + ((mid.y - tl.y) / toward) * inset;
              const label = on ? "Leave out" : "Add back";
              return (
                <Group key={r.id} opacity={draft || areaMode ? 0.4 : 1}>
                  <Line
                    name="item"
                    id={r.id}
                    points={pts}
                    closed
                    stroke={on ? colours.detect : "rgba(255,255,255,0.8)"}
                    strokeWidth={(on ? 2 : 1.5) / scale}
                    dash={on ? undefined : [5 / scale, 4 / scale]}
                    fill={on ? (hot ? colours.detectFillHot : colours.detectFill) : hot ? "rgba(0,0,0,0.2)" : "rgba(0,0,0,0.38)"}
                    onMouseEnter={(e) => {
                      setHover(r.id);
                      e.target.getStage()!.container().style.cursor = "pointer";
                    }}
                    onMouseLeave={(e) => {
                      setHover(null);
                      e.target.getStage()!.container().style.cursor = "crosshair";
                    }}
                  />
                  <Group x={bx} y={by} scaleX={1 / scale} scaleY={1 / scale} listening={false}>
                    <Rect
                      x={-11}
                      y={-11}
                      width={hot ? 22 + label.length * 6.4 + 8 : 22}
                      height={22}
                      cornerRadius={11}
                      fill={on ? colours.detect : "rgba(14,16,19,0.78)"}
                      stroke={on ? colours.ink : "rgba(255,255,255,0.85)"}
                      strokeWidth={1.5}
                    />
                    <Text text={String(i + 1)} x={-11} y={-11} width={22} height={22} align="center" verticalAlign="middle" fontSize={11.5} fontFamily="Geist Mono Variable, monospace" fontStyle="600" fill={on ? colours.ink : "white"} />
                    {hot && <Text text={label} x={12} y={-11} height={22} verticalAlign="middle" fontSize={11.5} fontFamily="Geist Variable, sans-serif" fontStyle="500" fill={on ? colours.ink : "white"} />}
                  </Group>
                </Group>
              );
            })}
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

      {items.length > 0 && (
        <ul className="sr-only" aria-label="Items found on the glass">
          {items.map((r, i) => {
            const on = !previewSkipped.includes(r.id);
            return (
              <li key={r.id}>
                <button type="button" role="checkbox" aria-checked={on} onClick={() => togglePreviewItem(r.id)}>
                  {`${KIND[r.kind] ?? "Item"} ${i + 1}`}
                </button>
              </li>
            );
          })}
        </ul>
      )}

      {hint.bubble}
      <div ref={hint.ref} className="frost-float absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 p-1 text-[12.5px] whitespace-nowrap">
        {items.length > 0 && !areaMode && (
          <>
            <span className="size-2 shrink-0 rounded-full bg-detect ml-2" aria-hidden />
            <span className="px-1.5" aria-live="polite">
              {chosen.length === items.length ? `All ${items.length} picked` : chosen.length ? `${chosen.length} of ${items.length} picked` : "None picked"}
            </span>
            {chosen.length < items.length && (
              <button type="button" className="h-7 rounded-[6px] px-2 text-muted-foreground hover:bg-signal-soft hover:text-foreground" onClick={pickAllItems}>
                Pick all
              </button>
            )}
            {chosen.length > 0 && (
              <button
                type="button"
                disabled={!!progress}
                onClick={() => void scanItems()}
                title="Scan only around the picked items, then cut each one out (Enter)"
                className="flex h-7 items-center gap-1.5 rounded-md bg-primary px-2.5 font-medium whitespace-nowrap text-primary-foreground transition-opacity disabled:opacity-50"
              >
                <ScanLine className="size-3.5" /> {chosen.length === 1 ? "Scan this item" : `Scan these ${chosen.length}`}
              </button>
            )}
            <span className="mx-1 h-4 w-px bg-[var(--hairline)]" aria-hidden />
            <Crop className="mx-1.5 size-4 text-muted-foreground" aria-hidden />
            <span className="px-1 pr-2 text-muted-foreground">Or drag your own area</span>
          </>
        )}
        {(items.length === 0 || areaMode) && (
          <>
            <Crop className="mx-1.5 size-4 text-signal" aria-hidden />
            {sizeLabel ? (
              <>
                <span className="px-1">
                  Scans only <span className="font-mono tabular-nums">{sizeLabel}</span>
                </span>
                <button type="button" className="h-7 rounded-[6px] px-2.5 text-muted-foreground hover:bg-signal-soft hover:text-foreground" onClick={() => setArea(null)}>
                  {items.length ? "Back to the items" : "Use the whole glass"}
                </button>
              </>
            ) : (
              <span className="px-1 pr-2 text-muted-foreground">Drag across the preview to scan only part of the glass. The area stays until you clear it.</span>
            )}
          </>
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
