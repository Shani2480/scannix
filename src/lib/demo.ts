/**
 * Scripted walkthroughs for screenshots and manual checks. Only reachable in debug builds
 * (the backend reports `SCANNIX_DEMO` there and nowhere else, and then skips real discovery).
 * Uses the virtual scanners and the fake eSCL scanner from
 * `cargo run -p scannix-core --example fake_escl` on 127.0.0.1:8765.
 */
import { useApp } from "@/store";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const FAKE_ESCL = "127.0.0.1:8765";

function openScannerMenu() {
  document.querySelector<HTMLButtonElement>('header button[aria-haspopup="menu"]')?.click();
}

/** Type into a React-controlled input. */
function typeInto(el: HTMLInputElement | null, value: string) {
  if (!el) return;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

let started = false;

export async function runDemo(name: string) {
  // StrictMode runs effects twice in development; run each demo once.
  if (started) return;
  started = true;
  const s = useApp.getState();
  const theme = name.endsWith(":light") ? "light" : name.endsWith(":dark") ? "dark" : null;
  if (theme) s.setPref("theme", theme);
  const script = name.split(":")[0];
  await wait(400);
  if (script === "duplex") {
    await s.selectScanner("mock:duo");
    s.setPref("source", "adfDuplex");
    s.setPref("dpi", 150);
    s.setPref("skipBlanks", true);
    s.setPref("grouping", "blankSeparator");
    await s.scan();
  } else if (script === "flip") {
    await s.selectScanner("mock:feeder");
    s.setPref("source", "adf");
    s.setPref("dpi", 150);
    s.setPref("manualDuplex", true);
    await s.scan();
  } else if (script === "picker") {
    await s.addScanner(FAKE_ESCL, false);
    await wait(300);
    openScannerMenu();
  } else if (script === "add") {
    s.setAddScannerOpen(true);
    await wait(300);
    typeInto(document.querySelector("#scanner-address"), "127.0.0.1:9");
    await wait(100);
    document.querySelector<HTMLFormElement>("form[aria-labelledby], form")?.requestSubmit();
  } else if (script === "preview") {
    await s.selectScanner("mock:duo");
    s.setPref("source", "flatbed");
    await s.previewScan();
    s.setArea({ xMm: 14, yMm: 22, widthMm: 108, heightMm: 84 });
  } else if (script === "network") {
    await s.addScanner(FAKE_ESCL, false);
    s.setPref("source", "adfDuplex");
    s.setPref("dpi", 150);
    s.setPref("grouping", "blankSeparator");
    await s.scan();
  } else if (script === "flatbed") {
    await s.selectScanner("mock:duo");
    s.setPref("source", "flatbed");
    s.setPref("dpi", 150);
    await s.scan();
  }
}
