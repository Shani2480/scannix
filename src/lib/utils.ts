import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { convertFileSrc } from "@tauri-apps/api/core";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** URL of a page rendition served by the app's private `scannix://` protocol. */
export function pageUrl(pageId: string, rendition: "thumb" | "view", version = 0) {
  return `${convertFileSrc(`${pageId}/${rendition}`, "scannix")}?v=${version}`;
}

export function plural(n: number, one: string, many = `${one}s`) {
  return `${n} ${n === 1 ? one : many}`;
}
