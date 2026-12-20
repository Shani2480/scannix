import { useEffect, useRef, useState } from "react";
import { Circle, Group, Image as KImage, Line, Rect, Shape, Text, Transformer } from "react-konva";
import type Konva from "konva";
import type { DetectedRegion, PageDocument } from "@/lib/bindings";
import { boxCorners, rawToShown, regionToBox, shownToRaw, type Box, type Rect as FRect } from "@/lib/edits";

/** Konva can't read CSS variables: the detection cyan and signal orange, per theme. */
export function useCanvasColours() {
  const read = () => document.documentElement.classList.contains("dark");
  const [dark, setDark] = useState(read);
  useEffect(() => {
    const mo = new MutationObserver(() => setDark(read()));
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => mo.disconnect();
  }, []);
  return dark ? { detect: "#4fd0f0", detectFill: "rgba(79,208,240,0.10)", detectFillHot: "rgba(79,208,240,0.2)", signal: "#ff7a2a", ink: "#0e1013" } : { detect: "#1688bd", detectFill: "rgba(22,136,189,0.10)", detectFillHot: "rgba(22,136,189,0.2)", signal: "#ff6200", ink: "#ffffff" };
}

/** "2  −7.0°": the item number, and its tilt when it has one. */
const badge = (i: number, angle: number | null) =>
  `${i + 1}${angle && Math.abs(angle) >= 0.1 ? `  ${angle > 0 ? "+" : "−"}${Math.abs(angle).toFixed(1)}°` : ""}`;

/** Darken everything but `hole` (image pixels). */
function Shade({ w, h, hole }: { w: number; h: number; hole: FRect }) {
  return (
    <Shape
      listening={false}
      fill="rgba(8,10,14,0.55)"
      sceneFunc={(ctx, shape) => {
        ctx.beginPath();
        ctx.rect(-w * 4, -h * 4, w * 9, h * 9);
        ctx.rect(hole.x + hole.width, hole.y, -hole.width, hole.height); // counter-clockwise = hole
        ctx.closePath();
        ctx.fillShape(shape);
      }}
    />
  );
}

/**
 * Crop frame over the uncropped page (`w`×`h` image pixels). Works in fractions so the parent
 * can save it straight away.
 */
export function CropOverlay({ w, h, scale, initial, onChange }: { w: number; h: number; scale: number; initial: FRect; onChange: (r: FRect) => void }) {
  const rect = useRef<Konva.Rect>(null);
  const tr = useRef<Konva.Transformer>(null);
  const colours = useCanvasColours();
  const [r, setR] = useState(() => ({ x: initial.x * w, y: initial.y * h, width: initial.width * w, height: initial.height * h }));
  useEffect(() => {
    if (rect.current && tr.current) tr.current.nodes([rect.current]);
  }, []);
  const push = (n: { x: number; y: number; width: number; height: number }) => {
    setR(n);
    onChange({ x: n.x / w, y: n.y / h, width: n.width / w, height: n.height / h });
  };
  const clampBox = (b: { x: number; y: number; width: number; height: number }) => {
    const x = Math.max(0, Math.min(b.x, w - 8));
    const y = Math.max(0, Math.min(b.y, h - 8));
    return { x, y, width: Math.max(8, Math.min(b.width, w - x)), height: Math.max(8, Math.min(b.height, h - y)) };
  };
  const px = 1 / scale;
  return (
    <>
      <Shade w={w} h={h} hole={r} />
      {/* Rule-of-thirds guides. */}
      <Shape
        listening={false}
        stroke="rgba(255,255,255,0.45)"
        strokeWidth={px}
        sceneFunc={(ctx, shape) => {
          ctx.beginPath();
          for (const f of [1 / 3, 2 / 3]) {
            ctx.moveTo(r.x + r.width * f, r.y);
            ctx.lineTo(r.x + r.width * f, r.y + r.height);
            ctx.moveTo(r.x, r.y + r.height * f);
            ctx.lineTo(r.x + r.width, r.y + r.height * f);
          }
          ctx.strokeShape(shape);
        }}
      />
      <Rect
        ref={rect}
        {...r}
        stroke="white"
        strokeWidth={1.5 * px}
        shadowColor="black"
        shadowBlur={6 * px}
        shadowOpacity={0.5}
        draggable
        dragBoundFunc={function (this: Konva.Node, pos) {
          // `pos` is absolute; keep the frame on the page.
          const t = this.getLayer()!.getAbsoluteTransform().copy().invert();
          const p = t.point(pos);
          const q = { x: Math.max(0, Math.min(p.x, w - r.width)), y: Math.max(0, Math.min(p.y, h - r.height)) };
          return this.getLayer()!.getAbsoluteTransform().point(q);
        }}
        onDragMove={(e) => push({ ...r, x: e.target.x(), y: e.target.y() })}
        onTransformEnd={() => {
          const n = rect.current!;
          const b = clampBox({ x: n.x(), y: n.y(), width: n.width() * n.scaleX(), height: n.height() * n.scaleY() });
          n.scale({ x: 1, y: 1 });
          n.position({ x: b.x, y: b.y });
          n.size({ width: b.width, height: b.height });
          push(b);
        }}
        onTransform={() => {
          const n = rect.current!;
          setR({ x: n.x(), y: n.y(), width: n.width() * n.scaleX(), height: n.height() * n.scaleY() });
        }}
      />
      <Transformer
        ref={tr}
        rotateEnabled={false}
        keepRatio={false}
        flipEnabled={false}
        ignoreStroke
        anchorSize={11}
        anchorCornerRadius={6}
        anchorFill="white"
        anchorStroke={colours.signal}
        anchorStrokeWidth={2}
        borderEnabled={false}
        boundBoxFunc={(old, b) => {
          // Absolute coordinates: compare with the page edges in screen space.
          const layer = rect.current?.getLayer();
          if (!layer) return b;
          const t = layer.getAbsoluteTransform();
          const tl = t.point({ x: 0, y: 0 });
          const br = t.point({ x: w, y: h });
          if (b.width < 24 || b.height < 24) return old;
          if (b.x < tl.x - 0.5 || b.y < tl.y - 0.5 || b.x + b.width > br.x + 0.5 || b.y + b.height > br.y + 0.5) return old;
          return b;
        }}
      />
    </>
  );
}

