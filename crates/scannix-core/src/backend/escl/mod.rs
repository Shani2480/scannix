//! Driverless scanning over eSCL (AirScan / Mopria), pure Rust, every platform.
//!
//! Scanners are found three ways and merged by their eSCL UUID:
//! * mDNS / DNS-SD: `_uscan._tcp` (HTTP) and `_uscans._tcp` (HTTPS);
//! * `ipp-usb` on this computer (USB scanners exposed as eSCL on 127.0.0.1:60000+);
//! * scanners the user added by address (saved in `scanners.json`).

pub mod client;
pub mod xml;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub use client::Endpoint;

use super::{ScannerDevice, ScannerDiscovery};
use crate::config::JsonFile;
use crate::model::{ScannerInfo, ScannerStatus, Transport};
use crate::{Error, Result};

/// A scanner added by address.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct SavedScanner {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub accept_invalid_certs: bool,
}

#[derive(Debug, Clone)]
struct Found {
    info: ScannerInfo,
    endpoint: Endpoint,
}

/// Discovery settings.
#[derive(Debug, Clone)]
pub struct EsclOptions {
    pub mdns: bool,
    pub mdns_wait: Duration,
    /// Probe ipp-usb's usual local ports.
    pub ipp_usb: bool,
}

impl Default for EsclOptions {
    fn default() -> Self {
        Self { mdns: true, mdns_wait: Duration::from_millis(1800), ipp_usb: true }
    }
}

pub struct EsclDiscovery {
    opts: EsclOptions,
    saved: JsonFile<Vec<SavedScanner>>,
    known: Mutex<HashMap<String, Found>>,
}

const IPP_USB_PORTS: std::ops::RangeInclusive<u16> = 60000..=60007;

fn id_for(uuid: Option<&str>, fallback: &str) -> String {
    match uuid {
        Some(u) if !u.is_empty() => format!("escl:{}", u.trim_start_matches("urn:uuid:").to_lowercase()),
        _ => format!("escl:{fallback}"),
    }
}

fn split_make_model(s: &str) -> (String, String) {
    match s.split_once(' ') {
        Some((make, model)) => (make.to_string(), model.to_string()),
        None => (String::new(), s.to_string()),
    }
}

impl EsclDiscovery {
    /// `saved_path`: where manually added scanners are kept (`None` = memory only, for tests).
    pub fn new(opts: EsclOptions, saved_path: Option<PathBuf>) -> Self {
        Self { opts, saved: JsonFile::new(saved_path), known: Mutex::new(HashMap::new()) }
    }

    pub fn saved(&self) -> Vec<SavedScanner> {
        self.saved.get()
    }

    /// Find an eSCL service at a host name, IP (optionally with port) or URL, and remember it.
    pub async fn add_by_address(&self, input: &str, accept_invalid_certs: bool) -> Result<ScannerInfo> {
        let (endpoint, caps) = probe_address(input, accept_invalid_certs).await?;
        let host = endpoint.url("")?.host_str().unwrap_or_default().to_string();
        let id = id_for(caps.uuid.as_deref(), &host);
        let name = caps.make_and_model.clone().unwrap_or_else(|| format!("Scanner at {host}"));
        let saved = SavedScanner { id: id.clone(), name: name.clone(), base_url: endpoint.base.clone(), accept_invalid_certs };
        self.saved.update(|list| {
            list.retain(|s| s.id != id);
            list.push(saved);
        })?;
        let (manufacturer, model) = split_make_model(&name);
        let info = ScannerInfo {
            id: id.clone(),
            name,
            manufacturer,
            model,
            transport: Transport::Escl,
            address: Some(host),
            status: ScannerStatus::Idle,
            duplicate_of: None,
        };
        self.known.lock().unwrap().insert(id, Found { info: info.clone(), endpoint });
        Ok(info)
    }

    pub fn remove_saved(&self, id: &str) -> Result<bool> {
        let mut removed = false;
        self.saved.update(|list| {
            let before = list.len();
            list.retain(|s| s.id != id);
            removed = list.len() != before;
        })?;
        Ok(removed)
    }

