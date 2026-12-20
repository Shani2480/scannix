//! Commands the UI calls. Errors reach the UI as plain, user-readable strings.

use std::sync::Arc;

use scannix_core::Error;
use scannix_core::history::HistoryState;
use scannix_core::export::{self, ExportEvent, ExportRequest, ExportSummary};
use scannix_core::imaging::{self, ocr::OcrSupport};
use scannix_core::model::{
    DetectedRegion, DuplexMode, ExportFormat, ExportOptions, GroupId, ItemKind, PageDocument, PageEdits, PageId, PageOrigin, PresetId, ScanArea, ScanSettings, ScannerCapabilities,
    ScannerInfo, ScannerStatus, WorkflowPreset,
};
use scannix_core::settings::AppSettings;
use scannix_core::scan::{self, Emit, Preview, ScanEvent, ScanOutcome, ScanRequest};
use scannix_core::session::{Rendition, Session};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;

use crate::state::AppState;

type CmdResult<T> = Result<T, String>;

fn msg(e: Error) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    /// The web view is likely rendering without GPU help; the UI defaults to reduced glass.
    pub software_rendering: bool,
    /// Debug builds only: `SCANNIX_DEMO` names a scripted walkthrough for screenshots.
    pub demo: Option<String>,
    /// Why USB scanners through SANE aren't available, if they aren't (Linux only).
    pub sane_note: Option<String>,
}

/// Why a scan stopped early, so the UI can show the matching fix.
#[derive(Debug, Clone, Copy, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum FailReason {
    PaperJam,
    CoverOpen,
    FeederEmpty,
    Busy,
    Unreachable,
    Other,
}

/// How a call to `start_scan` / `continue_manual_duplex` ended.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ScanResult {
    Completed { kept: u32, skipped: u32, duplicates: u32 },
    AwaitingFlip { fronts: u32 },
    Cancelled,
    Failed { reason: FailReason, message: String },
}

/// The session after an edit, with what Undo / Redo would do next.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EditResult {
    pub session: Session,
    pub history: HistoryState,
}

/// The result of Undo / Redo: which step it was, and the session after it.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StepResult {
    pub label: String,
    pub result: EditResult,
}

/// How this build can update itself.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSupport {
    /// The updater can replace this build in place (AppImage on Linux). Otherwise the UI only
    /// tells the user and links to the download page.
    pub self_update: bool,
}

#[tauri::command]
pub fn app_info(app: tauri::AppHandle) -> AppInfo {
    let set = |k: &str| std::env::var(k).is_ok_and(|v| !v.is_empty() && v != "0");
    let software_rendering = set("LIBGL_ALWAYS_SOFTWARE")
        || set("WEBKIT_DISABLE_COMPOSITING_MODE")
        || std::env::var("GSK_RENDERER").is_ok_and(|v| v == "cairo");
    let demo = if cfg!(debug_assertions) { std::env::var("SCANNIX_DEMO").ok() } else { None };
    #[cfg(target_os = "linux")]
    let sane_note = scannix_core::backend::sane::SaneDiscovery::unavailable_reason();
    #[cfg(not(target_os = "linux"))]
    let sane_note = None;
    AppInfo { version: app.package_info().version.to_string(), software_rendering, demo, sane_note }
}

#[tauri::command]
pub async fn list_scanners(state: State<'_, AppState>) -> CmdResult<Vec<ScannerInfo>> {
    Ok(state.registry.discover_all().await)
}

#[tauri::command]
pub async fn scanner_capabilities(state: State<'_, AppState>, scanner_id: String) -> CmdResult<ScannerCapabilities> {
    let dev = state.device(&scanner_id).await.map_err(msg)?;
    dev.capabilities().await.map_err(msg)
}

#[tauri::command]
pub async fn scanner_status(state: State<'_, AppState>, scanner_id: String) -> CmdResult<ScannerStatus> {
    let dev = state.device(&scanner_id).await.map_err(msg)?;
    Ok(dev.status().await.unwrap_or(ScannerStatus::Offline))
}

/// Find an eSCL scanner at an address the user typed and remember it.
#[tauri::command]
pub async fn add_scanner(state: State<'_, AppState>, address: String, allow_self_signed: bool) -> CmdResult<ScannerInfo> {
    let info = state.escl.add_by_address(&address, allow_self_signed).await.map_err(msg)?;
    // Refresh the registry so the new id opens without another search.
    state.registry.discover_all().await;
    Ok(info)
}

