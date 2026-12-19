import { describe, expect, it } from "vitest";
import type { WorkflowPreset } from "@/lib/bindings";
import { DEFAULT_PREFS, prefsFromPreset, presetMatches } from "@/store";
import { HINTS, pickHint } from "./hints";
import { clock, newerThan } from "./utils";

const preset = (over: Partial<WorkflowPreset> = {}): WorkflowPreset => ({
  id: "00000000-0000-0000-0000-000000000001",
  name: "Tax receipts",
  scan: { source: "adf", dpi: 300, colorMode: "grayscale", paper: { kind: "auto" }, area: null, preview: false },
  duplex: { kind: "off" },
  blank: { skipBlanks: true, sensitivity: 0.5 },
  grouping: { kind: "blankSeparator" },
  ai: { enabled: false, autoStraighten: true, splitMultiple: false, autoEnhance: false, splitGrouping: "sameGroup" } as WorkflowPreset["ai"],
  export: {
    format: "pdf",
    mode: "perGroup",
    pdf: { pageSize: { kind: "auto" }, compression: "jpeg", jpegQuality: 85, ocrTextLayer: false, bookmarksPerGroup: true },
    quality: 90,
    filenameTemplate: "{group}",
  },
  ...over,
});

describe("versions", () => {
  it("compares semver numerically", () => {
    expect(newerThan("0.10.0", "0.9.9")).toBe(true);
    expect(newerThan("0.3.0", "0.3.0")).toBe(false);
    expect(newerThan("0.2.1", "0.3.0")).toBe(false);
    expect(newerThan("1.0.0", "0.99.0")).toBe(true);
  });

  it("formats elapsed time", () => {
    expect(clock(7_400)).toBe("0:07");
    expect(clock(84_000)).toBe("1:24");
    expect(clock(3_729_000)).toBe("1:02:09");
  });
});

describe("feature hints", () => {
  it("shows the first hint in priority order that is on screen and not dismissed", () => {
    expect(pickHint(["undo", "preview-area"], [])).toBe("preview-area");
    expect(pickHint(["undo", "preview-area"], ["preview-area"])).toBe("undo");
    expect(pickHint(["undo"], ["undo"])).toBeNull();
    expect(pickHint([], [])).toBeNull();
  });

  it("every hint has a unique id and is worded as a sentence", () => {
    expect(new Set(HINTS.map((h) => h.id)).size).toBe(HINTS.length);
    for (const h of HINTS) expect(h.text).toMatch(/^[A-Z].*[.)]$/);
  });
});

describe("presets", () => {
  it("applying a preset makes it the matching one", () => {
    const p = preset();
    const prefs = { ...DEFAULT_PREFS, ...prefsFromPreset(p) };
    expect(presetMatches(p, prefs)).toBe(true);
    expect(presetMatches(p, { ...prefs, dpi: 600 })).toBe(false);
  });

  it("ignores choices the preset doesn't depend on", () => {
    const p = preset({ blank: { skipBlanks: false, sensitivity: 0.5 } });
    const prefs = { ...DEFAULT_PREFS, ...prefsFromPreset(p) };
    // Sensitivity doesn't matter when blanks aren't skipped; two-sided only matters on the feeder.
    expect(presetMatches(p, { ...prefs, sensitivity: 0.9 })).toBe(true);
    const glass = preset({ scan: { ...p.scan, source: "flatbed" } });
    expect(presetMatches(glass, { ...DEFAULT_PREFS, ...prefsFromPreset(glass), manualDuplex: true })).toBe(true);
  });

  it("carries the manual duplex and every-N options", () => {
    const p = preset({ duplex: { kind: "manual", reverseEven: false, rotateEven180: true }, grouping: { kind: "everyNPages", n: 3 } });
    const want = prefsFromPreset(p);
    expect(want).toMatchObject({ manualDuplex: true, reverseEven: false, rotateEven180: true, grouping: "everyNPages", everyN: 3 });
  });
});
