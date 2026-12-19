use std::sync::Mutex;

use std::sync::Arc;

use scannix_core::backend::BackendRegistry;
use scannix_core::backend::escl::EsclDiscovery;
use scannix_core::scan::{PendingDuplex, ScanContext};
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
}

impl AppState {
    pub fn new(registry: BackendRegistry, escl: Arc<EsclDiscovery>, ctx: ScanContext) -> Self {
        Self { registry, escl, ctx, job: Mutex::new(None), pending: tokio::sync::Mutex::new(None) }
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
}
