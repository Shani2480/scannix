//! eSCL over HTTP(S): capabilities, status, jobs, page download with progress, cancel.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::{StatusCode, Url};
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;

use super::xml::{self, EsclCaps, SettingsRequest};
use crate::backend::{ProgressFn, RawPage, ScanJob, ScannerDevice};
use crate::model::{InputSource, ScanArea, ScanSettings, ScannerCapabilities, ScannerInfo, ScannerStatus, Side};
use crate::{Error, Result};

/// Where a scanner's eSCL service lives, e.g. `http://192.0.2.10/eSCL/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Always ends with `/`.
    pub base: String,
    /// Accept a self-signed HTTPS certificate (many scanners have one).
    pub accept_invalid_certs: bool,
}

impl Endpoint {
    pub fn new(base: impl Into<String>, accept_invalid_certs: bool) -> Self {
        let mut base = base.into();
        if !base.ends_with('/') {
            base.push('/');
        }
        Self { base, accept_invalid_certs }
    }

    pub fn url(&self, path: &str) -> Result<Url> {
        Url::parse(&self.base)
            .and_then(|b| b.join(path))
            .map_err(|e| Error::Invalid(format!("bad scanner address: {e}")))
    }

    pub fn client(&self, timeout: Duration) -> Result<reqwest::Client> {
        reqwest::Client::builder()
            .connect_timeout(timeout.min(Duration::from_secs(5)))
            .timeout(timeout)
            .no_proxy() // scanners live on the local network
            .danger_accept_invalid_certs(self.accept_invalid_certs)
            .user_agent(concat!("Scannix/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| Error::Device(e.to_string()))
    }
}

/// Turn a transport error into words a person can act on.
pub fn net_error(e: reqwest::Error) -> Error {
    let s = format!("{e:?}");
    if e.is_timeout() {
        Error::Unreachable("the scanner didn't answer in time".into())
    } else if s.contains("certificate") || s.contains("Certificate") || s.contains("UnknownIssuer") {
        Error::Device("the scanner uses a self-signed certificate; allow it to connect".into())
    } else if e.is_connect() {
        Error::Unreachable("couldn't reach the scanner".into())
    } else {
        Error::Device(e.to_string())
    }
}

pub async fn fetch_capabilities(client: &reqwest::Client, ep: &Endpoint) -> Result<EsclCaps> {
    let r = client.get(ep.url("ScannerCapabilities")?).send().await.map_err(net_error)?;
    if !r.status().is_success() {
        return Err(Error::Device(format!("scanner answered {}", r.status())));
    }
    xml::parse_capabilities(&r.text().await.map_err(net_error)?)
}

pub async fn fetch_status(client: &reqwest::Client, ep: &Endpoint) -> Result<ScannerStatus> {
    let r = client.get(ep.url("ScannerStatus")?).send().await.map_err(net_error)?;
    if !r.status().is_success() {
        return Ok(ScannerStatus::Unknown);
    }
    Ok(xml::parse_status(&r.text().await.map_err(net_error)?)?.to_model())
}

/// An opened eSCL scanner.
pub struct EsclDevice {
    info: ScannerInfo,
    endpoint: Endpoint,
    client: reqwest::Client,
    caps: OnceCell<EsclCaps>,
}

impl EsclDevice {
    pub fn new(info: ScannerInfo, endpoint: Endpoint) -> Result<Self> {
        let client = endpoint.client(Duration::from_secs(20))?;
        Ok(Self { info, endpoint, client, caps: OnceCell::new() })
    }

    async fn escl_caps(&self) -> Result<&EsclCaps> {
        self.caps.get_or_try_init(|| fetch_capabilities(&self.client, &self.endpoint)).await
    }
}

#[async_trait]
impl ScannerDevice for EsclDevice {
    fn info(&self) -> ScannerInfo {
        self.info.clone()
    }

    async fn capabilities(&self) -> Result<ScannerCapabilities> {
        Ok(self.escl_caps().await?.to_model())
    }

    async fn status(&self) -> Result<ScannerStatus> {
        fetch_status(&self.client, &self.endpoint).await
    }

    async fn start_job(&self, settings: &ScanSettings) -> Result<Box<dyn ScanJob>> {
        let caps = self.escl_caps().await?;
        let src = caps
            .source(settings.source)
            .ok_or_else(|| Error::Unsupported(format!("{:?}", settings.source)))?;
        let color = xml::escl_color_mode(src, settings.color_mode)
            .ok_or_else(|| Error::Unsupported(format!("{:?}", settings.color_mode)))?;
        let area = settings
            .area
            .or_else(|| settings.paper.size_mm().map(|(w, h)| ScanArea { x_mm: 0.0, y_mm: 0.0, width_mm: w, height_mm: h }));
        let body = xml::scan_settings_xml(&SettingsRequest {
            version: &caps.version,
            source: settings.source,
            dpi: settings.dpi,
            color_mode: color,
            format: xml::pick_format(src),
            area,
            max_width: src.max_width,
            max_height: src.max_height,
        });
        let r = self
            .client
            .post(self.endpoint.url("ScanJobs")?)
            .header(reqwest::header::CONTENT_TYPE, "text/xml")
            .body(body)
            .send()
            .await
            .map_err(net_error)?;
        match r.status() {
            s if s.is_success() => {}
            StatusCode::SERVICE_UNAVAILABLE => return Err(Error::Busy),
            StatusCode::CONFLICT => return Err(Error::FeederEmpty),
            s => return Err(Error::Device(format!("the scanner refused the job ({s})"))),
        }
        let location = r
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| Error::Device("the scanner didn't say where the job is".into()))?;
        let job_url = self.endpoint.url(location)?;
        Ok(Box::new(EsclJob {
            client: self.endpoint.client(Duration::from_secs(600))?,
            job_url,
            source: settings.source,
            dpi: settings.dpi,
            index: 0,
            done: false,
            deleted: false,
        }))
    }
}

struct EsclJob {
    client: reqwest::Client,
    job_url: Url,
    source: InputSource,
    dpi: u32,
    index: u32,
    done: bool,
    deleted: bool,
}

impl EsclJob {
    /// The scanner ended the job early: ask it why, so a paper jam reads as one.
    async fn why_stopped(&self, code: StatusCode) -> Error {
        let base = self.job_url.as_str().trim_end_matches('/');
        let status = match Url::parse(base).and_then(|u| u.join("../ScannerStatus")) {
            Ok(url) => match self.client.get(url).send().await {
                Ok(r) if r.status().is_success() => {
                    r.text().await.ok().and_then(|t| xml::parse_status(&t).ok()).map(|s| s.to_model())
                }
                _ => None,
            },
            Err(_) => None,
        };
        match status {
            Some(ScannerStatus::PaperJam) => Error::PaperJam,
            Some(ScannerStatus::CoverOpen) => Error::CoverOpen,
            _ => Error::Device(format!("the scanner stopped the job ({code})")),
        }
    }
}

/// How long to keep asking while the scanner says it's busy (503) between pages.
const BUSY_RETRIES: u32 = 60;

#[async_trait]
impl ScanJob for EsclJob {
    async fn next_page(&mut self, cancel: &CancellationToken, progress: ProgressFn<'_>) -> Result<Option<RawPage>> {
        if self.done {
            return Ok(None);
        }
        let next = Url::parse(&format!("{}/NextDocument", self.job_url.as_str().trim_end_matches('/')))
            .map_err(|e| Error::Device(e.to_string()))?;
        progress(0.0);
        let mut tries = 0;
        let response = loop {
            let r = tokio::select! {
                _ = cancel.cancelled() => {
                    self.cancel().await?;
                    return Err(Error::Cancelled);
                }
                r = self.client.get(next.clone()).send() => r.map_err(net_error)?,
            };
            match r.status() {
                StatusCode::OK => break r,
                StatusCode::NOT_FOUND | StatusCode::GONE => {
                    self.done = true;
                    if self.index == 0 && self.source != InputSource::Flatbed {
                        return Err(Error::FeederEmpty);
                    }
                    return Ok(None);
                }
                StatusCode::SERVICE_UNAVAILABLE if tries < BUSY_RETRIES => {
                    tries += 1;
                    tokio::select! {
                        _ = cancel.cancelled() => {
                            self.cancel().await?;
                            return Err(Error::Cancelled);
                        }
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                    }
                }
                s => return Err(self.why_stopped(s).await),
            }
        };

        let total = response.content_length().filter(|n| *n > 0);
        let mut body = Vec::with_capacity(total.unwrap_or(1 << 20) as usize);
        let mut stream = response.bytes_stream();
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => {
                    self.cancel().await?;
                    return Err(Error::Cancelled);
                }
                c = stream.next() => c,
            };
            match chunk {
                Some(c) => {
                    body.extend_from_slice(&c.map_err(net_error)?);
                    // Without a length the scanner streams while scanning: show steady creep.
                    let f = match total {
                        Some(t) => body.len() as f32 / t as f32,
                        None => 1.0 - 1.0 / (1.0 + body.len() as f32 / 2_000_000.0),
                    };
                    progress(f.min(0.98));
                }
                None => break,
            }
        }
        let image = tokio::task::spawn_blocking(move || image::load_from_memory(&body))
            .await
            .map_err(|e| Error::Device(e.to_string()))?
            .map_err(|e| Error::Device(format!("couldn't read the image the scanner sent: {e}")))?;
        progress(1.0);
        let side = if self.source == InputSource::AdfDuplex && self.index % 2 == 1 { Side::Back } else { Side::Front };
        self.index += 1;
        if self.source == InputSource::Flatbed {
            self.done = true;
        }
        Ok(Some(RawPage { image, dpi: self.dpi, side }))
    }

    async fn cancel(&mut self) -> Result<()> {
        self.done = true;
        if !self.deleted {
            self.deleted = true;
            // Best effort: the scanner may already have finished or forgotten the job.
            let _ = self.client.delete(self.job_url.clone()).timeout(Duration::from_secs(5)).send().await;
        }
        Ok(())
    }
}

/// Shared handle used by discovery to open devices it found.
pub fn open(info: ScannerInfo, endpoint: Endpoint) -> Result<Arc<dyn ScannerDevice>> {
    Ok(Arc::new(EsclDevice::new(info, endpoint)?))
}