#[tauri::command]
pub async fn remove_scanner(state: State<'_, AppState>, scanner_id: String) -> CmdResult<bool> {
    state.escl.remove_saved(&scanner_id).map_err(msg)
}

/// Scanners added by address (the ones that can be forgotten, and re-added on Undo).
#[tauri::command]
pub fn saved_scanners(state: State<'_, AppState>) -> Vec<scannix_core::backend::escl::SavedScanner> {
    state.escl.saved()
}

/// Low-resolution scan of the whole flatbed for choosing an area; served at
/// `scannix://localhost/preview`.
#[tauri::command]
pub async fn preview_scan(
    state: State<'_, AppState>,
    scanner_id: String,
    settings: ScanSettings,
    on_event: Channel<ScanEvent>,
) -> CmdResult<Option<Preview>> {
    let cancel = state.begin_job()?;
    let r = async {
        let dev = state.device(&scanner_id).await?;
        scan::preview(&state.ctx.store, dev, &settings, cancel, emitter(on_event)).await
    }
    .await;
    state.end_job();
    match r {
        Ok(p) => Ok(Some(p)),
        Err(Error::Cancelled) => Ok(None),
        Err(e) => Err(msg(e)),
    }
}

#[tauri::command]
pub async fn get_session(state: State<'_, AppState>) -> CmdResult<Session> {
    Ok(state.ctx.session.lock().await.clone())
}

fn emitter(channel: Channel<ScanEvent>) -> Emit {
    Arc::new(move |e| {
        if let Err(err) = channel.send(e) {
            tracing::debug!("scan event not delivered: {err}");
        }
    })
}

fn finish(r: Result<ScanOutcome, Error>) -> CmdResult<ScanResult> {
    Ok(match r {
        Ok(ScanOutcome::Completed { kept, skipped, duplicates }) => ScanResult::Completed { kept, skipped, duplicates },
        Ok(ScanOutcome::AwaitingFlip(p)) => ScanResult::AwaitingFlip { fronts: p.fronts.len() as u32 },
        Err(Error::Cancelled) => ScanResult::Cancelled,
        Err(e) => {
            let reason = match &e {
                Error::PaperJam => FailReason::PaperJam,
                Error::CoverOpen => FailReason::CoverOpen,
                Error::FeederEmpty => FailReason::FeederEmpty,
                Error::Busy => FailReason::Busy,
                Error::Unreachable(_) | Error::ScannerNotFound(_) => FailReason::Unreachable,
                _ => FailReason::Other,
            };
            ScanResult::Failed { reason, message: e.to_string() }
        }
    })
}

/// Snapshot the session before a scan so the whole scan can be undone; forgotten again if the
/// scan added nothing.
async fn record_scan_start(state: &AppState) -> Session {
    let before = state.ctx.session.lock().await.clone();
    state.history.lock().unwrap().record("Scan", before.clone());
    before
}

async fn settle_scan_history(state: &AppState, before: &Session) {
    if *state.ctx.session.lock().await == *before {
        state.history.lock().unwrap().forget_last();
    }
}

/// Scan with the given settings. Progress and session updates stream through `on_event`.
#[tauri::command]
pub async fn start_scan(
    state: State<'_, AppState>,
    request: ScanRequest,
    on_event: Channel<ScanEvent>,
) -> CmdResult<ScanResult> {
    let cancel = state.begin_job()?;
    let before = record_scan_start(&state).await;
    let result = async {
        *state.pending.lock().await = None;
        *state.discarded.lock().await = None;
        let device = state.device(&request.scanner_id).await?;
        let out = scan::run_scan(&state.ctx, device, request, cancel, emitter(on_event)).await;
        if let Ok(ScanOutcome::AwaitingFlip(p)) = &out {
            *state.pending.lock().await = Some(p.clone());
        }
        out
    }
    .await;
    settle_scan_history(&state, &before).await;
    state.end_job();
    finish(result)
}

