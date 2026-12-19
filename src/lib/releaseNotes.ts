/** What changed, in plain words, newest first. The first entry must match the app version (tested). */
export interface ReleaseNote {
  version: string;
  date: string;
  notes: string[];
}

export const releaseNotes: ReleaseNote[] = [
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
