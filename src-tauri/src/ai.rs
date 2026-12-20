//! Opt-in AI photo restore: download, load and remove the models (see
//! `scannix_core::imaging::ai`). Nothing is downloaded or loaded unless "Optional AI models" is on.

use std::sync::Mutex;

use scannix_core::imaging::ai;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

use crate::state::AppState;

static DOWNLOAD: Mutex<Option<CancellationToken>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum AiStatus {
    /// "Optional AI models" is off.
    Off,
    /// Allowed, not downloaded yet.
    Absent { bytes: f64 },
    Downloading,
    /// Downloaded and loaded.
    Ready,
    Failed { message: String },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AiProgress {
    pub done: f64,
    pub total: f64,
}

fn dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map(|d| ai::dir_in(&d)).map_err(|e| e.to_string())
}

fn allowed(state: &AppState) -> bool {
    state.settings.get().ai_models
}

fn status_now(state: &AppState) -> AiStatus {
    if !allowed(state) {
        AiStatus::Off
    } else if DOWNLOAD.lock().unwrap().is_some() {
        AiStatus::Downloading
    } else if ai::ready() {
        AiStatus::Ready
    } else {
        AiStatus::Absent { bytes: ai::download_bytes() as f64 }
    }
}

/// Where the models stand; loads them when they're on disk and allowed.
#[tauri::command]
pub async fn ai_status(app: AppHandle, state: State<'_, AppState>) -> Result<AiStatus, String> {
    if !allowed(&state) {
        ai::unload();
        return Ok(AiStatus::Off);
    }
    let d = dir(&app)?;
    if !ai::ready() && DOWNLOAD.lock().unwrap().is_none() && ai::installed(&d) {
        let loaded = tauri::async_runtime::spawn_blocking(move || ai::load(&d)).await.map_err(|e| e.to_string())?;
        if let Err(e) = loaded {
            return Ok(AiStatus::Failed { message: e.to_string() });
        }
    }
    Ok(status_now(&state))
}

/// Download (about 100 MB, progress as `ai-progress`), check and load the models.
#[tauri::command]
pub async fn ai_download(app: AppHandle, state: State<'_, AppState>) -> Result<AiStatus, String> {
    if !allowed(&state) {
        return Err("Turn on Optional AI models first.".into());
    }
    let token = {
        let mut g = DOWNLOAD.lock().unwrap();
        if g.is_some() {
            return Ok(AiStatus::Downloading);
        }
        let t = CancellationToken::new();
        *g = Some(t.clone());
        t
    };
    let d = dir(&app)?;
    let emitter = app.clone();
    let result = ai::download(&d, move |done, total| {
        let _ = emitter.emit("ai-progress", AiProgress { done: done as f64, total: total as f64 });
    }, token)
    .await;
    *DOWNLOAD.lock().unwrap() = None;
    match result {
        Ok(()) => {
            let loaded = tauri::async_runtime::spawn_blocking(move || ai::load(&d)).await.map_err(|e| e.to_string())?;
            Ok(match loaded {
                Ok(()) => AiStatus::Ready,
                Err(e) => AiStatus::Failed { message: e.to_string() },
            })
        }
        Err(scannix_core::Error::Cancelled) => Ok(status_now(&state)),
        Err(e) => Ok(AiStatus::Failed { message: e.to_string() }),
    }
}

#[tauri::command]
pub fn ai_cancel_download() {
    if let Some(t) = DOWNLOAD.lock().unwrap().as_ref() {
        t.cancel();
    }
}

/// Delete the downloaded models.
#[tauri::command]
pub fn ai_remove(app: AppHandle, state: State<'_, AppState>) -> Result<AiStatus, String> {
    ai::remove(&dir(&app)?).map_err(|e| e.to_string())?;
    Ok(status_now(&state))
}
