//! Commands the UI calls. Errors reach the UI as plain, user-readable strings.

use std::sync::Arc;

use scannix_core::Error;
use scannix_core::model::{DuplexMode, GroupId, PageId, ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus};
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

/// How a call to `start_scan` / `continue_manual_duplex` ended.
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ScanResult {
    Completed { kept: u32, skipped: u32 },
    AwaitingFlip { fronts: u32 },
    Cancelled,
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
    match r {
        Ok(ScanOutcome::Completed { kept, skipped }) => Ok(ScanResult::Completed { kept, skipped }),
        Ok(ScanOutcome::AwaitingFlip(p)) => Ok(ScanResult::AwaitingFlip { fronts: p.fronts.len() as u32 }),
        Err(Error::Cancelled) => Ok(ScanResult::Cancelled),
        Err(e) => Err(e.to_string()),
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
    let result = async {
        *state.pending.lock().await = None;
        let device = state.registry.open(&request.scanner_id).await?;
        let out = scan::run_scan(&state.ctx, device, request, cancel, emitter(on_event)).await;
        if let Ok(ScanOutcome::AwaitingFlip(p)) = &out {
            *state.pending.lock().await = Some(p.clone());
        }
        out
    }
    .await;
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
    let result = async {
        let device = state.registry.open(&pending.request.scanner_id).await?;
        scan::continue_manual_duplex(&state.ctx, device, pending, cancel, emitter(on_event)).await
    }
    .await;
    // Keep the fronts if pass 2 was cancelled or failed, so the user can retry it.
    if result.is_ok() {
        *state.pending.lock().await = None;
    }
    state.end_job();
    finish(result)
}

/// Drop the fronts of an unfinished manual duplex scan.
#[tauri::command]
pub async fn discard_manual_duplex(state: State<'_, AppState>) -> CmdResult<()> {
    *state.pending.lock().await = None;
    let s = state.ctx.session.lock().await;
    state.ctx.store.collect_garbage(&s).map_err(msg)
}

#[tauri::command]
pub fn cancel_scan(state: State<'_, AppState>) {
    if let Some(token) = state.job.lock().unwrap().as_ref() {
        token.cancel();
    }
}

/// Apply an edit to the session, save it, return the new state.
async fn edit(state: &AppState, f: impl FnOnce(&mut Session) -> Result<(), Error>) -> CmdResult<Session> {
    let mut s = state.ctx.session.lock().await;
    f(&mut s).map_err(msg)?;
    state.ctx.store.save(&s).map_err(msg)?;
    Ok(s.clone())
}

#[tauri::command]
pub async fn create_group(state: State<'_, AppState>, name: Option<String>) -> CmdResult<Session> {
    edit(&state, |s| {
        s.create_group(name);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn rename_group(state: State<'_, AppState>, group: GroupId, name: String) -> CmdResult<Session> {
    edit(&state, |s| s.rename_group(group, name)).await
}

#[tauri::command]
pub async fn set_active_group(state: State<'_, AppState>, group: GroupId) -> CmdResult<Session> {
    edit(&state, |s| s.set_active_group(group)).await
}

#[tauri::command]
pub async fn delete_group(state: State<'_, AppState>, group: GroupId) -> CmdResult<Session> {
    edit(&state, |s| s.delete_group(group)).await
}

#[tauri::command]
pub async fn move_page(state: State<'_, AppState>, page: PageId, group: GroupId, index: Option<u32>) -> CmdResult<Session> {
    edit(&state, |s| s.move_page(page, group, index.map(|i| i as usize))).await
}

#[tauri::command]
pub async fn restore_blank(state: State<'_, AppState>, page: PageId) -> CmdResult<Session> {
    edit(&state, |s| s.restore_blank(page)).await
}

#[tauri::command]
pub async fn delete_page(state: State<'_, AppState>, page: PageId) -> CmdResult<Session> {
    edit(&state, |s| s.delete_page(page)).await
}
