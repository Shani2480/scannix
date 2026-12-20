/** What changed, in plain words, newest first. The first entry must match the app version (tested). */
export interface ReleaseNote {
  version: string;
  date: string;
  notes: string[];
}

export const releaseNotes: ReleaseNote[] = [
  {
    version: "0.11.0",
    date: "2026-12-20",
    notes: [
      "Optional AI photo restore: turn on “Optional AI models” (Settings › Scanning) and Scannix downloads it once, about 100 MB. Then switch on Use AI in Dust & scratches: it also finds cracks and tears, and fills them in with realistic detail instead of a smooth blur.",
      "It runs on your computer; photos are never uploaded. The download is checked against fingerprints built into Scannix, and Remove deletes it again.",
      "Models: the crack finder from Microsoft's “Bringing Old Photos Back to Life” and MI-GAN by Picsart AI Research, both MIT licensed.",
    ],
  },
  {
    version: "0.10.0",
    date: "2026-12-20",
    notes: [
      "Dust & scratches (Page panel): finds specks, hairs and scratches on old photos and fills them in from around them. “How closely to look” goes from obvious marks to fine ones.",
      "See & touch up shows what gets fixed in orange. Paint Fix over a mark it missed, or Keep over detail that should stay; E switches, [ and ] change the brush size.",
      "It all runs on your computer, needs no download, and the scan itself stays untouched.",
    ],
  },
  {
    version: "0.9.1",
    date: "2026-12-20",
    notes: [
      "Network scanners: with “Scan when the scanner's button is pressed” on, Scannix appears on the scanner's panel as a place to send scans. Press Scan on the scanner, pick Scannix, and it scans into a new document. This works with scanners that support WS-Scan (many Brother, Canon, Epson, HP and Ricoh models).",
      "While it's on, Scannix listens on your local network only for that scanner's message, and leaves the scanner's list again when you turn it off or quit.",
    ],
  },
  {
    version: "0.9.0",
    date: "2026-12-20",
    notes: [
      "Library (Ctrl L): every file you export is kept in one list with a thumbnail, its sender, date and kind. Search finds words inside the documents too; open a file or show it in its folder with one click.",
      "Files you move or delete leave the library by themselves, and taking one out of the list never touches the file.",
      "Scanner buttons: turn on “Scan when the scanner's button is pressed” in Settings › Scanners, and a press on the scanner scans into a new document, with the current settings or a preset. Works while Scannix is open, with USB scanners whose driver reports its buttons.",
    ],
  },
  {
    version: "0.8.0",
    date: "2026-12-20",
    notes: [
      "Black out: hide part of a page by drawing a box over it, or let Scannix find a BSN, bank number, email address, phone number or date of birth for you to check. Exports have it painted over and leave it out of the searchable text; your scan stays untouched and Undo brings it back.",
      "Black boxes stay on their text when you straighten or crop the page afterwards.",
      "Smart file names: “Date on it”, “Sender” and “Kind” come from what's written on the document, such as “2026-11-14 Energie Direct Invoice.pdf”. Correct a sender once in the export preview and Scannix remembers it.",
      "Webcams and other video devices no longer show up in the scanner list.",
    ],
  },
  {
    version: "0.7.0",
    date: "2026-12-20",
    notes: [
      "Revive colour: one switch brings back the colours and contrast of a faded photo, with a strength slider.",
      "Clean document: shadows, stains and text showing through from the other side become plain white paper, with crisp text.",
      "Both can also run by themselves while scanning: turn them on in the Clean-up card of the Scan panel.",
      "A sheet that goes through the feeder twice is set aside under Possible duplicates instead of ending up in your document. Put it back with one click if it's a real page, or turn this off in the Scan panel.",
    ],
  },
  {
    version: "0.6.0",
    date: "2026-12-19",
    notes: [
      "The flatbed preview now marks each photo, receipt or card it finds on the glass. Click one to leave it out, then \"Scan these\" scans just the area around the rest at full quality.",
      "Items picked on the preview are found again on the sharp scan and cut out along their real edges, ready to split into separate pages.",
      "On the preview, number keys pick items and Enter scans them.",
    ],
  },
  {
    version: "0.5.2",
    date: "2026-12-19",
    notes: [
      "Network scanners that are slow to answer right after waking up are found on the first try.",
      "Black-and-white photos on the glass are now recognised as photos when finding separate items.",
      "An item lying over the edge of the glass gets a frame that stays inside the scan.",
    ],
  },
  {
    version: "0.5.1",
    date: "2026-12-19",
    notes: [
      "Safer with scanners on shared networks: Scannix only talks to the scanner itself (no redirects to other places), ignores announcements that point at this computer, and won't let another device take over a scanner you saved.",
      "A network scanner you haven't added is no longer picked for you; choose it in the scanner list.",
      "When a scanner's certificate can't be checked, you now decide whether to allow it.",
      "Oversized or endless answers from a scanner stop with a clear message instead of freezing the app.",
      "Exports create each file fresh and never write through a link placed in the folder.",
    ],
  },
  {
    version: "0.5.0",
    date: "2026-12-19",
    notes: [
      "Export (Ctrl E): PDF, TIFF, PNG, JPEG or WebP, one file per document, everything in one file, or a file per page. Your edits are applied at full resolution.",
      "PDFs can be small (standard), exact (lossless) or pure black and white like a fax, on A4, Letter, A5 or the scan's own size.",
      "Searchable PDFs: with Tesseract installed, the text on each page can be searched and copied in any PDF reader.",
      "A bookmark per document when everything goes into one PDF.",
      "File names from a pattern such as {group}_{YYYY-MM-DD}, with a preview. Existing files are never overwritten.",
      "Ctrl Shift E exports again to the same folder with the same settings.",
      "Packages for Linux: AppImage (updates itself), .deb, .rpm, plus an Arch PKGBUILD and a Flatpak recipe.",
    ],
  },
  {
    version: "0.4.0",
    date: "2026-12-19",
    notes: [
      "Several photos or receipts on the glass? Find items frames each one, and Split gives every item its own straight page, in place or in a group per kind.",
      "Straighten finds how crooked a page is and trims the background around it. Feeder pages can be straightened as they arrive.",
      "Crop by dragging the corners, set the tilt by hand, and fine-tune brightness, contrast and midtones. Clean paper turns grey paper white.",
      "Hold Compare (or the \\ key) to see the scan exactly as it came. Every change can still be undone, and the original scan is never touched.",
      "Read text from a page and copy it, using Tesseract on this computer when it is installed. Turn upright fixes pages that came out sideways.",
      "Rulers in millimetres along the page, and Space + drag to pan.",
    ],
  },
  {
    version: "0.3.0",
    date: "2026-12-19",
    notes: [
      "Undo and redo for everything you do to your pages, even deleting pages, whole documents or a scan (Ctrl Z, Ctrl Shift Z).",
      "Drag pages to reorder them or move them to another document. Alt + arrow keys move the selected page too.",
      "Turn pages with R and Shift R. The original scan is never changed.",
      "Merge a document into the one above it with one click.",
      "Presets: save your scan settings under a name and switch from the top bar.",
      "When a scan stops because of a paper jam, an open cover or a scanner that can't be reached, Scannix says what to do and offers Try again.",
      "A Settings screen (Ctrl ,), a short first-run setup, tips for features you may not know yet, and updates from inside the app.",
    ],
  },
  {
    version: "0.2.0",
    date: "2026-12-19",
    notes: [
      "Real scanners: network scanners (AirScan / eSCL) are found automatically, with no driver to install.",
      "USB scanners work too, through ipp-usb or your installed SANE drivers. If one scanner turns up twice, the extra entry is listed under Other drivers.",
      "Add a scanner by its IP address when the search doesn't find it. Scannix remembers it, and you can forget it again from the scanner menu.",
      "Preview the glass, then drag across it to scan only part of it (Ctrl Shift Enter).",
      "The scanner's status (ready, busy, paper jam, offline) now updates by itself.",
    ],
  },
  {
    version: "0.1.0",
    date: "2026-12-19",
    notes: [
      "First build of Scannix, with two virtual scanners so everything can be tried without hardware.",
      "Scan from the glass, the feeder, or both sides at once; pages appear live while they scan.",
      "Two-sided scanning on one-sided feeders: scan the fronts, turn the stack over, and Scannix puts every page in order.",
      "Blank pages can be set aside automatically. They wait in Skipped blanks, so nothing is lost.",
      "Pages sort themselves into documents: every few pages, or wherever you put a blank sheet.",
      "Your last session comes back after a restart.",
    ],
  },
];