/// Manual duplex pass 2, after the user turned the stack over. The flip options chosen in the
/// wizard replace the ones the scan started with.
#[tauri::command]
pub async fn continue_manual_duplex(
    state: State<'_, AppState>,
    reverse_even: bool,
    rotate_even_180: bool,
    on_event: Channel<ScanEvent>,
) -> CmdResult<ScanResult> {
    let Some(mut pending) = state.pending.lock().await.clone() else {
        return Err("There is no two-sided scan waiting for its second pass.".into());
    };
    pending.request.duplex = DuplexMode::Manual { reverse_even, rotate_even_180 };
    let cancel = state.begin_job()?;
    let before = record_scan_start(&state).await;
    let result = async {
        let device = state.device(&pending.request.scanner_id).await?;
        scan::continue_manual_duplex(&state.ctx, device, pending, cancel, emitter(on_event)).await
    }
    .await;
    settle_scan_history(&state, &before).await;
    // Keep the fronts if pass 2 was cancelled or failed, so the user can retry it.
    if result.is_ok() {
        *state.pending.lock().await = None;
    }
    state.end_job();
    finish(result)
}

/// Drop the fronts of an unfinished manual duplex scan. They are kept aside until the next scan,
/// so [`restore_manual_duplex`] can undo this; their files go at the next start.
#[tauri::command]
pub async fn discard_manual_duplex(state: State<'_, AppState>) -> CmdResult<()> {
    let p = state.pending.lock().await.take();
    *state.discarded.lock().await = p;
    Ok(())
}

/// Undo a discard: the fronts wait for the flip again. Returns how many there are.
#[tauri::command]
pub async fn restore_manual_duplex(state: State<'_, AppState>) -> CmdResult<Option<u32>> {
    let Some(p) = state.discarded.lock().await.take() else { return Ok(None) };
    let n = p.fronts.len() as u32;
    *state.pending.lock().await = Some(p);
    Ok(Some(n))
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, AppState>) {
    if let Some(token) = state.job.lock().unwrap().as_ref() {
        token.cancel();
    }
}

/// Apply an edit to the session, save it, return the new state. `label` names the step for
/// Undo (`None` = not undoable, e.g. choosing the active group).
async fn edit(state: &AppState, label: Option<&str>, f: impl FnOnce(&mut Session) -> Result<(), Error>) -> CmdResult<EditResult> {
    let mut s = state.ctx.session.lock().await;
    let before = s.clone();
    f(&mut s).map_err(msg)?;
    if *s == before {
        return Ok(EditResult { session: s.clone(), history: state.history.lock().unwrap().state() });
    }
    state.ctx.store.save(&s).map_err(msg)?;
    sync_renditions(state, &before, &s).await?;
    let mut h = state.history.lock().unwrap();
    if let Some(label) = label {
        h.record(label, before);
    }
    Ok(EditResult { session: s.clone(), history: h.state() })
}

/// Rebuild page renditions whose edits changed (off the async threads).
async fn sync_renditions(state: &AppState, before: &Session, after: &Session) -> CmdResult<()> {
    let needs = after.pages.iter().any(|p| before.page(p.id).is_some_and(|o| o.edits != p.edits));
    if !needs {
        return Ok(());
    }
    let (store, before, after) = (state.ctx.store.clone(), before.clone(), after.clone());
    tokio::task::spawn_blocking(move || store.sync_renditions(&before, &after))
        .await
        .map_err(|e| e.to_string())?
        .map_err(msg)
}

