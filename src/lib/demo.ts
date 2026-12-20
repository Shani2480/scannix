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
  // "<script>-clean": no feature hints (README screenshots).
  const raw = name.split(":")[0];
  const script = raw.replace(/-clean$/, "");
  if (raw !== script) s.updateSettings({ hintsEnabled: false });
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
  } else if (script === "preview-items" || script === "scan-items") {
    // Items found on the preview, the third left out; "scan-items" then scans the other ones.
    await s.selectScanner("mock:duo");
    s.setPref("source", "flatbed");
    s.setPref("dpi", 150);
    await s.previewScan();
    const third = useApp.getState().preview?.info.items[2];
    if (third) s.togglePreviewItem(third.id);
    if (script === "scan-items") await useApp.getState().scanItems();
  } else if (script === "clean") {
    // A feeder scan with Clean document on, then the Page panel.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, cleanOnScan: true });
    await s.scan();
    useApp.setState({ inspectorTab: "page" });
  } else if (script === "ai-settings") {
    // Optional AI models on (the demo home already holds the files), Settings open.
    await s.setAiModels(true);
    s.openSettings("scanning");
    await wait(400);
    document.querySelector(".settings-card:last-child")?.scrollIntoView();
  } else if (script === "restore" || script === "restore-brush" || script === "restore-ai") {
    // A photo cut from the glass with its dust and scratch removed; "-brush" shows what's fixed.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "flatbed", dpi: 300, reviveOnScan: false });
    await s.previewScan();
    await useApp.getState().scanItems();
    await wait(1500);
    await useApp.getState().applySplit();
    await wait(800);
    const st = useApp.getState();
    const photo = st.session?.pages.find((p) => p.kind === "photo" && st.session?.groups.some((g) => g.pages.includes(p.id)));
    if (photo) st.selectPage(photo.id);
    useApp.setState({ inspectorTab: "page" });
    if (script === "restore-ai") await useApp.getState().setAiModels(true);
    useApp.getState().setEdits({ restore: 0.5, restoreAi: script === "restore-ai" }, "Remove dust & scratches");
    await wait(1200);
    if (script === "restore-brush") useApp.getState().setRestoring(true);
    if (script === "restore-ai") document.querySelector('[aria-label="Use AI"]')?.scrollIntoView({ block: "center" });
  } else if (script === "revive") {
    // Photos cut from the glass with Revive colour on.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "flatbed", dpi: 150, reviveOnScan: true });
    await s.previewScan();
    await useApp.getState().scanItems();
    await wait(1500);
    await useApp.getState().applySplit();
    await wait(800);
    const st = useApp.getState();
    const photo = st.session?.pages.find((p) => p.kind === "photo" && st.session?.groups.some((g) => g.pages.includes(p.id)));
    if (photo) st.selectPage(photo.id);
    useApp.setState({ inspectorTab: "page" });
  } else if (script === "duplicates") {
    // Run with SCANNIX_DOUBLE_FEED=1: the virtual feeder sends its last sheet twice.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true });
    await s.scan();
    await wait(300);
    document.querySelectorAll<HTMLButtonElement>("aside section button[aria-expanded=false]").forEach((b) => b.textContent?.includes("Possible duplicates") && b.click());
  } else if (script === "redact") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, skipDuplicates: true });
    await s.scan();
    await wait(300);
    const page = useApp.getState().session?.groups[0]?.pages[0];
    if (page) {
      useApp.getState().selectPage(page);
      useApp.setState({ inspectorTab: "page" });
      await useApp.getState().addRedactions([{ id: crypto.randomUUID(), x: 0.1, y: 0.205, width: 0.5, height: 0.032, kind: "manual", text: null }]);
      // Made-up findings (the virtual pages carry no real text to read).
      useApp.setState({
        redactFound: {
          page,
          items: [
            { id: crypto.randomUUID(), x: 0.1, y: 0.355, width: 0.42, height: 0.03, kind: "iban", text: "NL91 ABNA 0417 1643 00" },
            { id: crypto.randomUUID(), x: 0.1, y: 0.43, width: 0.3, height: 0.03, kind: "bsn", text: "1112.22.333" },
          ],
        },
      });
    }
  } else if (script === "smart") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 150, skipBlanks: true, grouping: "blankSeparator" });
    await s.scan();
    s.setPref("exportFolder", "/home/alex/Documents/Scans");
    s.setPref("exportOptions", { ...s.prefs.exportOptions, mode: "perGroup", filenameTemplate: "{doc-date} {sender} {kind}" });
    useApp.setState({ exportOpen: true });
  } else if (script === "library") {
    // Two exports into the throwaway demo home (HOME points at a scratch folder), then the Library.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 150, skipBlanks: true, grouping: "blankSeparator" });
    await s.scan();
    s.setPref("exportFolder", null);
    s.setPref("exportOptions", { ...s.prefs.exportOptions, mode: "perGroup", format: "pdf" });
    await useApp.getState().runExport();
    s.setPref("exportOptions", { ...useApp.getState().prefs.exportOptions, mode: "perPage", format: "jpeg" });
    await useApp.getState().runExport();
    useApp.getState().setLibraryOpen(true);
  } else if (script === "buttons") {
    // Run with SCANNIX_FAKE_BUTTON=<seconds>: the virtual scanner's Scan button is pressed.
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, buttonScan: true });
    await useApp.getState().syncButtons();
  } else if (script === "buttons-settings") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ buttonScan: true });
    await useApp.getState().syncButtons();
    useApp.getState().openSettings("scanners");
  } else if (script === "network") {
    await s.addScanner(FAKE_ESCL, false);
    s.setPref("source", "adfDuplex");
    s.setPref("dpi", 150);
    s.setPref("grouping", "blankSeparator");
    await s.scan();
  } else if (script === "setup" || script === "setup2" || script === "setup3") {
    useApp.setState({ setupOpen: true });
    for (let i = script === "setup" ? 0 : script === "setup2" ? 1 : 2; i > 0; i--) {
      await wait(300);
      document.querySelector<HTMLButtonElement>("[data-autofocus]")?.click();
    }
  } else if (script === "studio") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 150, skipBlanks: true, grouping: "blankSeparator" });
    await s.scan();
    await wait(200);
    await s.rotate(1);
  } else if (script === "export") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 150, skipBlanks: true, grouping: "blankSeparator" });
    await s.scan();
    // A made-up folder: screenshots never show the real home folder.
    s.setPref("exportFolder", "/home/alex/Documents/Scans");
    s.setPref("exportOptions", { ...s.prefs.exportOptions, mode: "merged" });
    useApp.getState().setExportOpen(true);
  } else if (script === "exportrun") {
    // Checks the whole export path; the folder comes from SCANNIX_DEMO_OUT (a scratch folder).
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 150, skipBlanks: true, grouping: "blankSeparator" });
    await s.scan();
    const out = (await import("@/lib/bindings")).commands;
    const folder = await out.defaultExportFolder();
    s.setPref("exportFolder", `${folder}/scannix-export-check`);
    s.setPref("exportOptions", { ...s.prefs.exportOptions, mode: "merged", pdf: { ...s.prefs.exportOptions.pdf, ocrTextLayer: true } });
    await useApp.getState().runExport();
  } else if (script === "split") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "flatbed", dpi: 150, findItems: true });
    await s.scan();
    await wait(1500);
  } else if (script === "pagetools") {
    await s.selectScanner("mock:feeder");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, autoStraighten: false, grouping: "activeGroup" });
    await s.scan();
    s.setInspectorTab("page");
    await wait(300);
    await s.straighten();
    s.setEdits({ whiten: true, contrast: 0.12 }, "Tone");
    await wait(800);
    s.setPref("rulers", true);
  } else if (script === "crop") {
    await s.selectScanner("mock:feeder");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, grouping: "activeGroup" });
    await s.scan();
    s.setInspectorTab("page");
    await wait(300);
    s.setCropping(true);
  } else if (script === "compare") {
    await s.selectScanner("mock:feeder");
    s.setPrefs({ source: "adf", dpi: 150, skipBlanks: true, autoStraighten: true, grouping: "activeGroup" });
    await s.scan();
    s.setInspectorTab("page");
    await wait(600);
    s.setComparing(true);
  } else if (script === "job") {
    await s.selectScanner("mock:duo");
    s.setPrefs({ source: "adfDuplex", dpi: 300, skipBlanks: true, grouping: "blankSeparator" });
    void s.scan();
  } else if (script === "jam") {
    await s.selectScanner("mock:feeder");
    s.setPrefs({ source: "adf", dpi: 150 });
    useApp.setState({ failure: { reason: "paperJam", message: "paper jam: clear the feeder and try again" } });
  } else if (script === "settings") {
    s.openSettings("scanning");
  } else if (script === "updates") {
    useApp.setState({
      update: { status: "available", version: "0.4.0", date: "2027-01-15", notes: "Straighten tilted pages automatically.\nSplit several photos on the glass into separate pages." },
    });
    s.openSettings("updates");
  } else if (script === "whatsnew") {
    useApp.setState({ whatsNewSince: "0.2.0" });
  } else if (script === "flatbed") {
    await s.selectScanner("mock:duo");
    s.setPref("source", "flatbed");
    s.setPref("dpi", 150);
    await s.scan();
  }
}
