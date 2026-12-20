//! Scanner buttons: while Scannix is open and the user turned it on, the chosen scanner's
//! buttons reach the window as a `scanner-button` event; the window decides what to scan.
//! USB (SANE) scanners: the buttons are read a few times a second, paused while a scan runs, and
//! not at all when scanbd (the system's button daemon) is running. Network (eSCL) scanners:
//! WS-Scan — Scannix subscribes to the scanner's Scan button with a destination named after
//! this computer and listens on the local network for the scanner's message (see
//! `scannix_core::backend::wsd`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use scannix_core::backend::ScannerDevice;
use scannix_core::backend::wsd;
use scannix_core::model::Transport;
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
    /// `destination`: for network scanners, the name to pick on the scanner's panel.
    Listening { destination: Option<String> },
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
    /// The network listener (WS-Scan) and the scanner's subscription, to cancel on stop.
    listener: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    subscription: Arc<Mutex<Option<wsd::Subscription>>>,
}

impl ButtonWatch {
    async fn stop(&self) {
        for t in [self.task.lock().unwrap().take(), self.listener.lock().unwrap().take()].into_iter().flatten() {
            t.abort();
        }
        *self.watched.lock().await = None;
        if let Some(sub) = self.subscription.lock().unwrap().take() {
            tauri::async_runtime::spawn(async move { wsd::unsubscribe(&sub).await });
        }
    }

    /// On quit: take Scannix off the scanner's list of destinations (waits a moment at most).
    pub fn shutdown(&self) {
        if let Some(sub) = self.subscription.lock().unwrap().take() {
            let _ = tauri::async_runtime::block_on(async { tokio::time::timeout(Duration::from_secs(2), wsd::unsubscribe(&sub)).await });
        }
    }
}

/// The scanner's IP address, for a network (eSCL over the network, not ipp-usb) scanner.
async fn network_ip(device: &dyn ScannerDevice) -> Option<std::net::IpAddr> {
    let info = device.info();
    if info.transport != Transport::Escl {
        return None;
    }
    let host = info.address?;
    if host.starts_with("USB") {
        return None;
    }
    let bare = host.trim_matches(['[', ']']);
    if let Ok(ip) = bare.parse() {
        return Some(ip);
    }
    tokio::net::lookup_host((bare, 80)).await.ok()?.map(|a| a.ip()).find(|ip| ip.is_ipv4()).or(None)
}

/// WS-Scan: subscribe to the network scanner's Scan button and listen for its message.
async fn watch_network(app: &AppHandle, id: String, device: Arc<dyn ScannerDevice>, ip: std::net::IpAddr) -> ButtonSupport {
    let found = match wsd::probe(Duration::from_secs(3)).await {
        Ok(f) => f,
        Err(e) => return ButtonSupport::Failed { message: e.to_string() },
    };
    let Some(dev) = found.into_iter().find(|d| d.is_at(ip)) else { return ButtonSupport::NoButtons };
    let service = match wsd::scan_service(&dev, ip).await {
        Ok(s) => s,
        Err(_) => return ButtonSupport::NoButtons,
    };
    let listener = match wsd::Listener::bind(ip).await {
        Ok(l) => l,
        Err(e) => return ButtonSupport::Failed { message: format!("couldn't listen for the scanner: {e}") },
    };
    let name = wsd::display_name();
    let (notify_to, secret) = (listener.notify_to.clone(), listener.secret.clone());
    let sub = match wsd::subscribe(&service, &notify_to, &name, &secret).await {
        Ok(s) => s,
        Err(e) => return ButtonSupport::Failed { message: e.to_string() },
    };
    let state = app.state::<AppState>();
    *state.buttons.watched.lock().await = Some((id.clone(), device));
    *state.buttons.subscription.lock().unwrap() = Some(sub.clone());
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    *state.buttons.listener.lock().unwrap() = Some(tauri::async_runtime::spawn(listener.serve(ip, tx)));

    let app = app.clone();
    let shared = state.buttons.subscription.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut renew_at = tokio::time::Instant::now() + (sub.expires / 2).max(Duration::from_secs(30));
        let mut quiet_until = tokio::time::Instant::now();
        loop {
            tokio::select! {
                Some(()) = rx.recv() => {
                    let now = tokio::time::Instant::now();
                    let state = app.state::<AppState>();
                    if now >= quiet_until && state.job.lock().unwrap().is_none() {
                        quiet_until = now + SETTLE;
                        let _ = app.emit("scanner-button", ButtonPress { scanner_id: id.clone(), button: "scan".into() });
                    }
                }
                _ = tokio::time::sleep_until(renew_at) => {
                    let current = shared.lock().unwrap().clone();
                    let Some(current) = current else { break };
                    // Renew; if the scanner forgot us (restart, power cut), subscribe again.
                    let next = match wsd::renew(&current).await {
                        Ok(d) => Some(d),
                        Err(_) => match wsd::subscribe(&service, &notify_to, &name, &secret).await {
                            Ok(s) => {
                                let d = s.expires;
                                *shared.lock().unwrap() = Some(s);
                                Some(d)
                            }
                            Err(e) => {
                                tracing::debug!("WS-Scan subscription lost: {e}");
                                None
                            }
                        },
                    };
                    renew_at = tokio::time::Instant::now() + next.map_or(Duration::from_secs(60), |d| (d / 2).max(Duration::from_secs(30)));
                }
            }
        }
    });
    *state.buttons.task.lock().unwrap() = Some(task);
    ButtonSupport::Listening { destination: Some(wsd::display_name()) }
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
    if let Some(ip) = network_ip(device.as_ref()).await {
        return watch_network(app, id, device, ip).await;
    }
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
    ButtonSupport::Listening { destination: None }
}