#[tauri::command]
pub async fn create_group(state: State<'_, AppState>, name: Option<String>) -> CmdResult<EditResult> {
    edit(&state, Some("New group"), |s| {
        s.create_group(name);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn rename_group(state: State<'_, AppState>, group: GroupId, name: String) -> CmdResult<EditResult> {
    edit(&state, Some("Rename group"), |s| s.rename_group(group, name)).await
}

#[tauri::command]
pub async fn set_active_group(state: State<'_, AppState>, group: GroupId) -> CmdResult<EditResult> {
    edit(&state, None, |s| s.set_active_group(group)).await
}

#[tauri::command]
pub async fn delete_group(state: State<'_, AppState>, group: GroupId) -> CmdResult<EditResult> {
    edit(&state, Some("Delete group"), |s| s.delete_group(group)).await
}

#[tauri::command]
pub async fn merge_group(state: State<'_, AppState>, group: GroupId) -> CmdResult<EditResult> {
    edit(&state, Some("Merge groups"), |s| s.merge_into_previous(group).map(|_| ())).await
}

#[tauri::command]
pub async fn move_page(state: State<'_, AppState>, page: PageId, group: GroupId, index: Option<u32>) -> CmdResult<EditResult> {
    edit(&state, Some("Move page"), |s| s.move_page(page, group, index.map(|i| i as usize))).await
}

#[tauri::command]
pub async fn restore_blank(state: State<'_, AppState>, page: PageId) -> CmdResult<EditResult> {
    edit(&state, Some("Restore blank page"), |s| s.restore_blank(page)).await
}

#[tauri::command]
pub async fn delete_page(state: State<'_, AppState>, page: PageId) -> CmdResult<EditResult> {
    edit(&state, Some("Delete page"), |s| s.delete_page(page)).await
}

/// Turn pages by quarter turns (positive = clockwise).
#[tauri::command]
pub async fn rotate_pages(state: State<'_, AppState>, pages: Vec<PageId>, quarter_turns: i8) -> CmdResult<EditResult> {
    edit(&state, Some("Rotate"), |s| pages.iter().try_for_each(|p| s.rotate_page(*p, quarter_turns))).await
}

async fn step(state: &AppState, forward: bool) -> CmdResult<Option<StepResult>> {
    if state.busy() {
        return Err("Wait for the scan to finish first.".into());
    }
    let mut s = state.ctx.session.lock().await;
    let taken = {
        let mut h = state.history.lock().unwrap();
        if forward { h.redo(&s) } else { h.undo(&s) }
    };
    let Some((label, next)) = taken else { return Ok(None) };
    let before = std::mem::replace(&mut *s, next);
    state.ctx.store.save(&s).map_err(msg)?;
    sync_renditions(state, &before, &s).await?;
    let history = state.history.lock().unwrap().state();
    Ok(Some(StepResult { label, result: EditResult { session: s.clone(), history } }))
}

#[tauri::command]
pub async fn undo(state: State<'_, AppState>) -> CmdResult<Option<StepResult>> {
    step(&state, false).await
}

#[tauri::command]
pub async fn redo(state: State<'_, AppState>) -> CmdResult<Option<StepResult>> {
    step(&state, true).await
}

#[tauri::command]
pub fn history_state(state: State<'_, AppState>) -> HistoryState {
    state.history.lock().unwrap().state()
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> CmdResult<()> {
    state.settings.update(|s| *s = settings).map_err(msg)
}

#[tauri::command]
pub fn list_presets(state: State<'_, AppState>) -> Vec<WorkflowPreset> {
    state.presets.get().0
}

/// Add a preset, or replace the one with the same id. Returns the new list.
#[tauri::command]
pub fn save_preset(state: State<'_, AppState>, preset: WorkflowPreset) -> CmdResult<Vec<WorkflowPreset>> {
    let name = preset.name.trim().to_string();
    if name.is_empty() {
        return Err("A preset needs a name.".into());
    }
    state
        .presets
        .update(|l| match l.0.iter_mut().find(|p| p.id == preset.id) {
            Some(p) => *p = WorkflowPreset { name, ..preset },
            None => l.0.push(WorkflowPreset { name, ..preset }),
        })
        .map_err(msg)?;
    Ok(state.presets.get().0)
}

/// Save the current scan choices as a new preset (export options start at their defaults).
#[tauri::command]
pub fn create_preset(state: State<'_, AppState>, name: String, request: ScanRequest, split_items: bool, revive_photos: bool) -> CmdResult<Vec<WorkflowPreset>> {
    let mut preset = WorkflowPreset {
        id: uuid::Uuid::new_v4(),
        name,
        scan: request.settings,
        duplex: request.duplex,
        blank: request.blank,
        grouping: request.grouping,
        ai: Default::default(),
        export: Default::default(),
    };
    preset.ai.auto_straighten = request.auto_straighten;
    preset.ai.split_multiple = split_items;
    preset.ai.clean_documents = request.clean_documents;
    preset.ai.revive_photos = revive_photos;
    save_preset(state, preset)
}

#[tauri::command]
pub fn delete_preset(state: State<'_, AppState>, id: PresetId) -> CmdResult<Vec<WorkflowPreset>> {
    state.presets.update(|l| l.0.retain(|p| p.id != id)).map_err(msg)?;
    Ok(state.presets.get().0)
}

#[tauri::command]
pub fn update_support() -> UpdateSupport {
    // Only an AppImage can replace itself; packages are updated by the system's package manager.
    let self_update = !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some();
    UpdateSupport { self_update }
}

// ── Clean-up and computer vision (Phase 4) ──────────────────────────────────────────────────────

/// Run blocking image work off the async threads.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Error> + Send + 'static) -> CmdResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| e.to_string())?.map_err(msg)
}

/// The raw scan of a page in the current session.
async fn raw_of(state: &AppState, page: PageId) -> CmdResult<(uuid::Uuid, PageDocument, image::DynamicImage)> {
    let (sid, doc) = {
        let s = state.ctx.session.lock().await;
        (s.id, s.page(page).cloned().ok_or_else(|| msg(Error::PageNotFound))?)
    };
    let path = state.ctx.store.page_path(sid, page, Rendition::Raw);
    let img = blocking(move || Ok(image::open(path)?)).await?;
    Ok((sid, doc, img))
}

/// Replace a page's edits (straighten, crop, tone, turns). One Undo step per call.
#[tauri::command]
pub async fn set_page_edits(state: State<'_, AppState>, page: PageId, edits: PageEdits, label: Option<String>) -> CmdResult<EditResult> {
    let label = label.unwrap_or_else(|| "Adjust page".into());
    edit(&state, Some(&label), |s| s.set_edits(page, edits)).await
}

/// Straighten pages and crop the background around them. Pages that already look straight keep
/// their edits.
#[tauri::command]
pub async fn auto_straighten(state: State<'_, AppState>, pages: Vec<PageId>) -> CmdResult<EditResult> {
    let mut found = Vec::new();
    for page in pages {
        let (_, doc, raw) = raw_of(&state, page).await?;
        if let Some((deskew, crop)) = blocking(move || Ok(imaging::edit::auto_straighten(&raw))).await? {
            found.push((page, PageEdits { deskew_deg: deskew, crop, ..doc.edits }));
        }
    }
    edit(&state, Some("Straighten"), |s| found.into_iter().try_for_each(|(p, e)| s.set_edits(p, e))).await
}

/// Items lying on a flatbed scan. Corners are in raw-scan pixels.
#[tauri::command]
pub async fn detect_items(state: State<'_, AppState>, page: PageId) -> CmdResult<Vec<DetectedRegion>> {
    let (_, doc, raw) = raw_of(&state, page).await?;
    blocking(move || Ok(imaging::detect::detect_items(&raw, doc.dpi))).await
}

/// The part of the glass to scan for items chosen on the preview (mm, with a small margin).
#[tauri::command]
pub fn area_for_items(items: Vec<DetectedRegion>, bed_width_mm: f32, bed_height_mm: f32) -> Option<ScanArea> {
    imaging::detect::area_around(&items, (bed_width_mm, bed_height_mm), 4.0)
}

/// Frames for items chosen on the preview, on the sharp scan of `area` that became `page`:
/// found again on the scan where possible, so the cut follows each item's real edges.
#[tauri::command]
pub async fn fit_items(state: State<'_, AppState>, page: PageId, items: Vec<DetectedRegion>, area: ScanArea) -> CmdResult<Vec<DetectedRegion>> {
    let (_, doc, raw) = raw_of(&state, page).await?;
    blocking(move || {
        let found = imaging::detect::detect_items(&raw, doc.dpi);
        Ok(imaging::detect::fit_to_scan(&items, area, doc.dpi, raw.width(), raw.height(), &found))
    })
    .await
}

/// Cut the given regions out of a page as new pages and put them where the page was (or in a
/// group per kind). The original page goes; Undo brings it back.
#[tauri::command]
pub async fn apply_split(
    state: State<'_, AppState>,
    page: PageId,
    regions: Vec<DetectedRegion>,
    by_kind: bool,
    revive_photos: bool,
    clean_documents: bool,
) -> CmdResult<EditResult> {
    if regions.is_empty() {
        return Err("Mark at least one item to split.".into());
    }
    let (sid, doc, raw) = raw_of(&state, page).await?;
    let store = state.ctx.store.clone();
    let children = blocking(move || {
        let mut out = Vec::new();
        for mut r in regions {
            if r.corners.len() != 4 {
                return Err(Error::Invalid("an item needs four corners".into()));
            }
            // The user may have turned the box: the tilt follows its top edge.
            let (a, b) = (r.corners[0], r.corners[1]);
            r.angle_deg = -(b.y - a.y).atan2(b.x - a.x).to_degrees();
            let img = imaging::edit::extract_region(&raw, &r);
            let id = uuid::Uuid::new_v4();
            // The clean-ups chosen for scanning apply to what was cut out, by kind.
            let edits = PageEdits {
                revive: if revive_photos && r.kind == ItemKind::Photo { REVIVE_ON_SCAN } else { 0.0 },
                clean_document: clean_documents && matches!(r.kind, ItemKind::Document | ItemKind::Receipt),
                ..Default::default()
            };
            store.write_page_images(sid, id, &img, &edits)?;
            out.push(PageDocument {
                id,
                width_px: img.width(),
                height_px: img.height(),
                dpi: doc.dpi,
                color_mode: doc.color_mode,
                side: doc.side,
                scanned_at: doc.scanned_at,
                origin: PageOrigin::Split { parent: doc.id },
                edits,
                blank: None,
                kind: r.kind,
                ocr_text: None,
                duplicate_of: None,
            });
        }
        Ok(out)
    })
    .await?;
    edit(&state, Some("Split items"), |s| s.replace_with_split(page, children, by_kind)).await
}

/// How strongly "Revive colour of photos" works on photos cut from the glass while scanning.
const REVIVE_ON_SCAN: f32 = 0.7;

/// What the system's Tesseract offers; `None` when it isn't installed.
#[tauri::command]
pub async fn ocr_support() -> CmdResult<Option<OcrSupport>> {
    blocking(|| Ok(imaging::ocr::support())).await
}

/// Read the text on pages (as the user sees them) and keep it with each page.
#[tauri::command]
pub async fn recognise_text(state: State<'_, AppState>, pages: Vec<PageId>, languages: String) -> CmdResult<EditResult> {
    if !languages.split('+').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return Err("That language code isn't valid.".into());
    }
    let mut texts = Vec::new();
    for page in pages {
        let (_, doc, raw) = raw_of(&state, page).await?;
        let langs = languages.clone();
        let text = blocking(move || imaging::ocr::recognise(&imaging::edit::apply_edits(&raw, &doc.edits), &langs)).await?;
        texts.push((page, text));
    }
    edit(&state, Some("Read text"), |s| texts.into_iter().try_for_each(|(p, t)| s.set_ocr_text(p, Some(t)))).await
}

/// Turn pages so their text is upright (needs Tesseract's orientation model).
#[tauri::command]
pub async fn auto_orient(state: State<'_, AppState>, pages: Vec<PageId>) -> CmdResult<EditResult> {
    let mut turns = Vec::new();
    for page in pages {
        let (_, doc, raw) = raw_of(&state, page).await?;
        let shown = doc.edits.clone();
        if let Some(t) = blocking(move || imaging::ocr::orientation(&imaging::edit::apply_edits(&raw, &shown))).await?
            && t != 0
        {
            turns.push((page, t as i8));
        }
    }
    edit(&state, Some("Turn upright"), |s| turns.into_iter().try_for_each(|(p, t)| s.rotate_page(p, t))).await
}

// ── Export (Phase 5) ────────────────────────────────────────────────────────────────────────────

/// Where exports go when no folder was chosen yet: the user's Documents folder.
#[tauri::command]
pub fn default_export_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri::Manager;
    app.path().document_dir().or_else(|_| app.path().home_dir()).ok().map(|p| p.to_string_lossy().into_owned())
}

/// One file an export would write, for the dialog's preview.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlannedName {
    pub file: String,
    /// The sender smart names found, and what it was recognised by (to remember a correction).
    pub sender: Option<String>,
    pub sender_key: Option<String>,
    /// None of the file's pages has recognised text yet (smart names read it at export).
    pub unread: bool,
}

