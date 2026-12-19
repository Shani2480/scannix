//! Commands the UI calls. Errors reach the UI as plain, user-readable strings.

use std::sync::Arc;

use scannix_core::Error;
use scannix_core::history::HistoryState;
use scannix_core::model::{
    DuplexMode, GroupId, PageId, PresetId, ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus, WorkflowPreset,
};
use scannix_core::settings::AppSettings;
use scannix_core::scan::{self, Emit, Preview, ScanEvent, ScanOutcome, ScanRequest};
use scannix_core::session::Session;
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
    Completed { kept: u32, skipped: u32 },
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
    let dev = state.registry.open(&scanner_id).await.map_err(msg)?;
    dev.capabilities().await.map_err(msg)
}

#[tauri::command]
pub async fn scanner_status(state: State<'_, AppState>, scanner_id: String) -> CmdResult<ScannerStatus> {
    let dev = state.registry.open(&scanner_id).await.map_err(msg)?;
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
        let dev = state.registry.open(&scanner_id).await?;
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
        Ok(ScanOutcome::Completed { kept, skipped }) => ScanResult::Completed { kept, skipped },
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
        let device = state.registry.open(&request.scanner_id).await?;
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
        let device = state.registry.open(&pending.request.scanner_id).await?;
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

/// Rebuild page renditions whose rotation changed (off the async threads).
async fn sync_renditions(state: &AppState, before: &Session, after: &Session) -> CmdResult<()> {
    let needs = after.pages.iter().any(|p| before.page(p.id).is_some_and(|o| o.edits.quarter_turns != p.edits.quarter_turns));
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

/// Save the current scan choices as a new preset (AI and export options start at their defaults).
#[tauri::command]
pub fn create_preset(state: State<'_, AppState>, name: String, request: ScanRequest) -> CmdResult<Vec<WorkflowPreset>> {
    let preset = WorkflowPreset {
        id: uuid::Uuid::new_v4(),
        name,
        scan: request.settings,
        duplex: request.duplex,
        blank: request.blank,
        grouping: request.grouping,
        ai: Default::default(),
        export: Default::default(),
    };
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
