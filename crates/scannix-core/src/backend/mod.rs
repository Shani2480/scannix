//! Hardware abstraction. A transport (eSCL, SANE, the mock, later WIA/ICA/Android) implements
//! [`ScannerDiscovery`] to list devices, [`ScannerDevice`] to describe and start scans, and
//! [`ScanJob`] to stream pages. Everything above this module is transport-agnostic.

use std::sync::Arc;

use async_trait::async_trait;
use image::DynamicImage;
use tokio_util::sync::CancellationToken;

use crate::model::{ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus, Side, Transport};
use crate::{Error, Result};

pub mod mock;

// Later platforms: same traits, thin adapters. Kept as compiled stubs so the shape is fixed now;
// the app registers each only on its own OS.
pub mod android_bridge;
pub mod macos_ica;
pub mod windows_wia;

/// One page as delivered by a scanner, before it enters a session.
pub struct RawPage {
    pub image: DynamicImage,
    pub dpi: u32,
    /// Side of the sheet as the device reports it (hardware duplex knows; simplex says Front).
    pub side: Side,
}

/// Receives scan progress for the page being scanned, 0.0–1.0.
pub type ProgressFn<'a> = &'a mut (dyn FnMut(f32) + Send);

/// Finds scanners of one transport.
#[async_trait]
pub trait ScannerDiscovery: Send + Sync {
    fn transport(&self) -> Transport;
    /// Devices currently reachable. Must not fail just because a system library is missing:
    /// return an empty list instead so the app keeps working.
    async fn discover(&self) -> Result<Vec<ScannerInfo>>;
    /// Open a device listed by `discover`.
    async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>>;
}

/// An opened scanner.
#[async_trait]
pub trait ScannerDevice: Send + Sync {
    fn info(&self) -> ScannerInfo;
    async fn capabilities(&self) -> Result<ScannerCapabilities>;
    async fn status(&self) -> Result<ScannerStatus>;
    /// Start a job. Flatbed jobs yield one page; feeder jobs yield pages until the feeder is empty.
    async fn start_job(&self, settings: &ScanSettings) -> Result<Box<dyn ScanJob>>;
    /// The user confirmed they turned the stack over (manual duplex). Real devices can't tell and
    /// ignore it; the mock uses it to deliver the backs on the next feeder job.
    fn notify_stack_flipped(&self) {}
}

/// A running scan.
#[async_trait]
pub trait ScanJob: Send {
    /// Scan the next page. `Ok(None)` when the job has no more pages.
    /// Implementations check `cancel` often and return `Error::Cancelled` promptly.
    async fn next_page(&mut self, cancel: &CancellationToken, progress: ProgressFn<'_>) -> Result<Option<RawPage>>;
    /// Abort on the device side (eSCL `DELETE`, `sane_cancel`). Safe to call twice.
    async fn cancel(&mut self) -> Result<()>;
}

/// All transports available on this platform, asked together.
#[derive(Clone, Default)]
pub struct BackendRegistry {
    backends: Vec<Arc<dyn ScannerDiscovery>>,
}

impl BackendRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, backend: Arc<dyn ScannerDiscovery>) -> Self {
        self.backends.push(backend);
        self
    }

    /// Every device from every transport. A failing transport is logged and skipped.
    pub async fn discover_all(&self) -> Vec<ScannerInfo> {
        let mut out = Vec::new();
        for b in &self.backends {
            match b.discover().await {
                Ok(list) => out.extend(list),
                Err(e) => tracing::warn!(transport = ?b.transport(), "discovery failed: {e}"),
            }
        }
        out
    }

    pub async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        for b in &self.backends {
            if b.discover().await.map(|l| l.iter().any(|d| d.id == id)).unwrap_or(false) {
                return b.open(id).await;
            }
        }
        Err(Error::ScannerNotFound(id.to_string()))
    }
}
