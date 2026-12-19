/**
 * Scripted walkthroughs for screenshots and manual checks. Only reachable in debug builds
 * (the backend reports `SCANNIX_DEMO` there and nowhere else). Uses the virtual scanners only.
 */
import { useApp } from "@/store";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function runDemo(name: string) {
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
  } else if (script === "flatbed") {
    await s.selectScanner("mock:duo");
    s.setPref("source", "flatbed");
    s.setPref("dpi", 150);
    await s.scan();
  }
}