/// Look for sensitive text (BSN, IBAN, email, phone, date of birth) on a page as shown, and
/// suggest boxes to black out. Nothing changes until the user accepts them.
#[tauri::command]
pub async fn suggest_redactions(state: State<'_, AppState>, page: PageId, languages: String) -> CmdResult<Vec<scannix_core::model::Redaction>> {
    if !languages.split('+').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return Err("That language code isn't valid.".into());
    }
    let (_, doc, raw) = raw_of(&state, page).await?;
    blocking(move || {
        // Read the page without its boxes, so text already covered is found again (and skipped).
        let bare = PageEdits { redactions: Vec::new(), ..doc.edits.clone() };
        let img = imaging::edit::apply_edits(&raw, &bare);
        let words = imaging::ocr::words(&img, &languages)?;
        let mut found = scannix_core::redact::suggest(&words, img.width(), img.height(), doc.edits.quarter_turns);
        // Leave out what an existing box already covers.
        found.retain(|f| {
            !doc.edits.redactions.iter().any(|r| f.x >= r.x - 0.005 && f.y >= r.y - 0.005 && f.x + f.width <= r.x + r.width + 0.005 && f.y + f.height <= r.y + r.height + 0.005)
        });
        Ok(found)
    })
    .await
}

/// Preview of the file names an export would write, for the dialog.
#[tauri::command]
pub async fn export_plan(
    state: State<'_, AppState>,
    groups: Vec<GroupId>,
    options: ExportOptions,
    senders: std::collections::BTreeMap<String, String>,
) -> CmdResult<Vec<PlannedName>> {
    let s = state.ctx.session.lock().await;
    let ext = match options.format {
        ExportFormat::Pdf => "pdf",
        ExportFormat::Png => "png",
        ExportFormat::Jpeg => "jpg",
        ExportFormat::Webp => "webp",
        ExportFormat::Tiff => "tif",
    };
    Ok(export::plan(&s, &groups, &options, &senders)
        .into_iter()
        .map(|f| PlannedName {
            file: format!("{}.{ext}", f.stem),
            unread: f.facts.is_some() && f.pages.iter().all(|p| p.ocr_text.is_none()),
            sender: f.facts.as_ref().and_then(|x| x.sender.clone()),
            sender_key: f.facts.and_then(|x| x.sender_key),
        })
        .collect())
}

