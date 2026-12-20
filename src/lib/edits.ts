import type { CropRect, DetectedRegion, MaskStroke, PageEdits, Point, Redaction } from "@/lib/bindings";

/** Edits with every optional field filled in. */
export interface Edits {
  quarterTurns: number;
  deskewDeg: number;
  crop: Rect | null;
  brightness: number;
  contrast: number;
  gamma: number;
  whiten: boolean;
  /** Revive faded colour, 0 (off) … 1. */
  revive: number;
  /** Clean document: flat white paper, crisp text. */
  cleanDocument: boolean;
  /** Blacked-out areas (fractions of the page before quarter turns). */
  redactions: Redaction[];
  /** Dust & scratch removal, 0 (off) … 1. */
  restore: number;
  /** Brush corrections to what gets fixed. */
  restoreStrokes: MaskStroke[];
  /** Use the AI models (when downloaded) for cracks and the fill. */
  restoreAi: boolean;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export function fullEdits(e: Partial<PageEdits>): Edits {
  const c = e.crop;
  return {
    quarterTurns: e.quarterTurns ?? 0,
    deskewDeg: e.deskewDeg ?? 0,
    crop: c ? { x: c.x ?? 0, y: c.y ?? 0, width: c.width ?? 1, height: c.height ?? 1 } : null,
    brightness: e.brightness ?? 0,
    contrast: e.contrast ?? 0,
    gamma: e.gamma ?? 1,
    whiten: !!e.whiten,
    revive: e.revive ?? 0,
    cleanDocument: !!e.cleanDocument,
    redactions: e.redactions ?? [],
    restore: e.restore ?? 0,
    restoreStrokes: e.restoreStrokes ?? [],
    restoreAi: !!e.restoreAi,
  };
}

export const toPageEdits = (e: Edits): PageEdits => ({ ...e, crop: e.crop as CropRect | null });

/** Tone is untouched. */
export const toneIsNeutral = (e: Edits) => Math.abs(e.brightness) < 1e-3 && Math.abs(e.contrast) < 1e-3 && Math.abs(e.gamma - 1) < 1e-3 && !e.whiten && e.revive < 1e-3 && !e.cleanDocument;

/** Nothing but quarter turns. */
export const isPristine = (e: Edits) => toneIsNeutral(e) && Math.abs(e.deskewDeg) < 0.01 && !e.crop && !e.redactions.length && !restoreIsOn(e);

/** Dust & scratch removal does something. */
export const restoreIsOn = (e: Edits) => e.restore > 1e-3 || e.restoreStrokes.length > 0;

/** A point on the page as shown (after `turns` quarter turns), on the page before them. */
export const pointFromShown = (x: number, y: number, turns: number) => {
  const r = cropFromShown({ x, y, width: 0, height: 0 }, turns);
  return { x: r.x, y: r.y };
};

/** A short, stable key for an image URL: changes whenever the edits do. */
export function editsKey(e: Partial<PageEdits>): string {
  const s = JSON.stringify(fullEdits(e));
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return (h >>> 0).toString(36);
}

/** A black box's area (fractions of the page before quarter turns). */
export const boxOf = (r: Redaction): Rect => ({ x: r.x ?? 0, y: r.y ?? 0, width: r.width ?? 0, height: r.height ?? 0 });

/** A crop given on the straightened page, as seen after `turns` clockwise quarter turns. */
export function cropToShown(c: Rect, turns: number): Rect {
  switch (((turns % 4) + 4) % 4) {
    case 1:
      return { x: 1 - c.y - c.height, y: c.x, width: c.height, height: c.width };
    case 2:
      return { x: 1 - c.x - c.width, y: 1 - c.y - c.height, width: c.width, height: c.height };
    case 3:
      return { x: c.y, y: 1 - c.x - c.width, width: c.height, height: c.width };
    default:
      return c;
  }
}

/** Inverse of `cropToShown`. */
export function cropFromShown(r: Rect, turns: number): Rect {
  return cropToShown(r, 4 - (((turns % 4) + 4) % 4));
}

/** A raw-scan point as seen after `turns` clockwise quarter turns (raw size `w`×`h`). */
export function rawToShown(p: Point, w: number, h: number, turns: number): Point {
  switch (((turns % 4) + 4) % 4) {
    case 1:
      return { x: h - p.y!, y: p.x! };
    case 2:
      return { x: w - p.x!, y: h - p.y! };
    case 3:
      return { x: p.y!, y: w - p.x! };
    default:
      return { x: p.x!, y: p.y! };
  }
}

export function shownToRaw(p: Point, w: number, h: number, turns: number): Point {
  switch (((turns % 4) + 4) % 4) {
    case 1:
      return { x: p.y!, y: h - p.x! };
    case 2:
      return { x: w - p.x!, y: h - p.y! };
    case 3:
      return { x: w - p.y!, y: p.x! };
    default:
      return { x: p.x!, y: p.y! };
  }
}

/** A detected item as a rotated box: centre, size and clockwise screen rotation (degrees). */
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
  rotation: number;
}

export function regionToBox(r: DetectedRegion): Box {
  const c = r.corners.map((p) => ({ x: p.x ?? 0, y: p.y ?? 0 }));
  const d = (a: { x: number; y: number }, b: { x: number; y: number }) => Math.hypot(a.x - b.x, a.y - b.y);
  return {
    x: c.reduce((s, p) => s + p.x, 0) / 4,
    y: c.reduce((s, p) => s + p.y, 0) / 4,
    width: d(c[0], c[1]),
    height: d(c[1], c[2]),
    rotation: (Math.atan2(c[1].y - c[0].y, c[1].x - c[0].x) * 180) / Math.PI,
  };
}

/** Corners clockwise from the box's own top-left. */
export function boxCorners(b: Box): Point[] {
  const a = (b.rotation * Math.PI) / 180;
  const [cos, sin] = [Math.cos(a), Math.sin(a)];
  return [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
  ].map(([sx, sy]) => {
    const dx = (sx * b.width) / 2;
    const dy = (sy * b.height) / 2;
    return { x: b.x + dx * cos - dy * sin, y: b.y + dx * sin + dy * cos };
  });
}
