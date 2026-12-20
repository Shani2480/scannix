//! Local scanners through SANE (Linux): USB and parallel drivers, vendor plug-ins, saned.
//!
//! libsane is loaded at run time; without it this backend simply lists nothing.

mod decode;
pub(crate) mod ffi;
pub(crate) mod options;

use std::ffi::CString;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use self::ffi::{Handle, Lib, Parameters, Status};
use self::options::{OptionSet, SaneCaps};
use super::{ProgressFn, RawPage, ScanJob, ScannerDevice, ScannerDiscovery};
use crate::model::{InputSource, ScanArea, ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus, Side, Transport};
use crate::{Error, Result};

const ID_PREFIX: &str = "sane:";

pub(crate) fn status_error(lib: &Lib, s: Status) -> Error {
    match s {
        ffi::STATUS_CANCELLED => Error::Cancelled,
        ffi::STATUS_DEVICE_BUSY => Error::Busy,
        ffi::STATUS_NO_DOCS => Error::FeederEmpty,
        ffi::STATUS_JAMMED => Error::PaperJam,
        ffi::STATUS_COVER_OPEN => Error::CoverOpen,
        ffi::STATUS_UNSUPPORTED => Error::Unsupported(lib.status_text(s)),
        _ => Error::Device(lib.status_text(s)),
    }
}

/// An open SANE handle. Closed on drop.
pub(crate) struct OpenHandle {
    lib: Arc<Lib>,
    raw: Handle,
}

// SAFETY: the handle is only used under `Lib::lock` or by the single job reading it.
unsafe impl Send for OpenHandle {}
unsafe impl Sync for OpenHandle {}

impl Drop for OpenHandle {
    fn drop(&mut self) {
        let _g = self.lib.lock.lock().unwrap();
        // SAFETY: raw came from sane_open and is closed once.
        unsafe { (self.lib.close)(self.raw) };
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Device(e.to_string()))?
}

pub struct SaneDiscovery;

impl SaneDiscovery {
    pub fn new() -> Self {
        Self
    }

    /// Why SANE can't be used here, if it can't.
    pub fn unavailable_reason() -> Option<String> {
        ffi::lib().err()
    }
}

impl Default for SaneDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

/// SANE also lists webcams and video capture cards (its v4l backend); they aren't scanners.
fn is_scanner(name: &str, kind: &str) -> bool {
    // "net:host:v4l:/dev/video0" is a webcam shared by another computer's SANE.
    let video_backend = name.split(':').any(|part| matches!(part.to_ascii_lowercase().as_str(), "v4l" | "v4l2" | "gphoto2" | "qcam" | "dc210" | "dc240" | "dc25" | "dmc"));
    let kind = kind.to_ascii_lowercase();
    !video_backend
        && !kind.contains("video")
        && !kind.contains("camera")
        && !kind.contains("webcam")
}

fn info_for(name: &str, vendor: &str, model: &str) -> ScannerInfo {
    let vendor = vendor.trim();
    let model = model.trim();
    let display = match (vendor.is_empty(), model.is_empty()) {
        (false, false) => format!("{vendor} {model}"),
        (true, false) => model.to_string(),
        _ => name.to_string(),
    };
    ScannerInfo {
        id: format!("{ID_PREFIX}{name}"),
        name: display,
        manufacturer: vendor.to_string(),
        model: model.to_string(),
        transport: Transport::Sane,
        address: Some(name.to_string()),
        status: ScannerStatus::Idle,
        duplicate_of: None,
    }
}