/// Write the export. Progress arrives on `channel`; `cancel_export` stops it between pages.
#[tauri::command]
pub async fn start_export(state: State<'_, AppState>, request: ExportRequest, channel: Channel<ExportEvent>) -> CmdResult<ExportSummary> {
    let token = {
        let mut job = state.export.lock().unwrap();
        if job.is_some() {
            return Err("An export is already running.".into());
        }
        let t = tokio_util::sync::CancellationToken::new();
        *job = Some(t.clone());
        t
    };
    let session = state.ctx.session.lock().await.clone();
    let store = state.ctx.store.clone();
    let library = state.library.clone();
    let result = tokio::task::spawn_blocking(move || export::run(&store, &session, &request, &token, &|e| { let _ = channel.send(e); }, Some(&library)))
        .await
        .map_err(|e| e.to_string());
    *state.export.lock().unwrap() = None;
    result?.map_err(msg)
}

#[tauri::command]
pub fn cancel_export(state: State<'_, AppState>) {
    if let Some(t) = state.export.lock().unwrap().as_ref() {
        t.cancel();
    }
}

// ── Library (0.9) ───────────────────────────────────────────────────────────────────────────────

/// Exported files matching `query` (every word) and `kind`, newest first. Files that were moved
/// or deleted leave the library here.
#[tauri::command]
pub async fn library_list(state: State<'_, AppState>, query: String, kind: Option<String>) -> CmdResult<Vec<scannix_core::library::LibraryEntry>> {
    let lib = state.library.clone();
    blocking(move || lib.list(&query, kind.as_deref())).await
}

