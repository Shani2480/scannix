//! Scanner buttons: while Scannix is open and the user turned it on, the chosen scanner's
//! buttons are read a few times a second. A press reaches the window as a `scanner-button`
//! event; the window decides what to scan. Reading pauses while a scan runs, and Scannix stays
//! out of the way when scanbd (the system's button daemon) is running.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use scannix_core::backend::ScannerDevice;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

const POLL: Duration = Duration::from_millis(300);
/// A press counts once; the next one is heard after this.
const SETTLE: Duration = Duration::from_secs(3);

/// What listening to a scanner's buttons found.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum ButtonSupport {
    Off,
    Listening,
    /// The scanner (or its driver) doesn't report its buttons.
    NoButtons,
    /// scanbd is running and owns the buttons.
    Scanbd,
    Failed { message: String },
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ButtonPress {
    pub scanner_id: String,
    pub button: String,
}

#[derive(Default)]
pub struct ButtonWatch {
    /// The scanner being listened to; commands for it share this device (most USB drivers allow
    /// only one open handle).
    pub watched: tokio::sync::Mutex<Option<(String, Arc<dyn ScannerDevice>)>>,
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl ButtonWatch {
    async fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        *self.watched.lock().await = None;
    }
}

/// scanbd (or its helper scanbm) is running: it opens the scanner itself to read the buttons.
fn scanbd_running() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|e| {
        e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
            && std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| matches!(c.trim(), "scanbd" | "scanbm"))
    })
}

/// Listen to `scanner_id`'s buttons, or stop listening (`None`).
pub async fn watch(app: &AppHandle, scanner_id: Option<String>) -> ButtonSupport {
    let state = app.state::<AppState>();
    state.buttons.stop().await;
    let Some(id) = scanner_id else { return ButtonSupport::Off };
    if scanbd_running() {
        return ButtonSupport::Scanbd;
    }
    let device = match state.registry.open(&id).await {
        Ok(d) => d,
        Err(e) => return ButtonSupport::Failed { message: e.to_string() },
    };
    match device.pressed_buttons().await {
        Ok(None) => return ButtonSupport::NoButtons,
        Err(e) => return ButtonSupport::Failed { message: e.to_string() },
        Ok(Some(_)) => {}
    }
    *state.buttons.watched.lock().await = Some((id.clone(), device.clone()));
    let app = app.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut held: Vec<String> = Vec::new();
        let mut quiet_until = tokio::time::Instant::now();
        loop {
            tokio::time::sleep(POLL).await;
            let state = app.state::<AppState>();
            // Never read the buttons while Scannix itself is scanning.
            if state.job.lock().unwrap().is_some() {
                held.clear();
                continue;
            }
            let pressed = match device.pressed_buttons().await {
                Ok(Some(p)) => p,
                Ok(None) => continue,
                Err(e) => {
                    tracing::debug!("reading scanner buttons failed: {e}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            };
            let now = tokio::time::Instant::now();
            if let Some(b) = pressed.iter().find(|b| !held.contains(b))
                && now >= quiet_until
            {
                quiet_until = now + SETTLE;
                let _ = app.emit("scanner-button", ButtonPress { scanner_id: id.clone(), button: b.clone() });
            }
            held = pressed;
        }
    });
    *state.buttons.task.lock().unwrap() = Some(task);
    ButtonSupport::Listening
}
