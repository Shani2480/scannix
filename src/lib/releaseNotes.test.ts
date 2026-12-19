import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import pkg from "../../package.json";
import { releaseNotes } from "./releaseNotes";

describe("release notes", () => {
  it("newest notes match the app version", () => {
    expect(releaseNotes[0].version).toBe(pkg.version);
  });

  it("the Rust workspace has the same version as package.json", () => {
    const cargo = readFileSync(new URL("../../Cargo.toml", import.meta.url), "utf8");
    const m = cargo.match(/\[workspace\.package\][^[]*?\nversion\s*=\s*"([^"]+)"/);
    expect(m?.[1]).toBe(pkg.version);
  });

  it("every entry has notes and versions only go down", () => {
    const num = (v: string) => v.split(".").map(Number).reduce((a, b) => a * 1000 + b, 0);
    releaseNotes.forEach((r, i) => {
      expect(r.notes.length).toBeGreaterThan(0);
      if (i > 0) expect(num(r.version)).toBeLessThan(num(releaseNotes[i - 1].version));
    });
  });
});