/**
 * Frames for items found on the page. The canvas shows the scan turned by `page.edits.quarterTurns`
 * and scaled to `imgW` pixels wide; regions are in raw-scan pixels.
 */
export function SplitOverlay({
  page,
  imgW,
  scale,
  items,
  onChange,
}: {
  page: PageDocument;
  imgW: number;
  scale: number;
  items: DetectedRegion[];
  onChange: (id: string, corners: DetectedRegion["corners"]) => void;
}) {
  const colours = useCanvasColours();
  const turns = page.edits.quarterTurns;
  const shownW = turns % 2 ? page.heightPx : page.widthPx;
  const k = imgW / shownW; // raw px → image px
  const [selected, setSelected] = useState<string | null>(null);
  const nodes = useRef<Record<string, Konva.Rect | null>>({});
  const tr = useRef<Konva.Transformer>(null);
  useEffect(() => {
    const n = selected ? nodes.current[selected] : null;
    tr.current?.nodes(n ? [n] : []);
  }, [selected, items]);

  const toBox = (r: DetectedRegion): Box =>
    regionToBox({ ...r, corners: r.corners.map((p) => rawToShown(p, page.widthPx, page.heightPx, turns)).map((p) => ({ x: p.x! * k, y: p.y! * k })) });
  const fromBox = (b: Box) => boxCorners(b).map((p) => shownToRaw({ x: p.x! / k, y: p.y! / k }, page.widthPx, page.heightPx, turns));
  const px = 1 / scale;

  return (
    <>
      {items.map((r, i) => {
        const b = toBox(r);
        const commit = (n: Konva.Rect) => {
          const nb: Box = { x: n.x(), y: n.y(), width: n.width() * n.scaleX(), height: n.height() * n.scaleY(), rotation: n.rotation() };
          n.scale({ x: 1, y: 1 });
          onChange(r.id, fromBox(nb));
        };
        return (
          <Group key={r.id}>
            <Rect
              ref={(n) => {
                nodes.current[r.id] = n;
              }}
              x={b.x}
              y={b.y}
              width={b.width}
              height={b.height}
              offsetX={b.width / 2}
              offsetY={b.height / 2}
              rotation={b.rotation}
              stroke={colours.detect}
              strokeWidth={(selected === r.id ? 2.5 : 1.75) * px}
              fill={colours.detectFill}
              dash={selected === r.id ? undefined : [7 * px, 4 * px]}
              draggable
              onMouseDown={() => setSelected(r.id)}
              onTap={() => setSelected(r.id)}
              onDragEnd={(e) => commit(e.target as Konva.Rect)}
              onTransformEnd={(e) => commit(e.target as Konva.Rect)}
              onMouseEnter={(e) => (e.target.getStage()!.container().style.cursor = "move")}
              onMouseLeave={(e) => (e.target.getStage()!.container().style.cursor = "")}
            />
            <Group x={b.x} y={b.y} rotation={b.rotation} listening={false}>
              <Group x={-b.width / 2} y={-b.height / 2 - 24 * px}>
                <Rect width={(badge(i, r.angleDeg).length * 6.9 + 14) * px} height={19 * px} cornerRadius={9.5 * px} fill={colours.detect} />
                <Text
                  text={badge(i, r.angleDeg)}
                  x={7 * px}
                  y={4.5 * px}
                  fontSize={11 * px}
                  fontFamily="Geist Mono Variable, monospace"
                  fontStyle="600"
                  fill={colours.ink}
                />
              </Group>
            </Group>
          </Group>
        );
      })}
      <Transformer
        ref={tr}
        keepRatio={false}
        flipEnabled={false}
        ignoreStroke
        anchorSize={10}
        anchorCornerRadius={5}
        anchorFill="white"
        anchorStroke={colours.detect}
        anchorStrokeWidth={2}
        borderStroke={colours.detect}
        rotateAnchorOffset={26}
        rotationSnaps={[0, 90, 180, 270]}
        rotationSnapTolerance={2}
      />
    </>
  );
}