    async fn list_saved(&self) -> Vec<Found> {
        let tasks = self.saved.get().into_iter().map(|s| async move {
            let endpoint = Endpoint::new(s.base_url.clone(), s.accept_invalid_certs);
            let status = match endpoint.client(Duration::from_secs(2)) {
                Ok(c) => client::fetch_status(&c, &endpoint).await.unwrap_or(ScannerStatus::Offline),
                Err(_) => ScannerStatus::Offline,
            };
            let host = endpoint.url("").ok().and_then(|u| u.host_str().map(str::to_string));
            let (manufacturer, model) = split_make_model(&s.name);
            Found {
                info: ScannerInfo {
                    id: s.id,
                    name: s.name,
                    manufacturer,
                    model,
                    transport: Transport::Escl,
                    address: host,
                    status,
                    duplicate_of: None,
                },
                endpoint,
            }
        });
        futures_util::future::join_all(tasks).await
    }

    async fn probe_ipp_usb(&self) -> Vec<Found> {
        if !self.opts.ipp_usb {
            return Vec::new();
        }
        let tasks = IPP_USB_PORTS.map(|port| async move {
            let endpoint = Endpoint::new(format!("http://127.0.0.1:{port}/eSCL/"), false);
            let c = endpoint.client(Duration::from_millis(600)).ok()?;
            let caps = client::fetch_capabilities(&c, &endpoint).await.ok()?;
            let status = client::fetch_status(&c, &endpoint).await.unwrap_or(ScannerStatus::Unknown);
            let name = caps.make_and_model.clone().unwrap_or_else(|| "USB scanner".into());
            let (manufacturer, model) = split_make_model(&name);
            Some(Found {
                info: ScannerInfo {
                    id: id_for(caps.uuid.as_deref(), &format!("localhost:{port}")),
                    name,
                    manufacturer,
                    model,
                    transport: Transport::Escl,
                    address: Some(format!("USB (ipp-usb, port {port})")),
                    status,
                    duplicate_of: None,
                },
                endpoint,
            })
        });
        futures_util::future::join_all(tasks).await.into_iter().flatten().collect()
    }

    async fn browse_mdns(&self) -> Vec<Found> {
        if !self.opts.mdns {
            return Vec::new();
        }
        match mdns_browse(self.opts.mdns_wait).await {
            Ok(list) => list,
            Err(e) => {
                tracing::warn!("mDNS discovery unavailable: {e}");
                Vec::new()
            }
        }
    }
}

#[async_trait]
impl ScannerDiscovery for EsclDiscovery {
    fn transport(&self) -> Transport {
        Transport::Escl
    }

    async fn discover(&self) -> Result<Vec<ScannerInfo>> {
        let (mdns, usb, saved) = tokio::join!(self.browse_mdns(), self.probe_ipp_usb(), self.list_saved());
        let mut merged: Vec<Found> = Vec::new();
        // Saved first so a fresh mDNS address replaces a stale saved one, keeping the cert choice.
        for f in saved.into_iter().chain(usb).chain(mdns) {
            match merged.iter_mut().find(|m| m.info.id == f.info.id) {
                Some(m) => {
                    let keep_tls = m.endpoint.accept_invalid_certs;
                    // Prefer a reachable answer, and plain HTTP over HTTPS for the same device.
                    let better = m.info.status == ScannerStatus::Offline
                        || (m.endpoint.base.starts_with("https") && f.endpoint.base.starts_with("http:"));
                    if better {
                        let name = m.info.name.clone();
                        *m = f;
                        m.info.name = name;
                        m.endpoint.accept_invalid_certs |= keep_tls;
                    }
                }
                None => merged.push(f),
            }
        }
        let mut known = self.known.lock().unwrap();
        for f in &merged {
            known.insert(f.info.id.clone(), f.clone());
        }
        Ok(merged.into_iter().map(|f| f.info).collect())
    }

    async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        let found = self.known.lock().unwrap().get(id).cloned();
        let f = match found {
            Some(f) => f,
            None => {
                self.discover().await?;
                self.known.lock().unwrap().get(id).cloned().ok_or_else(|| Error::ScannerNotFound(id.into()))?
            }
        };
        client::open(f.info, f.endpoint)
    }
}

// ── mDNS ────────────────────────────────────────────────────────────────────

const SERVICE_HTTP: &str = "_uscan._tcp.local.";
const SERVICE_HTTPS: &str = "_uscans._tcp.local.";

