//! Hardware abstraction. A transport (eSCL, SANE, the mock, later WIA/ICA/Android) implements
//! [`ScannerDiscovery`] to list devices, [`ScannerDevice`] to describe and start scans, and
//! [`ScanJob`] to stream pages. Everything above this module is transport-agnostic.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use image::DynamicImage;
use tokio_util::sync::CancellationToken;

use crate::model::{ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus, Side, Transport};
use crate::{Error, Result};

pub mod dedup;
#[cfg(feature = "escl")]
pub mod escl;
#[cfg(feature = "escl")]
pub mod wsd;
pub mod mock;
#[cfg(all(feature = "sane", target_os = "linux"))]
pub mod sane;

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
    /// Buttons on the scanner that are held down right now, by name ("scan", "email" …).
    /// `None`: this scanner doesn't report its buttons. Never interrupts a scan (empty while busy).
    async fn pressed_buttons(&self) -> Result<Option<Vec<String>>> {
        Ok(None)
    }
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
    /// Which backend listed each device id last time (so opening doesn't rediscover).
    owners: Arc<Mutex<HashMap<String, usize>>>,
}

impl BackendRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, backend: Arc<dyn ScannerDiscovery>) -> Self {
        self.backends.push(backend);
        self
    }

    /// Every device from every transport, asked in parallel, duplicates marked. A failing
    /// transport is logged and skipped.
    pub async fn discover_all(&self) -> Vec<ScannerInfo> {
        let results = futures_util::future::join_all(self.backends.iter().map(|b| b.discover())).await;
        let mut out = Vec::new();
        let mut owners = HashMap::new();
        for (i, (b, r)) in self.backends.iter().zip(results).enumerate() {
            match r {
                Ok(list) => {
                    for d in &list {
                        owners.insert(d.id.clone(), i);
                    }
                    out.extend(list);
                }
                Err(e) => tracing::warn!(transport = ?b.transport(), "discovery failed: {e}"),
            }
        }
        *self.owners.lock().unwrap() = owners;
        dedup::mark_duplicates(&mut out);
        out
    }

    pub async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        let owner = self.owners.lock().unwrap().get(id).copied();
        if let Some(i) = owner {
            return self.backends[i].open(id).await;
        }
        self.discover_all().await;
        let owner = self.owners.lock().unwrap().get(id).copied();
        match owner {
            Some(i) => self.backends[i].open(id).await,
            None => Err(Error::ScannerNotFound(id.to_string())),
        }
    }
}

