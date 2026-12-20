use std::sync::{Arc, Mutex};

use scannix_core::backend::BackendRegistry;
use scannix_core::backend::escl::EsclDiscovery;
use scannix_core::config::JsonFile;
use scannix_core::history::History;
use scannix_core::scan::{PendingDuplex, ScanContext};
use scannix_core::settings::{AppSettings, PresetList};
use tokio_util::sync::CancellationToken;

pub struct AppState {
    pub registry: BackendRegistry,
    /// eSCL discovery, also used to add and forget scanners by address.
    pub escl: Arc<EsclDiscovery>,
    pub ctx: ScanContext,
    /// Cancels the running scan, if any.
    pub job: Mutex<Option<CancellationToken>>,
    /// Manual duplex fronts waiting for the flip.
    pub pending: tokio::sync::Mutex<Option<PendingDuplex>>,
    /// Fronts the user discarded, kept until the next scan so Undo can bring them back.
    pub discarded: tokio::sync::Mutex<Option<PendingDuplex>>,
    /// Undo / redo of session edits (in memory; a restart starts fresh).
    pub history: Mutex<History>,
    pub settings: JsonFile<AppSettings>,
    pub presets: JsonFile<PresetList>,
    /// Cancels the running export, if any.
    pub export: Mutex<Option<CancellationToken>>,
    /// Every file exported, to find it again.
    pub library: Arc<scannix_core::library::Library>,
    /// Listening to the chosen scanner's buttons.
    pub buttons: crate::buttons::ButtonWatch,
}

impl AppState {
    pub fn new(
        registry: BackendRegistry,
        escl: Arc<EsclDiscovery>,
        ctx: ScanContext,
        settings: JsonFile<AppSettings>,
        presets: JsonFile<PresetList>,
        library: scannix_core::library::Library,
    ) -> Self {
        Self {
            registry,
            escl,
            ctx,
            job: Mutex::new(None),
            pending: tokio::sync::Mutex::new(None),
            discarded: tokio::sync::Mutex::new(None),
            history: Mutex::new(History::default()),
            settings,
            presets,
            export: Mutex::new(None),
            library: Arc::new(library),
            buttons: Default::default(),
        }
    }

    /// Open a scanner: the one being listened to for buttons is shared, not opened twice.
    pub async fn device(&self, id: &str) -> scannix_core::Result<Arc<dyn scannix_core::backend::ScannerDevice>> {
        if let Some((watched, d)) = &*self.buttons.watched.lock().await
            && watched == id
        {
            return Ok(d.clone());
        }
        self.registry.open(id).await
    }

    /// Claim the scanner for a new job; fails if one is running.
    pub fn begin_job(&self) -> Result<CancellationToken, String> {
        let mut job = self.job.lock().unwrap();
        if job.is_some() {
            return Err("A scan is already running.".into());
        }
        let token = CancellationToken::new();
        *job = Some(token.clone());
        Ok(token)
    }

    pub fn end_job(&self) {
        *self.job.lock().unwrap() = None;
    }

    pub fn busy(&self) -> bool {
        self.job.lock().unwrap().is_some()
    }
}
