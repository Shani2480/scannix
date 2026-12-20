import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { convertFileSrc } from "@tauri-apps/api/core";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** URL of a page rendition served by the app's private `scannix://` protocol. */
export function pageUrl(pageId: string, rendition: "thumb" | "view" | "original" | "uncropped" | "mask", version: string | number = 0) {
  return `${convertFileSrc(`${pageId}/${rendition}`, "scannix")}?v=${version}`;
}

export function plural(n: number, one: string, many = `${one}s`) {
  return `${n} ${n === 1 ? one : many}`;
}

/** `a` is a newer semver than `b` (plain x.y.z; pre-release tags ignored). */
export function newerThan(a: string, b: string) {
  const parse = (v: string) => v.split("-")[0].split(".").map((n) => Number(n) || 0);
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

/** 0:07, 1:24, 1:02:09 */
export function clock(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