const KIND_SHORT: Record<string, string> = { bsn: "BSN", iban: "IBAN", email: "Email", phone: "Phone", birthDate: "Date of birth", manual: "" };

/**
 * Black boxes on the page as shown (`w`×`h` image pixels). Drag on the page to draw a box; click
 * a box to take it away. Suggestions (sensitive text found) show dashed: click one to black it
 * out. Boxes and suggestions come in fractions of the shown page.
 */
export function RedactOverlay({
  w,
  h,
  scale,
  drawing,
  boxes,
  found,
  onDraw,
  onRemove,
  onAccept,
}: {
  w: number;
  h: number;
  scale: number;
  drawing: boolean;
  boxes: { id: string; r: FRect }[];
  found: { id: string; r: FRect; kind: string }[];
  onDraw: (r: FRect) => void;
  onRemove: (id: string) => void;
  onAccept: (id: string) => void;
}) {
  const colours = useCanvasColours();
  const [drag, setDrag] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  const [hot, setHot] = useState<string | null>(null);
  const px = (r: FRect) => ({ x: r.x * w, y: r.y * h, width: r.width * w, height: r.height * h });
  const at = (e: Konva.KonvaEventObject<MouseEvent>) => {
    const p = e.target.getStage()?.getRelativePointerPosition();
    return p ? { x: Math.max(0, Math.min(w, p.x)), y: Math.max(0, Math.min(h, p.y)) } : null;
  };
  const line = 1.5 / scale;
  const cursor = (c: string) => (e: Konva.KonvaEventObject<MouseEvent>) => {
    const el = e.target.getStage()?.container();
    if (el) el.style.cursor = c;
  };
  return (
    <Group>
      {/* The page itself catches the drag that draws a new box. */}
      <Rect
        width={w}
        height={h}
        listening={drawing}
        onMouseEnter={cursor("crosshair")}
        onMouseLeave={cursor("")}
        onMouseDown={(e) => {
          e.cancelBubble = true;
          const p = at(e);
          if (p) setDrag({ x0: p.x, y0: p.y, x1: p.x, y1: p.y });
        }}
        onMouseMove={(e) => {
          if (!drag) return;
          const p = at(e);
          if (p) setDrag({ ...drag, x1: p.x, y1: p.y });
        }}
        onMouseUp={() => {
          if (!drag) return;
          const r = { x: Math.min(drag.x0, drag.x1), y: Math.min(drag.y0, drag.y1), width: Math.abs(drag.x1 - drag.x0), height: Math.abs(drag.y1 - drag.y0) };
          setDrag(null);
          if (r.width * scale > 6 && r.height * scale > 6) onDraw({ x: r.x / w, y: r.y / h, width: r.width / w, height: r.height / h });
        }}
      />
      {boxes.map((b) => (
        <Rect
          key={b.id}
          {...px(b.r)}
          fill={hot === b.id ? "rgba(255,98,0,0.28)" : "rgba(0,0,0,0)"}
          stroke={hot === b.id ? colours.signal : undefined}
          strokeWidth={line}
          onMouseEnter={(e) => (setHot(b.id), cursor("pointer")(e))}
          onMouseLeave={(e) => (setHot(null), cursor(drawing ? "crosshair" : "")(e))}
          onClick={() => onRemove(b.id)}
        />
      ))}
      {found.map((f) => {
        const r = px(f.r);
        const label = KIND_SHORT[f.kind] ?? "";
        return (
          <Group key={f.id} onMouseEnter={(e) => (setHot(f.id), cursor("pointer")(e))} onMouseLeave={(e) => (setHot(null), cursor(drawing ? "crosshair" : "")(e))} onClick={() => onAccept(f.id)}>
            <Rect {...r} fill={hot === f.id ? "rgba(255,98,0,0.32)" : "rgba(255,98,0,0.14)"} stroke={colours.signal} strokeWidth={line} dash={[5 / scale, 3 / scale]} />
            {label && (
              <>
                <Rect x={r.x} y={r.y - 17 / scale} width={(label.length * 6.4 + 10) / scale} height={15 / scale} fill={colours.signal} cornerRadius={3 / scale} />
                <Text x={r.x + 5 / scale} y={r.y - 14.5 / scale} text={label} fontSize={10.5 / scale} fontStyle="600" fill="#ffffff" listening={false} />
              </>
            )}
          </Group>
        );
      })}
      {drag && (
        <Rect
          x={Math.min(drag.x0, drag.x1)}
          y={Math.min(drag.y0, drag.y1)}
          width={Math.abs(drag.x1 - drag.x0)}
          height={Math.abs(drag.y1 - drag.y0)}
          fill="rgba(0,0,0,0.85)"
          stroke={colours.signal}
          strokeWidth={line}
          listening={false}
        />
      )}
    </Group>
  );
}

