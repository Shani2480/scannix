# Scannix

Fast, local-first scanning for photos and documents. Scan from the glass or the feeder, two-sided
even on one-sided feeders, set blank pages aside automatically, and let pages sort themselves into
documents. Everything stays on your computer.

![Scannix with two documents scanned from the virtual duplex scanner](docs/screenshots/studio-light.png)

> **Status: early (v0.5.0).** Network scanners (eSCL / AirScan, found automatically or added by
> address), USB scanners through `ipp-usb` or SANE, and built-in virtual scanners for trying it
> without hardware. See [PLAN.md](PLAN.md).
>
> No scanner at hand? `cargo run -p scannix-core --example fake_escl` starts a pretend network
> scanner on `127.0.0.1:8765`; add it with "Add by address…".

![Flatbed preview with a scan area chosen around one photo](docs/screenshots/preview-dark.png)

## Features so far

- Glass, feeder and two-sided feeder scanning with live progress and Stop
- Two-sided scanning on one-sided feeders: scan fronts, turn the stack, Scannix puts pages in order
- Blank page detection; set-aside pages wait in **Skipped blanks** and can be restored
- Automatic documents: every *N* pages, or at a blank separator sheet
- Raw scans are never changed; the last session reopens after a restart
- Undo and redo for every edit, even deleted pages and whole scans
- Drag pages between documents, turn them (R), merge documents
- Presets for scan settings, a first-run setup and a Settings screen
- Clear help when a scan stops (paper jam, cover open, scanner unreachable)
- Light and dark themes, adjustable glass effects; in-app updates
- Several photos or receipts on the glass are found and split into separate, straightened pages
- Straighten (finds the tilt and trims the background), crop, brightness, contrast, midtones and
  "Clean paper"; hold Compare to see the scan as it came
- Read text from a page with Tesseract, when installed (on your computer, nothing is uploaded)
- Millimetre rulers and Space + drag to pan
- Export (Ctrl E) to PDF (standard, lossless or black-and-white fax; searchable text; a bookmark
  per document), multi-page TIFF, PNG, JPEG or WebP, with file names from a pattern; Ctrl Shift E
  exports again to the same folder

![Four items found on one glass scan, ready to split](docs/screenshots/split-dark.png)

![A straightened, cleaned-up page with rulers](docs/screenshots/page-tools-light.png)

![The export dialog](docs/screenshots/export-dark.png)

![Pages sorted into two documents, with a feature hint](docs/screenshots/studio-dark.png)

![First-run setup](docs/screenshots/setup-light.png)

![The two-sided scan flip step](docs/screenshots/two-sided-dark.png)

## Installing (Linux)

Release builds come as an **AppImage** (updates itself from inside the app), a **.deb** and an
**.rpm**. `packaging/` also has an Arch `PKGBUILD` and a Flatpak recipe (network and ipp-usb
scanners only: SANE drivers on the host aren't visible inside the Flatpak sandbox).

Optional, for more features: `ipp-usb` (USB scanners without a driver), `sane` (USB scanners
with SANE drivers), `tesseract` with a language such as `tesseract-data-eng` (reading text,
searchable PDFs) and `tesseract-data-osd` (turning pages upright).

## Building (Linux)

Needs Rust (stable), Node 20+, and the Tauri v2 Linux prerequisites (WebKitGTK 4.1).

```sh
npm install
npm run tauri dev      # run
cargo test             # Rust tests (also regenerates src/lib/bindings.ts)
npm test               # UI tests
npm run tauri build    # AppImage / deb / rpm
```

Release builds that update in-app are signed with the updater key: set
`TAURI_SIGNING_PRIVATE_KEY` (and its password) before `npm run tauri build`.

## Layout

```text
crates/scannix-core/   platform-neutral core: model, backends (eSCL, SANE, mock), duplex,
                       grouping, blank detection, sessions, scan orchestration,
                       imaging (straighten, find items, edits, OCR), export (PDF, TIFF, images)
src-tauri/             Tauri shell: commands, scannix:// image protocol
src/                   React UI (components, store, generated bindings)
icons/icon.svg         app icon master
packaging/             desktop file, AppStream metainfo, Arch PKGBUILD, Flatpak manifest
.github/workflows/     release build (signed updater files) for version tags
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
