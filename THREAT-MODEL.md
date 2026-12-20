# Threat model: Scannix
<!-- threat-model-format: 1 -->

## System
Scannix is a single-user Linux desktop app (Tauri v2: Rust core in `crates/scannix-core`, shell in
`src-tauri`, React UI in `src`) that scans from network (eSCL / AirScan), USB (ipp-usb, SANE) and
virtual scanners, edits pages and exports PDF, TIFF and images. It runs as the logged-in user with
no server side and no account. It ships as AppImage, .deb, .rpm (and Arch / Flatpak recipes).
Not shipped: tests, `crates/scannix-core/examples/`, demo scripts (`src/lib/demo.ts` runs only in
debug builds with `SCANNIX_DEMO`).

## Principals
- P1 Device on the local network: anything that answers mDNS or HTTP on the LAN (assumed hostile:
  café or office Wi-Fi). Controls: mDNS service records (names, TXT keys, addresses), every byte
  of eSCL HTTP responses (XML capabilities and status, job Location headers, image data) from a
  scanner the app talks to. Trusted for: nothing.
- P2 A scanner the user chose (network or USB, through ipp-usb or a SANE driver). Controls: the
  same as P1 for its own responses, plus the image bytes and sizes a SANE driver returns.
  Trusted for: delivering the pages the user asked for, nothing more.
- P3 The paper being scanned. Controls: pixels, and so the text OCR reads (shown in the UI and
  written into PDFs). Trusted for: nothing.
- P4 The release channel (GitHub releases of Shani2480/scannix). Controls: update metadata and
  packages. Trusted for: updates signed with the updater key only.
- P5 The local user. Controls: every UI choice, export folders, addresses typed into Add scanner,
  files in their own home. Trusted for: everything their account can do.

## Assets
- A1 The user's account: code execution as the user, reading or writing their files.
- A2 The scanned documents (often tax, identity, medical papers) in `~/.cache/scannix/sessions`
  and in exports: confidentiality and integrity. Since 0.9 also the library index
  (`~/.local/share/<app id>/library`: paths, recognised text, sender, thumbnails of exports).
  Blacked-out areas (0.8) must never reach an export's pixels or text layer.
- A3 The user's existing files: an export must never overwrite or write outside the chosen folder.
- A4 The update path: only signed releases may be installed.
- A5 App availability while scanning (a hostile device should not crash or hang the app forever).

## Wanted
- W1 A LAN device (P1) or a scanner (P2) gets code execution, script execution in the webview,
  or file writes through eSCL responses, mDNS records or image data. Where: S1, S2, S5, S7. Why: the
  network is untrusted and the webview can call every command.
- W2 Data from P1, P2 or P3 rendered as HTML or script in the UI (scanner names, model strings,
  error messages, OCR text), or reaching a Tauri command it should not. Where: S7, S3.
- W3 Path traversal or overwrite: export names, session paths or the `scannix://` protocol reading
  or writing outside the chosen folder / the open session. Where: S3, S4, S5.
- W4 The app making requests to places the user did not choose (SSRF-like: following a scanner's
  Location header to another host or scheme). Where: S1.
- W5 An update installed without a valid signature, or the opener used to launch arbitrary URLs or
  files. Where: S6.
- W6 Unbounded memory or CPU from one hostile response (huge image dimensions, endless XML, giant
  mDNS records) that freezes or crashes the app. Where: S1, S2, S5. (assumed priority)

## Not wanted
(None stated yet; owners to add the reports they close as not actionable.)

## Validation
- V1 A finding names the principal (P1–P5), the exact input it controls, and the code path from
  where that input enters to the harmful operation.
- V2 Rust checks: `cargo test --workspace`; the fake network scanner
  `cargo run -p scannix-core --example fake_escl` serves eSCL on 127.0.0.1:8765 for local
  reproduction. UI checks: `npx vitest run`.

## Surfaces
### S1 eSCL network scanning and discovery
- paths: `crates/scannix-core/src/backend/escl/**`, `crates/scannix-core/src/backend/mod.rs`, `crates/scannix-core/src/config.rs`
- reached by: P1, P2
- input: mDNS service records; HTTP responses (XML, headers, image bodies) from scanners; addresses typed by P5
- invariants:
  - I1 An HTTPS scanner found by mDNS is accepted with a self-signed certificate (decision: no weaker than the plain-HTTP eSCL the same scanners offer); for a scanner added by address, only when the user turns the switch on. Enforced: `crates/scannix-core/src/backend/escl/mod.rs` `record_to_found`; `src/components/AddScannerDialog.tsx` `submit`.
  - I2 Network failures become a user-readable error, not a panic. Enforced: `crates/scannix-core/src/backend/escl/client.rs` `net_error`.
  - I13 Requests stay on the scanner: no redirects are followed, and a job URL must have the scanner's scheme, host and port. Enforced: `crates/scannix-core/src/backend/escl/client.rs` `Endpoint::client`, `Endpoint::same_origin`.
  - I14 mDNS records for this computer or with odd paths are ignored; a claimed UUID only replaces an entry for the same host (or moves an offline saved scanner, never from HTTPS to HTTP). Enforced: `crates/scannix-core/src/backend/escl/mod.rs` `record_to_found`, `merge_found`.
  - I15 Every size from a scanner is capped: XML bytes, depth and nodes; page bytes; image width, height and pixels; pages per job. Enforced: `crates/scannix-core/src/limits.rs`; `crates/scannix-core/src/backend/escl/xml.rs` `parse`; `crates/scannix-core/src/backend/escl/client.rs` `read_capped`, `next_page`; `crates/scannix-core/src/scan.rs` `scan_pass`.
  - I16 A network scanner the user hasn't added is never picked automatically. Enforced: `src/store.ts` `refreshScanners`.