/// What a DNS-SD answer tells us, independent of the mdns library (unit-testable).
#[derive(Debug, Clone, Default)]
pub struct ServiceRecord {
    pub instance: String,
    pub host: String,
    pub port: u16,
    pub addresses: Vec<IpAddr>,
    pub secure: bool,
    pub txt: HashMap<String, String>,
}

/// Build what we show and how we connect from a DNS-SD record.
pub fn record_to_found(r: &ServiceRecord) -> (ScannerInfo, Endpoint) {
    let rs = r.txt.get("rs").map(|s| s.trim_matches('/').to_string()).unwrap_or_else(|| "eSCL".into());
    // Prefer a routable IPv4 address; link-local IPv6 needs a scope the URL can't carry.
    let host = r
        .addresses
        .iter()
        .find(|a| matches!(a, IpAddr::V4(v) if !v.is_link_local()))
        .map(|a| a.to_string())
        .unwrap_or_else(|| r.host.trim_end_matches('.').to_string());
    let scheme = if r.secure { "https" } else { "http" };
    let base = if rs.is_empty() {
        format!("{scheme}://{host}:{}/", r.port)
    } else {
        format!("{scheme}://{host}:{}/{rs}/", r.port)
    };
    let name = r.txt.get("ty").filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| r.instance.clone());
    let (manufacturer, model) = split_make_model(&name);
    let info = ScannerInfo {
        id: id_for(r.txt.get("uuid").map(String::as_str), &format!("{host}:{}", r.port)),
        name,
        manufacturer,
        model,
        transport: Transport::Escl,
        address: Some(host),
        status: ScannerStatus::Idle,
        duplicate_of: None,
    };
    // HTTPS scanners nearly always use self-signed certificates; the connection still encrypts.
    (info, Endpoint::new(base, r.secure))
}

async fn mdns_browse(wait: Duration) -> Result<Vec<Found>> {
    use mdns_sd::{ServiceDaemon, ServiceEvent};
    let daemon = ServiceDaemon::new().map_err(|e| Error::Device(e.to_string()))?;
    let http = daemon.browse(SERVICE_HTTP).map_err(|e| Error::Device(e.to_string()))?;
    let https = daemon.browse(SERVICE_HTTPS).map_err(|e| Error::Device(e.to_string()))?;
    let deadline = tokio::time::Instant::now() + wait;
    let mut out = Vec::new();
    loop {
        let event = tokio::select! {
            e = http.recv_async() => e.ok(),
            e = https.recv_async() => e.ok(),
            _ = tokio::time::sleep_until(deadline) => break,
        };
        if let Some(ServiceEvent::ServiceResolved(s)) = event {
            let txt = s
                .get_properties()
                .iter()
                .map(|p| (p.key().to_lowercase(), p.val_str().to_string()))
                .collect();
            let rec = ServiceRecord {
                instance: mdns_sd::instance_name_unescaped(s.get_fullname()).to_string(),
                host: s.get_hostname().to_string(),
                port: s.get_port(),
                addresses: s.get_addresses_v4().into_iter().map(IpAddr::V4).collect(),
                secure: s.ty_domain.starts_with("_uscans"),
                txt,
            };
            let (info, endpoint) = record_to_found(&rec);
            out.push(Found { info, endpoint });
        }
    }
    let _ = daemon.shutdown();
    Ok(out)
}

// ── Adding by address ───────────────────────────────────────────────────────

/// Candidate service URLs for what the user typed.
pub fn candidate_urls(input: &str) -> Result<Vec<String>> {
    let input = input.trim();
    if input.is_empty() || input.contains(char::is_whitespace) {
        return Err(Error::Invalid("enter an IP address or host name, like 192.168.1.20".into()));
    }
    if input.contains("://") {
        let url = reqwest::Url::parse(input).map_err(|_| Error::Invalid("that address isn't valid".into()))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Invalid("use an http:// or https:// address".into()));
        }
        let path = url.path().trim_matches('/');
        let base = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
        let base = match url.port() {
            Some(p) => format!("{base}:{p}"),
            None => base,
        };
        return Ok(vec![if path.is_empty() { format!("{base}/eSCL/") } else { format!("{base}/{path}/") }]);
    }
    // Bare host or host:port (IPv6 in brackets).
    let has_port = input.rsplit_once(':').is_some_and(|(h, p)| p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')));
    if has_port {
        return Ok(vec![format!("http://{input}/eSCL/"), format!("https://{input}/eSCL/")]);
    }
    let host = if input.contains(':') && !input.starts_with('[') { format!("[{input}]") } else { input.to_string() };
    Ok(vec![
        format!("http://{host}/eSCL/"),
        format!("https://{host}/eSCL/"),
        format!("http://{host}:8080/eSCL/"),
        format!("https://{host}:9096/eSCL/"),
        format!("http://{host}:60000/eSCL/"),
    ])
}