fn list_devices() -> Result<Vec<ScannerInfo>> {
    let Ok(lib) = ffi::lib() else { return Ok(Vec::new()) };
    let _g = lib.lock.lock().unwrap();
    let mut list: *const *const ffi::RawDevice = std::ptr::null();
    // SAFETY: SANE fills `list` with a NULL-terminated array valid until the next call (we hold the lock).
    let s = unsafe { (lib.get_devices)(&mut list, 0) };
    if s != ffi::STATUS_GOOD {
        return Err(status_error(&lib, s));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while !list.is_null() {
        // SAFETY: walking the NULL-terminated array SANE returned.
        let d = unsafe { *list.add(i) };
        if d.is_null() {
            break;
        }
        let d = unsafe { &*d };
        i += 1;
        let name = ffi::cstr(d.name);
        if !is_scanner(&name, &ffi::cstr(d.kind)) {
            continue;
        }
        out.push(info_for(&name, &ffi::cstr(d.vendor), &ffi::cstr(d.model)));
    }
    Ok(out)
}

fn open_handle(name: &str) -> Result<OpenHandle> {
    let lib = ffi::lib().map_err(Error::Device)?;
    let c = CString::new(name).map_err(|_| Error::Invalid("bad device name".into()))?;
    let _g = lib.lock.lock().unwrap();
    let mut raw: Handle = std::ptr::null_mut();
    // SAFETY: c is NUL-terminated; raw receives the handle.
    let s = unsafe { (lib.open)(c.as_ptr(), &mut raw) };
    if s != ffi::STATUS_GOOD {
        return Err(status_error(&lib, s));
    }
    drop(_g);
    Ok(OpenHandle { lib, raw })
}

#[async_trait]
impl ScannerDiscovery for SaneDiscovery {
    fn transport(&self) -> Transport {
        Transport::Sane
    }

    async fn discover(&self) -> Result<Vec<ScannerInfo>> {
        blocking(list_devices).await
    }

    async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        let name = id.strip_prefix(ID_PREFIX).ok_or_else(|| Error::ScannerNotFound(id.into()))?.to_string();
        let list = self.discover().await?;
        let info = list.into_iter().find(|d| d.id == id).unwrap_or_else(|| info_for(&name, "", ""));
        Ok(Arc::new(SaneDevice { info, name, handle: AsyncMutex::new(None), caps: AsyncMutex::new(None), busy: Arc::new(AtomicBool::new(false)) }))
    }
}

pub struct SaneDevice {
    info: ScannerInfo,
    name: String,
    handle: AsyncMutex<Option<Arc<OpenHandle>>>,
    caps: AsyncMutex<Option<SaneCaps>>,
    busy: Arc<AtomicBool>,
}

impl SaneDevice {
    async fn handle(&self) -> Result<Arc<OpenHandle>> {
        let mut h = self.handle.lock().await;
        if let Some(h) = h.as_ref() {
            return Ok(h.clone());
        }
        let name = self.name.clone();
        let opened = Arc::new(blocking(move || open_handle(&name)).await?);
        *h = Some(opened.clone());
        Ok(opened)
    }

    async fn sane_caps(&self) -> Result<SaneCaps> {
        let mut c = self.caps.lock().await;
        if let Some(c) = c.as_ref() {
            return Ok(c.clone());
        }
        let h = self.handle().await?;
        let caps = blocking(move || {
            let _g = h.lib.lock.lock().unwrap();
            options::read_caps(&OptionSet::new(&h))
        })
        .await?;
        *c = Some(caps.clone());
        Ok(caps)
    }
}

#[async_trait]
impl ScannerDevice for SaneDevice {
    fn info(&self) -> ScannerInfo {
        let mut i = self.info.clone();
        if self.busy.load(Ordering::Relaxed) {
            i.status = ScannerStatus::Processing;
        }
        i
    }

    async fn capabilities(&self) -> Result<ScannerCapabilities> {
        Ok(self.sane_caps().await?.to_model())
    }

    async fn status(&self) -> Result<ScannerStatus> {
        Ok(if self.busy.load(Ordering::Relaxed) { ScannerStatus::Processing } else { ScannerStatus::Idle })
    }

    async fn pressed_buttons(&self) -> Result<Option<Vec<String>>> {
        if self.busy.load(Ordering::SeqCst) {
            return Ok(Some(Vec::new()));
        }
        let h = self.handle().await?;
        let busy = self.busy.clone();
        blocking(move || {
            let _g = h.lib.lock.lock().unwrap();
            // A scan may have started while we waited for the lock: never touch its options.
            if busy.load(Ordering::SeqCst) {
                return Ok(Some(Vec::new()));
            }
            let set = OptionSet::new(&h);
            let sensors = set.sensors();
            if sensors.is_empty() {
                return Ok(None);
            }
            Ok(Some(sensors.into_iter().filter(|(_, d)| set.get_num(d).is_ok_and(|v| v != 0.0)).map(|(n, _)| n).collect()))
        })
        .await
    }

