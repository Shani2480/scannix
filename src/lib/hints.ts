/**
 * "New: …" feature hints: one at a time, next to the feature, dismissed for good with a tap.
 * Only Scannix's special features get one. Order = priority: the first hint whose feature is on
 * screen (and not dismissed) is the one shown.
 */
import { create } from "zustand";

export const HINTS = [
  { id: "add-by-address", text: "Scanner not listed? Add it by its IP address from the scanner menu." },
  { id: "preview-area", text: "Preview the glass, then drag a box to scan just one photo." },
  { id: "scanner-buttons", text: "Press the Scan button on your scanner and Scannix scans into a new document, with a preset of your choice." },
  { id: "library", text: "The Library keeps every file you export, with its text, so you can search for it later (Ctrl L)." },
  { id: "library-search", text: "Search finds words inside your documents too: try a sender, an amount or a street name." },
  { id: "smart-names", text: "Smart names read the date, the sender and the kind of paper from each document: “2026-11-14 Energie Direct Invoice.pdf”." },
  { id: "redact", text: "Black out hides a BSN, bank number, phone number or anything you draw over, in every export and in the searchable text." },
  { id: "preview-items", text: "Scannix spots each photo on the preview. Click the ones to leave out, and it scans just the rest, each cut out sharp." },
  { id: "presets", text: "Save your scan settings as a preset and switch with one click." },
  { id: "blank-separator", text: "Put an empty sheet between documents and Scannix splits them for you." },
  { id: "manual-duplex", text: "Two-sided pages on a one-sided feeder: scan the fronts, turn the stack, scan the backs." },
  { id: "drag-pages", text: "Drag pages to reorder them or move them to another document. Alt + arrow keys work too." },
  { id: "find-items", text: "Several photos on the glass? Scannix finds each one and splits them into separate pages." },
  { id: "dust-scratches", text: "Dust & scratches finds specks, hairs and scratches on an old photo and fills them in. Touch up what it missed with a brush." },
  { id: "ai-restore", text: "Photo restore: an optional AI download that finds cracks and tears in old photos and fills them in realistically, right on this computer." },
  { id: "revive", text: "Revive colour brings an old, faded photo back to the colours it had when it was new." },
  { id: "clean-document", text: "Paper: Clean makes an old or stained page look freshly printed." },
  { id: "duplicates", text: "A sheet that went through the feeder twice is set aside here instead of ending up in your document." },
  { id: "straighten", text: "Crooked page? Straighten finds the tilt and trims the background around it." },
  { id: "compare", text: "Hold to see the scan exactly as it came, before any clean-up." },
  { id: "read-text", text: "Read the text on a page and copy it, right here on your computer." },
  { id: "rotate", text: "Press R to turn a page, Shift R to turn it back. The scan itself stays untouched." },
  { id: "quick-export", text: "Ctrl Shift E exports again to the same folder with the same settings." },
  { id: "undo", text: "Every change can be undone, even deleted pages and whole scans (Ctrl Z)." },
] as const;

export type HintId = (typeof HINTS)[number]["id"];

/** Which hint anchors are on screen right now. */
export const useHintAnchors = create<{ mounted: HintId[]; add: (id: HintId) => void; remove: (id: HintId) => void }>((set) => ({
  mounted: [],
  add: (id) => set((s) => (s.mounted.includes(id) ? s : { mounted: [...s.mounted, id] })),
  remove: (id) => set((s) => ({ mounted: s.mounted.filter((m) => m !== id) })),
}));

/** The hint to show: the first in priority order that is on screen and not dismissed. */
export function pickHint(mounted: readonly string[], dismissed: readonly string[]): HintId | null {
  return HINTS.find((h) => mounted.includes(h.id) && !dismissed.includes(h.id))?.id ?? null;
}