fn library_path(state: &AppState, id: uuid::Uuid) -> CmdResult<String> {
    let e = state.library.get(id).ok_or("That file isn't in the library any more.")?;
    if !std::path::Path::new(&e.path).is_file() {
        return Err("The file was moved or deleted.".into());
    }
    Ok(e.path)
}

/// Open an exported file in its usual app. Only files the library recorded can be opened.
#[tauri::command]
pub fn library_open(app: tauri::AppHandle, state: State<'_, AppState>, id: uuid::Uuid) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let path = library_path(&state, id)?;
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// Show an exported file in the file manager.
#[tauri::command]
pub fn library_reveal(app: tauri::AppHandle, state: State<'_, AppState>, id: uuid::Uuid) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let path = library_path(&state, id)?;
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Take a file out of the library; the file itself stays where it is.
#[tauri::command]
pub async fn library_forget(state: State<'_, AppState>, id: uuid::Uuid) -> CmdResult<()> {
    let lib = state.library.clone();
    blocking(move || lib.forget(id)).await
}

// ── Scanner buttons (0.9) ───────────────────────────────────────────────────────────────────────

/// Listen to a scanner's buttons while Scannix is open (`None` stops). A press arrives as a
/// `scanner-button` event.
#[tauri::command]
pub async fn watch_buttons(app: tauri::AppHandle, scanner_id: Option<String>) -> crate::buttons::ButtonSupport {
    crate::buttons::watch(&app, scanner_id).await
}
