/** What changed, in plain words, newest first. The first entry must match the app version (tested). */
export interface ReleaseNote {
  version: string;
  date: string;
  notes: string[];
}

export const releaseNotes: ReleaseNote[] = [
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