    async fn start_job(&self, settings: &ScanSettings) -> Result<Box<dyn ScanJob>> {
        let caps = self.sane_caps().await?;
        let src = caps.source(settings.source).ok_or_else(|| Error::Unsupported(format!("{:?}", settings.source)))?.clone();
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(Error::Busy);
        }
        let h = self.handle().await?;
        let area = settings
            .area
            .or_else(|| settings.paper.size_mm().map(|(w, h)| ScanArea { x_mm: 0.0, y_mm: 0.0, width_mm: w, height_mm: h }));
        let (h2, mode, dpi) = (h.clone(), settings.color_mode, settings.dpi);
        let applied = blocking(move || {
            let _g = h2.lib.lock.lock().unwrap();
            options::apply(&OptionSet::new(&h2), &src, mode, dpi, area)
        })
        .await;
        let dpi = match applied {
            Ok(d) => d,
            Err(e) => {
                self.busy.store(false, Ordering::SeqCst);
                return Err(e);
            }
        };
        Ok(Box::new(SaneJob { handle: h, source: settings.source, dpi, index: 0, done: false, busy: self.busy.clone() }))
    }
}

struct SaneJob {
    handle: Arc<OpenHandle>,
    source: InputSource,
    dpi: u32,
    index: u32,
    done: bool,
    busy: Arc<AtomicBool>,
}

/// `sane_cancel` from another thread while `sane_read` blocks.
#[derive(Clone, Copy)]
struct CancelPtr(Handle);
unsafe impl Send for CancelPtr {}

impl SaneJob {
    fn finish(&mut self) {
        if !self.done {
            self.done = true;
            let h = self.handle.clone();
            // SAFETY: ends the scan; the handle stays open for the next job.
            unsafe { (h.lib.cancel)(h.raw) };
            self.busy.store(false, Ordering::SeqCst);
        }
    }
}

impl Drop for SaneJob {
    fn drop(&mut self) {
        self.finish();
    }
}

#[async_trait]
impl ScanJob for SaneJob {
    async fn next_page(&mut self, cancel: &CancellationToken, progress: ProgressFn<'_>) -> Result<Option<RawPage>> {
        if self.done {
            return Ok(None);
        }
        progress(0.0);
        let h = self.handle.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<f32>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let reader = tokio::task::spawn_blocking(move || decode::read_page(&h, &stop2, &mut |f| { let _ = tx.send(f); }));
        let ptr = CancelPtr(self.handle.raw);
        let lib = self.handle.lib.clone();
        let watcher = {
            let cancel = cancel.clone();
            let stop = stop.clone();
            tokio::spawn(async move {
                cancel.cancelled().await;
                stop.store(true, Ordering::SeqCst);
                let p = ptr;
                // SAFETY: sane_cancel may be called while another thread is in sane_read.
                unsafe { (lib.cancel)(p.0) };
            })
        };
        let mut reader = reader;
        let result = loop {
            tokio::select! {
                Some(f) = rx.recv() => progress(f.min(0.99)),
                r = &mut reader => break r.map_err(|e| Error::Device(e.to_string()))?,
            }
        };
        watcher.abort();
        match result {
            Ok(image) => {
                progress(1.0);
                let side = if self.source == InputSource::AdfDuplex && self.index % 2 == 1 { Side::Back } else { Side::Front };
                self.index += 1;
                if self.source == InputSource::Flatbed {
                    self.finish();
                }
                Ok(Some(RawPage { image, dpi: self.dpi, side }))
            }
            Err(Error::FeederEmpty) if self.index > 0 => {
                self.finish();
                Ok(None)
            }
            Err(e) => {
                self.finish();
                if cancel.is_cancelled() { Err(Error::Cancelled) } else { Err(e) }
            }
        }
    }

    async fn cancel(&mut self) -> Result<()> {
        self.finish();
        Ok(())
    }
}

// Re-exported for the decoder.
pub(crate) fn params(h: &OpenHandle) -> std::result::Result<Parameters, Status> {
    let mut p = Parameters::default();
    // SAFETY: valid handle; p is a properly laid out out-parameter.
    let s = unsafe { (h.lib.get_parameters)(h.raw, &mut p) };
    if s == ffi::STATUS_GOOD { Ok(p) } else { Err(s) }
}

#[cfg(test)]
mod device_filter_tests {
    use super::is_scanner;

    #[test]
    fn webcams_and_cameras_are_left_out() {
        assert!(!is_scanner("v4l:/dev/video0", "virtual device"));
        assert!(!is_scanner("gphoto2:usb", "still camera"));
        assert!(!is_scanner("net:host:v4l:/dev/video2", "virtual device"));
        assert!(is_scanner("pixma:04A91912", "multi-function peripheral"));
        assert!(is_scanner("airscan:e0:Office scanner", "eSCL network scanner"));
        assert!(is_scanner("test:0", "virtual device"));
    }
}