- sinks: HTTP requests to scanner-provided URLs; XML parsing; image decoding; saved scanners file.

### S2 SANE (USB) scanning
- paths: `crates/scannix-core/src/backend/sane/**`
- reached by: P2
- input: parameters and image bytes returned by SANE drivers (loaded with libloading at run time)
- invariants:
  - I3 Device status codes map to errors (jam, cover open) instead of being ignored. Enforced: `crates/scannix-core/src/backend/sane/mod.rs` `status_error`.
  - I17 Option descriptors are used only when they fit our buffers (numbers one word, bounded strings, bounded lists). Enforced: `crates/scannix-core/src/backend/sane/options.rs` `descriptor_ok`, `find`.
  - I18 Page parameters are checked and the bytes read are capped before anything is allocated for them. Enforced: `crates/scannix-core/src/backend/sane/decode.rs` `check_params`, `read_page`.
- sinks: buffer sizes from driver parameters; FFI calls.

### S3 Tauri commands (webview to Rust)
- paths: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/state.rs`, `src-tauri/capabilities/**`
- reached by: P5 (through the UI); any script running in the webview
- input: command arguments: ids, edits, regions, OCR language codes, export folder and options, scanner addresses
- invariants:
  - I4 OCR language codes are alphanumeric / `_` joined by `+` before reaching Tesseract. Enforced: `src-tauri/src/commands.rs` `recognise_text`; `crates/scannix-core/src/export/mod.rs` `run`.
  - I5 Tesseract is started without a shell, with the image in a private temp dir. Enforced: `crates/scannix-core/src/imaging/ocr.rs` `run`.
  - I6 The opener may only open `https://github.com/Shani2480/scannix/*` URLs and reveal files. Enforced: `src-tauri/capabilities/default.json`.
  - I21 Library open / show in folder take a library id, never a path: only files Scannix itself exported (and still on disk) can be opened. Enforced: `src-tauri/src/commands.rs` `library_path`.
  - I22 Scanner buttons are read only from the scanner the user chose, only while the setting is on, never during a scan, and not at all while scanbd runs. Enforced: `src-tauri/src/buttons.rs` `watch`; `crates/scannix-core/src/backend/sane/mod.rs` `pressed_buttons`.
- sinks: process spawn (tesseract), file writes (export, sessions), HTTP to scanner addresses.

### S4 Page image protocol
- paths: `src-tauri/src/images.rs`
- reached by: the webview
- input: `scannix://localhost/<page-id>/<rendition>` paths
- invariants:
  - I7 Only pages of the open session (UUID-parsed ids), the preview file and thumbnails of library entries (UUID-parsed, known to the library) are served. Enforced: `src-tauri/src/images.rs` `serve`; `crates/scannix-core/src/library.rs` `thumb`.
- sinks: file reads under the sessions folder.

### S5 Imaging, sessions and export
- paths: `crates/scannix-core/src/imaging/**`, `crates/scannix-core/src/export/**`, `crates/scannix-core/src/session.rs`, `crates/scannix-core/src/scan.rs`, `crates/scannix-core/src/settings.rs`, `crates/scannix-core/src/history.rs`
- reached by: P2, P3 (image content), P5 (edits, export choices)
- input: raw scan images of any size; edit values; filename templates; group names; export folder
- invariants:
  - I8 Export file names are sanitised (no `/ \ : * ? " < > |`, no control characters, no leading dots, length ≤ 120). Enforced: `crates/scannix-core/src/export/template.rs` `sanitize`.
  - I9 Export never overwrites an existing file or follows a link: each file is created with `create_new`. Enforced: `crates/scannix-core/src/export/mod.rs` `unique_path`.
  - I10 Export requires an absolute folder. Enforced: `crates/scannix-core/src/export/mod.rs` `run`.
  - I23 Black boxes are painted after every tone and clean-up step, words under them are left out of the PDF text layer and the stored text, and they follow later tilt/crop changes by growing, never shrinking. Enforced: `crates/scannix-core/src/imaging/edit.rs` `apply_edits`; `crates/scannix-core/src/redact.rs` `uncovered`, `refit`; `crates/scannix-core/src/session.rs` `set_edits`.
- sinks: file writes in the export folder and sessions folder; image allocation by scanner-given sizes.

### S6 Updates and release
- paths: `src/lib/updates.ts`, `src-tauri/tauri.conf.json`, `.github/workflows/**`, `packaging/**`
- reached by: P4
- input: `latest.json` and packages from GitHub releases
- invariants:
  - I11 Updates install only when signed with the key whose public part is in `tauri.conf.json` `plugins.updater.pubkey`. Enforced: tauri-plugin-updater.
  - I19 The release workflow uses only GitHub's actions pinned to commit SHAs, and the signing key exists only in the sign step. Enforced: `.github/workflows/release.yml`.
- sinks: replacing the AppImage; opening the release page.

### S7 User interface
- paths: `src/**`
- reached by: P1, P2, P3 (through strings the backend passes on), P5
- input: scanner names and models, error messages, OCR text, session data
- invariants:
  - I12 The webview runs under the CSP in `src-tauri/tauri.conf.json` `app.security.csp` (no remote scripts). Enforced: Tauri.
- sinks: rendering of strings; calls to commands.

### S8 WS-Scan listener (network scanner's Scan button, 0.9.1)
- paths: `crates/scannix-core/src/backend/wsd.rs`, `src-tauri/src/buttons.rs`
- reached by: P2 (the chosen network scanner); any host on the local network can try to connect while the setting is on
- input: WS-Discovery ProbeMatches (UDP), metadata and subscription answers from the scanner, HTTP requests to the listener
- invariants:
  - I24 The listener runs only while "Scan when the scanner's button is pressed" is on for a network scanner (off by default), and stops (with Unsubscribe) when it's turned off, the scanner changes or the app quits. Enforced: `src-tauri/src/buttons.rs` `watch`, `ButtonWatch::stop`, `shutdown`.
  - I25 The listener binds only the local address facing the scanner, hangs up on every peer but the scanner's IP, answers only `POST` to `/scannix/<random token>`, reads at most 16 KB of headers and 64 KB of body within 5 s, and serves 4 connections at a time. Enforced: `crates/scannix-core/src/backend/wsd.rs` `Listener`, `read_request`.
  - I26 A press counts only for a `ScanAvailableEvent` whose echoed identifier (when present) is this subscription's secret; it only triggers a scan with the user's own settings, at most once per 3 s, never during a scan. Enforced: `wsd.rs` `is_scan_event`; `buttons.rs` `watch_network`.
  - I27 SOAP requests go only to the scanner's own address (metadata services on other hosts are ignored), without proxy or redirects, with capped answers. Enforced: `wsd.rs` `scan_service`, `client`, `soap`.
- sinks: a scan of the chosen scanner (as if Scan were clicked); the computer's short host name is sent to the scanner as the destination name.

### S9 Dust & scratch brush (0.10.0)
- paths: `crates/scannix-core/src/imaging/restore.rs`, `crates/scannix-core/src/session.rs` (`restore_mask_png`), `src-tauri/src/images.rs` (`mask`)
- reached by: the user's own edits; a session file on disk
- invariants:
  - I28 Brush strokes are bounded whatever the session file holds: the newest 500 strokes, 4000 points each, radius at most 10 % of the page, non-finite numbers dropped; the mask is computed at view size, never on the full scan in the app. Enforced: `restore.rs` `find_mask`, `paint_stroke`.
- sinks: pixels of the shown and exported page; the scan itself is never changed.

### S10 AI photo restore models (0.11.0)
- paths: `crates/scannix-core/src/imaging/ai.rs`, `src-tauri/src/ai.rs`
- reached by: the network (the model download from GitHub); the model files on disk (anyone who can write the user's data folder)
- input: two ONNX files (~100 MB) downloaded over HTTPS; photos from the user's own scans
- invariants:
  - I29 Nothing is downloaded or loaded unless "Optional AI models" is on (off by default, asked in setup); turning it off unloads the models. Enforced: `src-tauri/src/ai.rs` `allowed`, `ai_status`, `ai_download`.
  - I30 Each model's size and SHA-256 are pinned in the app; a download is hashed while it streams, written to a `.part` file and only renamed into place when it matches; every load re-reads and re-hashes the file and hands the runtime exactly those verified bytes (no check-then-open gap). Enforced: `ai.rs` `download`, `read_verified`, `load`.
  - I31 The download only follows HTTPS redirects to github.com and *.githubusercontent.com (at most 5), never through a proxy setting it didn't ask for, with connect and total timeouts. Enforced: `ai.rs` `download`.
  - I32 Photos never leave the computer: inference runs locally on the CPU and ONNX Runtime's telemetry is switched off. Enforced: `ai.rs` `env` (`with_telemetry(false)`).
  - I33 Work stays bounded: detection at 256 px on the short side, fill on a copy at most 1280 px long, in 512 px tiles, with bounded caches (16 detections, 96 tiles). Enforced: `ai.rs` `detect`, `fill`.
- sinks: pixels of the shown and exported page; the models folder under the app's data folder.

## Global invariants
- G1 Nothing leaves the computer except requests to scanners the user uses and the update check. Enforced: no other network client in the code.
