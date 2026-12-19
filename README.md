# Scannix

Fast, local-first scanning for photos and documents. Scan from the glass or the feeder, two-sided
even on one-sided feeders, set blank pages aside automatically, and let pages sort themselves into
documents. Everything stays on your computer.

![Scannix with two documents scanned from the virtual duplex scanner](docs/screenshots/studio-light.png)

> **Status: early (v0.2.0).** Network scanners (eSCL / AirScan, found automatically or added by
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
- Light and dark themes, adjustable glass effects

![The two-sided scan flip step](docs/screenshots/two-sided-dark.png)

## Building (Linux)

Needs Rust (stable), Node 20+, and the Tauri v2 Linux prerequisites (WebKitGTK 4.1).

```sh
npm install
npm run tauri dev      # run
cargo test             # Rust tests (also regenerates src/lib/bindings.ts)
npm test               # UI tests
npm run tauri build    # AppImage / deb / rpm
```

## Layout

```text
crates/scannix-core/   platform-neutral core: model, backends (mock, stubs), duplex,
                       grouping, blank detection, sessions, scan orchestration
src-tauri/             Tauri shell: commands, scannix:// image protocol
src/                   React UI (components, store, generated bindings)
icons/icon.svg         app icon master
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