/** Dust & scratch brush: what gets fixed shows in orange; paint to add, or erase to keep. */
export function RestoreOverlay({
  w,
  h,
  scale,
  mask,
  erase,
  size,
  onStroke,
}: {
  w: number;
  h: number;
  scale: number;
  mask: HTMLImageElement | null;
  erase: boolean;
  /** Brush radius as a fraction of the page's shorter side. */
  size: number;
  onStroke: (points: number[]) => void;
}) {
  const colours = useCanvasColours();
  const [pts, setPts] = useState<number[] | null>(null);
  const [hover, setHover] = useState<{ x: number; y: number } | null>(null);
  const r = size * Math.min(w, h);
  const at = (e: Konva.KonvaEventObject<MouseEvent>) => {
    const p = e.target.getStage()?.getRelativePointerPosition();
    return p ? { x: Math.max(0, Math.min(w, p.x)), y: Math.max(0, Math.min(h, p.y)) } : null;
  };
  const stroke = erase ? "rgba(255,255,255,0.55)" : "rgba(255,98,0,0.6)";
  return (
    <Group>
      {mask && <KImage image={mask} width={w} height={h} listening={false} opacity={0.85} />}
      {pts && <Line points={pts} stroke={stroke} strokeWidth={r * 2} lineCap="round" lineJoin="round" listening={false} />}
      {hover && <Circle x={hover.x} y={hover.y} radius={r} stroke={erase ? colours.ink : colours.signal} strokeWidth={1.5 / scale} dash={erase ? [4 / scale, 3 / scale] : undefined} listening={false} />}
      <Rect
        width={w}
        height={h}
        onMouseEnter={(e) => {
          const el = e.target.getStage()?.container();
          if (el) el.style.cursor = "none";
        }}
        onMouseLeave={(e) => {
          const el = e.target.getStage()?.container();
          if (el) el.style.cursor = "";
          setHover(null);
        }}
        onMouseDown={(e) => {
          e.cancelBubble = true;
          const p = at(e);
          if (p) setPts([p.x, p.y, p.x + 0.01, p.y]);
        }}
        onMouseMove={(e) => {
          const p = at(e);
          if (!p) return;
          setHover(p);
          if (pts) {
            const [lx, ly] = pts.slice(-2);
            // A point every few screen pixels is plenty.
            if (Math.hypot(p.x - lx, p.y - ly) * scale > 3) setPts([...pts, p.x, p.y]);
          }
        }}
        onMouseUp={() => {
          if (!pts) return;
          const norm = pts.map((v, i) => (i % 2 ? v / h : v / w));
          setPts(null);
          onStroke(norm);
        }}
      />
    </Group>
  );
}
