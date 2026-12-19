import { describe, expect, it } from "vitest";
import { boxCorners, cropFromShown, cropToShown, editsKey, rawToShown, regionToBox, shownToRaw } from "./edits";

const close = (a: number, b: number) => expect(Math.abs(a - b)).toBeLessThan(1e-6);

describe("edits", () => {
  it("maps a crop through every quarter turn and back", () => {
    const c = { x: 0.1, y: 0.2, width: 0.5, height: 0.3 };
    for (const t of [0, 1, 2, 3]) {
      const back = cropFromShown(cropToShown(c, t), t);
      (["x", "y", "width", "height"] as const).forEach((k) => close(back[k], c[k]));
    }
    // A crop at the top-left ends up top-right after one turn clockwise.
    const r = cropToShown({ x: 0, y: 0, width: 0.5, height: 0.25 }, 1);
    expect(r).toEqual({ x: 0.75, y: 0, width: 0.25, height: 0.5 });
  });

  it("maps raw points to the turned page and back", () => {
    for (const t of [0, 1, 2, 3]) {
      const p = shownToRaw(rawToShown({ x: 30, y: 10 }, 200, 100, t), 200, 100, t);
      expect(p).toEqual({ x: 30, y: 10 });
    }
  });

  it("turns regions into boxes and back", () => {
    const box = { x: 100, y: 80, width: 60, height: 40, rotation: -7 };
    const back = regionToBox({ id: "a", corners: boxCorners(box), angleDeg: 7, kind: "photo", confidence: 1 });
    (["x", "y", "width", "height", "rotation"] as const).forEach((k) => close(back[k], box[k]));
  });

  it("changes the image key whenever the edits change", () => {
    expect(editsKey({ quarterTurns: 1 })).toBe(editsKey({ quarterTurns: 1, gamma: 1 }));
    expect(editsKey({ quarterTurns: 1 })).not.toBe(editsKey({ quarterTurns: 1, deskewDeg: 0.5 }));
  });
});