async fn probe_address(input: &str, accept_invalid_certs: bool) -> Result<(Endpoint, xml::EsclCaps)> {
    let mut last = Error::Device("no scanner answered at that address".into());
    let mut cert_problem = false;
    for url in candidate_urls(input)? {
        let ep = Endpoint::new(url, accept_invalid_certs);
        let c = ep.client(Duration::from_secs(4))?;
        match client::fetch_capabilities(&c, &ep).await {
            Ok(caps) => return Ok((ep, caps)),
            Err(e) => {
                cert_problem |= e.to_string().contains("certificate");
                last = e;
            }
        }
    }
    if cert_problem && !accept_invalid_certs {
        return Err(Error::Device(
            "the scanner answered over HTTPS with a self-signed certificate. Allow it and try again".into(),
        ));
    }
    Err(match last {
        Error::Device(m) if m.contains("couldn't reach") || m.contains("in time") => {
            Error::Device("no scanner answered at that address. Check it's switched on and on this network".into())
        }
        e => e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_sd_record_becomes_an_endpoint() {
        let rec = ServiceRecord {
            instance: "Example MF-4200 [0EC4A1]".into(),
            host: "mf-4200.local.".into(),
            port: 80,
            addresses: vec!["fe80::1".parse().unwrap(), "192.0.2.10".parse().unwrap()],
            secure: false,
            txt: [("rs", "/eSCL"), ("ty", "Example Imaging MF-4200"), ("uuid", "4509A320-00A0-008F-00B6-002507510ECA")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        let (info, ep) = record_to_found(&rec);
        assert_eq!(info.id, "escl:4509a320-00a0-008f-00b6-002507510eca");
        assert_eq!(info.name, "Example Imaging MF-4200");
        assert_eq!(info.manufacturer, "Example");
        assert_eq!(ep.base, "http://192.0.2.10:80/eSCL/");
        assert!(!ep.accept_invalid_certs);
    }

    #[test]
    fn secure_record_without_txt_falls_back_sensibly() {
        let rec = ServiceRecord { instance: "Scanner".into(), host: "scan.local.".into(), port: 443, secure: true, ..Default::default() };
        let (info, ep) = record_to_found(&rec);
        assert_eq!(ep.base, "https://scan.local:443/eSCL/");
        assert!(ep.accept_invalid_certs);
        assert_eq!(info.id, "escl:scan.local:443");
        assert_eq!(info.name, "Scanner");
    }

    #[test]
    fn candidate_urls_cover_common_layouts() {
        assert_eq!(candidate_urls("192.0.2.10").unwrap()[0], "http://192.0.2.10/eSCL/");
        assert_eq!(candidate_urls("192.0.2.10").unwrap().len(), 5);
        assert_eq!(candidate_urls("192.0.2.10:8080").unwrap(), vec!["http://192.0.2.10:8080/eSCL/", "https://192.0.2.10:8080/eSCL/"]);
        assert_eq!(candidate_urls("https://scanner.lan").unwrap(), vec!["https://scanner.lan/eSCL/"]);
        assert_eq!(candidate_urls("http://scanner.lan:9095/escl").unwrap(), vec!["http://scanner.lan:9095/escl/"]);
        assert_eq!(candidate_urls("fe80::1").unwrap()[0], "http://[fe80::1]/eSCL/");
        assert_eq!(candidate_urls("[2001:db8::1]:80").unwrap()[0], "http://[2001:db8::1]:80/eSCL/");
        assert!(candidate_urls("").is_err());
        assert!(candidate_urls("my scanner").is_err());
        assert!(candidate_urls("ftp://x").is_err());
    }
}
