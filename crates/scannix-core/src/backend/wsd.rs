//! WS-Scan "scan to computer": the Scan button of a network scanner.
//!
//! Scannix finds the scanner with WS-Discovery, asks it (WS-Transfer Get) for its scan service,
//! and subscribes (WS-Eventing) to `ScanAvailableEvent` with a destination named after this
//! computer. When someone presses Scan on the scanner and picks that destination, the scanner
//! posts the event to a small HTTP listener here. The scan itself then runs over eSCL, like any
//! other scan.
//!
//! The listener is the only place Scannix accepts connections from the network, so it is kept
//! narrow: bound to the one local address that faces the scanner, only the scanner's own IP may
//! talk to it, only `POST` to a path with a random token, small bodies, short timeouts and a few
//! connections at a time.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Semaphore, mpsc};
use uuid::Uuid;

use super::escl::xml::{Node, parse};
use crate::{Error, Result};

const SOAP: &str = "http://www.w3.org/2003/05/soap-envelope";
const WSA: &str = "http://schemas.xmlsoap.org/ws/2004/08/addressing";
const WSD: &str = "http://schemas.xmlsoap.org/ws/2005/04/discovery";
const WSE: &str = "http://schemas.xmlsoap.org/ws/2004/08/eventing";
const SCAN: &str = "http://schemas.microsoft.com/windows/2006/08/wdp/scan";
const ANONYMOUS: &str = "http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous";
const SCAN_AVAILABLE: &str = "http://schemas.microsoft.com/windows/2006/08/wdp/scan/ScanAvailableEvent";
const MULTICAST: &str = "239.255.255.250:3702";

/// Bodies the listener accepts (a ScanAvailableEvent is well under 4 KB).
const MAX_BODY: usize = 64 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 4;
const READ_TIMEOUT: Duration = Duration::from_secs(5);

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn envelope(to: &str, action: &str, extra_header: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><soap:Envelope xmlns:soap="{SOAP}" xmlns:wsa="{WSA}" xmlns:wsd="{WSD}" xmlns:wse="{WSE}" xmlns:sca="{SCAN}"><soap:Header><wsa:To>{to}</wsa:To><wsa:Action>{action}</wsa:Action><wsa:MessageID>urn:uuid:{id}</wsa:MessageID><wsa:ReplyTo><wsa:Address>{ANONYMOUS}</wsa:Address></wsa:ReplyTo>{extra_header}</soap:Header><soap:Body>{body}</soap:Body></soap:Envelope>"#,
        to = escape(to),
        id = Uuid::new_v4(),
    )
}

/// A scanner that answered a WS-Discovery probe.
#[derive(Debug, Clone, PartialEq)]
pub struct WsdDevice {
    /// Its endpoint reference (`urn:uuid:…`), the `To` of messages to the device.
    pub endpoint: String,
    /// Where it can be reached over HTTP.
    pub xaddrs: Vec<String>,
}

impl WsdDevice {
    /// The address (host part of an XAddr) is `ip`.
    pub fn is_at(&self, ip: IpAddr) -> bool {
        self.xaddrs.iter().any(|x| reqwest::Url::parse(x).ok().and_then(|u| u.host_str().map(|h| h.trim_matches(['[', ']']).parse::<IpAddr>().ok() == Some(ip))).unwrap_or(false))
    }
}

/// Scanners in a ProbeMatches message.
pub fn parse_probe_matches(xml: &str) -> Vec<WsdDevice> {
    let Ok(root) = parse(xml) else { return Vec::new() };
    let mut matches = Vec::new();
    root.descendants("ProbeMatch", &mut matches);
    matches
        .into_iter()
        .filter(|m| m.text_of(&["Types"]).is_none_or(|t| t.contains("ScanDeviceType")))
        .filter_map(|m| {
            Some(WsdDevice {
                endpoint: m.text_of(&["EndpointReference", "Address"])?.to_string(),
                xaddrs: m.text_of(&["XAddrs"])?.split_whitespace().filter(|x| x.starts_with("http://") || x.starts_with("https://")).map(String::from).collect(),
            })
        })
        .filter(|d| !d.xaddrs.is_empty())
        .collect()
}

/// Ask the local network for WS-Scan scanners (answers within `wait`).
pub async fn probe(wait: Duration) -> Result<Vec<WsdDevice>> {
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    let msg = envelope("urn:schemas-xmlsoap-org:ws:2005:04:discovery", "http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe", "", "<wsd:Probe><wsd:Types>sca:ScanDeviceType</wsd:Types></wsd:Probe>");
    // UDP is lossy: send twice, as the WS-Discovery spec suggests.
    sock.send_to(msg.as_bytes(), MULTICAST).await?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    sock.send_to(msg.as_bytes(), MULTICAST).await?;
    let mut found: Vec<WsdDevice> = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    let deadline = tokio::time::Instant::now() + wait;
    while let Ok(Ok((n, _))) = tokio::time::timeout_at(deadline, sock.recv_from(&mut buf)).await {
        for d in parse_probe_matches(&String::from_utf8_lossy(&buf[..n])) {
            if !found.iter().any(|f| f.endpoint == d.endpoint) {
                found.push(d);
            }
            if found.len() > 64 {
                return Ok(found);
            }
        }
    }
    Ok(found)
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| Error::Device(e.to_string()))
}

async fn soap(url: &str, body: String) -> Result<Node> {
    let r = client()?
        .post(url)
        .header("Content-Type", "application/soap+xml; charset=utf-8")
        .body(body)
        .send()
        .await
        .map_err(|e| Error::Device(format!("the scanner didn't answer: {e}")))?;
    let status = r.status();
    let bytes = r.bytes().await.map_err(|e| Error::Device(e.to_string()))?;
    if bytes.len() > crate::limits::MAX_XML_BYTES {
        return Err(Error::Device("the scanner sent an oversized answer".into()));
    }
    let root = parse(&String::from_utf8_lossy(&bytes))?;
    if !status.is_success() || root.path(&["Body", "Fault"]).is_some() {
        let why = root.text_of(&["Body", "Fault", "Reason", "Text"]).unwrap_or(status.as_str()).to_string();
        return Err(Error::Device(format!("the scanner refused: {why}")));
    }
    Ok(root)
}

/// Where the device's scan service lives (from its metadata).
pub async fn scan_service(device: &WsdDevice, scanner_ip: IpAddr) -> Result<String> {
    for x in device.xaddrs.iter().filter(|_| device.is_at(scanner_ip)) {
        let Ok(root) = soap(x, envelope(&device.endpoint, "http://schemas.xmlsoap.org/ws/2004/09/transfer/Get", "", "")).await else { continue };
        let mut hosted = Vec::new();
        root.descendants("Hosted", &mut hosted);
        for h in hosted {
            if h.text_of(&["Types"]).is_some_and(|t| t.contains("ScannerServiceType"))
                && let Some(addr) = h.text_of(&["EndpointReference", "Address"])
            {
                // Only ever talk to the scanner itself.
                let same_host = reqwest::Url::parse(addr).ok().and_then(|u| u.host_str().map(|s| s.trim_matches(['[', ']']).parse::<IpAddr>().ok() == Some(scanner_ip))).unwrap_or(false);
                if same_host {
                    return Ok(addr.to_string());
                }
            }
        }
    }
    Err(Error::Unsupported("this scanner doesn't offer WS-Scan".into()))
}

/// A live subscription to the scanner's Scan button.
#[derive(Debug, Clone)]
pub struct Subscription {
    pub manager: String,
    pub identifier: Option<String>,
    pub expires: Duration,
}

/// Lengths like `PT1H`, `PT30M`, `PT3600S` (other forms: half an hour).
pub fn parse_duration(s: &str) -> Duration {
    let s = s.trim();
    let Some(rest) = s.strip_prefix("PT") else { return Duration::from_secs(1800) };
    let (mut secs, mut num) = (0f64, String::new());
    for c in rest.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'H' | 'M' | 'S' => {
                let v: f64 = num.parse().unwrap_or(0.0);
                secs += v * match c {
                    'H' => 3600.0,
                    'M' => 60.0,
                    _ => 1.0,
                };
                num.clear();
            }
            _ => return Duration::from_secs(1800),
        }
    }
    Duration::from_secs_f64(secs.clamp(60.0, 24.0 * 3600.0))
}

fn identifier_header(id: &Option<String>) -> String {
    id.as_deref().map(|i| format!("<wse:Identifier>{}</wse:Identifier>", escape(i))).unwrap_or_default()
}

/// Subscribe to ScanAvailableEvent: the scanner shows `display_name` as a destination, and posts
/// to `notify_to` when it's picked.
pub async fn subscribe(service: &str, notify_to: &str, display_name: &str, secret: &str) -> Result<Subscription> {
    let body = format!(
        r#"<wse:Subscribe><wse:Delivery Mode="http://schemas.xmlsoap.org/ws/2004/08/eventing/DeliveryModes/Push"><wse:NotifyTo><wsa:Address>{to}</wsa:Address><wsa:ReferenceParameters><wse:Identifier>urn:uuid:{secret}</wse:Identifier></wsa:ReferenceParameters></wse:NotifyTo></wse:Delivery><wse:Expires>PT1H</wse:Expires><wse:Filter Dialect="http://schemas.xmlsoap.org/ws/2006/02/devprof/Action">{SCAN_AVAILABLE}</wse:Filter><sca:ScanDestinations><sca:ScanDestination><sca:ClientDisplayName>{name}</sca:ClientDisplayName><sca:ClientContext>Scannix</sca:ClientContext></sca:ScanDestination></sca:ScanDestinations></wse:Subscribe>"#,
        to = escape(notify_to),
        secret = escape(secret),
        name = escape(display_name),
    );
    let root = soap(service, envelope(service, "http://schemas.xmlsoap.org/ws/2004/08/eventing/Subscribe", "", &body)).await?;
    let resp = root.path(&["Body", "SubscribeResponse"]).ok_or_else(|| Error::Device("the scanner didn't accept the subscription".into()))?;
    Ok(Subscription {
        manager: resp.text_of(&["SubscriptionManager", "Address"]).unwrap_or(service).to_string(),
        identifier: resp.text_of(&["SubscriptionManager", "ReferenceParameters", "Identifier"]).map(String::from),
        expires: resp.text_of(&["Expires"]).map(parse_duration).unwrap_or(Duration::from_secs(3600)),
    })
}

pub async fn renew(sub: &Subscription) -> Result<Duration> {
    let root = soap(&sub.manager, envelope(&sub.manager, "http://schemas.xmlsoap.org/ws/2004/08/eventing/Renew", &identifier_header(&sub.identifier), "<wse:Renew><wse:Expires>PT1H</wse:Expires></wse:Renew>")).await?;
    Ok(root.text_of(&["Body", "RenewResponse", "Expires"]).map(parse_duration).unwrap_or(Duration::from_secs(3600)))
}

pub async fn unsubscribe(sub: &Subscription) {
    let _ = soap(&sub.manager, envelope(&sub.manager, "http://schemas.xmlsoap.org/ws/2004/08/eventing/Unsubscribe", &identifier_header(&sub.identifier), "<wse:Unsubscribe/>")).await;
}

/// The local address that faces `scanner` (no packet is sent).
pub fn local_address_towards(scanner: IpAddr) -> Result<IpAddr> {
    let sock = std::net::UdpSocket::bind(if scanner.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" })?;
    sock.connect(SocketAddr::new(scanner, 3702))?;
    Ok(sock.local_addr()?.ip())
}

/// The HTTP listener for one scanner's events.
pub struct Listener {
    listener: TcpListener,
    /// The URL the scanner posts to.
    pub notify_to: String,
    /// Random: in the path and in the subscription's reference parameters.
    pub secret: String,
}

impl Listener {
    /// Listen on the local address facing `scanner`, on a free port.
    pub async fn bind(scanner: IpAddr) -> Result<Self> {
        Self::bind_on(local_address_towards(scanner)?).await
    }

    pub async fn bind_on(local: IpAddr) -> Result<Self> {
        let listener = TcpListener::bind(SocketAddr::new(local, 0)).await?;
        let addr = listener.local_addr()?;
        let secret = Uuid::new_v4().simple().to_string();
        let host = if addr.is_ipv6() { format!("[{}]", addr.ip()) } else { addr.ip().to_string() };
        Ok(Self { notify_to: format!("http://{host}:{}/scannix/{secret}", addr.port()), listener, secret })
    }

    /// Accept events from `scanner` until dropped; each Scan press sends `()` on `presses`.
    pub async fn serve(self, scanner: IpAddr, presses: mpsc::Sender<()>) {
        let gate = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let path = format!("/scannix/{}", self.secret);
        loop {
            let Ok((stream, peer)) = self.listener.accept().await else { continue };
            // Only the scanner may talk to us; anyone else is hung up on at once.
            if peer.ip() != scanner {
                drop(stream);
                continue;
            }
            let Ok(permit) = gate.clone().try_acquire_owned() else { continue };
            let (path, presses, secret) = (path.clone(), presses.clone(), self.secret.clone());
            tokio::spawn(async move {
                let _permit = permit;
                let ok = tokio::time::timeout(READ_TIMEOUT, handle(stream, &path, &secret)).await;
                if let Ok(Ok(true)) = ok {
                    let _ = presses.try_send(());
                }
            });
        }
    }
}

/// One request: answers it and tells whether it was a ScanAvailableEvent for us.
async fn handle(mut stream: TcpStream, path: &str, secret: &str) -> Result<bool> {
    let (status, event) = match read_request(&mut stream).await {
        Ok((method, target, body)) if method == "POST" && target == path => (202, is_scan_event(&body, secret)),
        Ok(_) => (404, false),
        Err(e) if e.to_string().contains("too large") => (413, false),
        Err(_) => (400, false),
    };
    let reason = match status {
        202 => "Accepted",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Bad Request",
    };
    let _ = stream.write_all(format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await;
    let _ = stream.shutdown().await;
    Ok(event)
}

fn too_large() -> Error {
    Error::Invalid("request too large".into())
}

/// Method, target and body of one HTTP/1.1 request (Content-Length or chunked), within limits.
async fn read_request(stream: &mut TcpStream) -> Result<(String, String, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(too_large());
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Err(Error::Invalid("connection closed".into()));
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut start = lines.next().unwrap_or("").split_whitespace();
    let (method, target) = (start.next().unwrap_or("").to_string(), start.next().unwrap_or("").to_string());
    let header = |name: &str| head.split("\r\n").skip(1).find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let mut body = buf[head_end + 4..].to_vec();
    if header("Transfer-Encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        // Read everything (bounded), then decode the chunks.
        loop {
            if body.windows(5).any(|w| w == b"0\r\n\r\n") {
                break;
            }
            if body.len() > MAX_BODY {
                return Err(too_large());
            }
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body = dechunk(&body).ok_or_else(|| Error::Invalid("bad chunked body".into()))?;
    } else {
        let len: usize = header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
        if len > MAX_BODY {
            return Err(too_large());
        }
        while body.len() < len {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(len);
    }
    if body.len() > MAX_BODY {
        return Err(too_large());
    }
    Ok((method, target, String::from_utf8_lossy(&body).into_owned()))
}

fn dechunk(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = data;
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&rest[..line_end]).ok()?.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if rest.len() < size + 2 || out.len() + size > MAX_BODY {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

/// A ScanAvailableEvent carrying our subscription's secret (when the scanner echoes it).
pub fn is_scan_event(xml: &str, secret: &str) -> bool {
    let Ok(root) = parse(xml) else { return false };
    let action_ok = root.text_of(&["Header", "Action"]).is_none_or(|a| a == SCAN_AVAILABLE);
    let body_ok = root.path(&["Body", "ScanAvailableEvent"]).is_some();
    // WS-Addressing echoes our reference parameters as headers; some scanners leave them out.
    let id_ok = root.text_of(&["Header", "Identifier"]).is_none_or(|i| i.trim_start_matches("urn:uuid:") == secret);
    action_ok && body_ok && id_ok
}

/// The name this computer shows on the scanner's panel.
pub fn display_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .map(|h| h.trim().chars().filter(|c| c.is_alphanumeric() || *c == '-').take(16).collect::<String>())
        .filter(|h| !h.is_empty());
    match host {
        Some(h) => format!("Scannix {h}"),
        None => "Scannix".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE_MATCHES: &str = r#"<?xml version="1.0"?><soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope" xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:wsd="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:wscn="http://schemas.microsoft.com/windows/2006/08/wdp/scan"><soap:Header><wsa:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/ProbeMatches</wsa:Action></soap:Header><soap:Body><wsd:ProbeMatches><wsd:ProbeMatch><wsa:EndpointReference><wsa:Address>urn:uuid:16a65700-007c-1000-bb49-00000000a1b2</wsa:Address></wsa:EndpointReference><wsd:Types>wscn:ScanDeviceType</wsd:Types><wsd:XAddrs>http://192.168.1.40:80/WDP/SCAN</wsd:XAddrs></wsd:ProbeMatch><wsd:ProbeMatch><wsa:EndpointReference><wsa:Address>urn:uuid:printer-only</wsa:Address></wsa:EndpointReference><wsd:Types>wprt:PrintDeviceType</wsd:Types><wsd:XAddrs>http://192.168.1.41/</wsd:XAddrs></wsd:ProbeMatch></wsd:ProbeMatches></soap:Body></soap:Envelope>"#;

    #[test]
    fn reads_probe_matches_and_skips_printers() {
        let d = parse_probe_matches(PROBE_MATCHES);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].endpoint, "urn:uuid:16a65700-007c-1000-bb49-00000000a1b2");
        assert!(d[0].is_at("192.168.1.40".parse().unwrap()));
        assert!(!d[0].is_at("192.168.1.41".parse().unwrap()));
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT1H"), Duration::from_secs(3600));
        assert_eq!(parse_duration("PT30M"), Duration::from_secs(1800));
        assert_eq!(parse_duration("PT1H30M10S"), Duration::from_secs(5410));
        assert_eq!(parse_duration("PT5S"), Duration::from_secs(60), "kept to at least a minute");
        assert_eq!(parse_duration("2026-12-20T10:00:00Z"), Duration::from_secs(1800));
    }

    fn event(secret: &str) -> String {
        format!(
            r#"<soap:Envelope xmlns:soap="{SOAP}" xmlns:wsa="{WSA}" xmlns:wse="{WSE}" xmlns:sca="{SCAN}"><soap:Header><wsa:Action>{SCAN_AVAILABLE}</wsa:Action><wse:Identifier>urn:uuid:{secret}</wse:Identifier></soap:Header><soap:Body><sca:ScanAvailableEvent><sca:ClientContext>Scannix</sca:ClientContext><sca:ScanIdentifier>42</sca:ScanIdentifier></sca:ScanAvailableEvent></soap:Body></soap:Envelope>"#
        )
    }

    #[test]
    fn recognises_our_scan_event_only() {
        assert!(is_scan_event(&event("abc"), "abc"));
        assert!(!is_scan_event(&event("someone-else"), "abc"));
        assert!(!is_scan_event("<soap:Envelope xmlns:soap='x'><soap:Body/></soap:Envelope>", "abc"));
        assert!(!is_scan_event("not xml", "abc"));
    }

    #[test]
    fn dechunks() {
        assert_eq!(dechunk(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n").unwrap(), b"hello world");
        assert!(dechunk(b"ff\r\nshort\r\n0\r\n\r\n").is_none());
    }

    async fn post(addr: &str, path: &str, body: &str, chunked: bool) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let req = if chunked {
            format!("POST {path} HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n", body.len())
        } else {
            format!("POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len())
        };
        s.write_all(req.as_bytes()).await.unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out).await;
        out
    }

    /// The listener hears our event from the scanner's address and nothing else.
    #[tokio::test]
    async fn listener_accepts_only_our_event() {
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let l = Listener::bind_on(local).await.unwrap();
        let url = reqwest::Url::parse(&l.notify_to).unwrap();
        let addr = format!("127.0.0.1:{}", url.port().unwrap());
        let (path, secret) = (url.path().to_string(), l.secret.clone());
        let (tx, mut rx) = mpsc::channel(4);
        tokio::spawn(l.serve(local, tx));

        assert!(post(&addr, "/somewhere-else", &event(&secret), false).await.starts_with("HTTP/1.1 404"));
        assert!(post(&addr, &path, &event("wrong"), false).await.starts_with("HTTP/1.1 202"));
        assert!(rx.try_recv().is_err(), "an event for another subscription is ignored");
        let big = "x".repeat(MAX_BODY + 10);
        assert!(post(&addr, &path, &big, false).await.starts_with("HTTP/1.1 413"));

        assert!(post(&addr, &path, &event(&secret), true).await.starts_with("HTTP/1.1 202"));
        let got = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await.unwrap();
        assert_eq!(got, Some(()));
    }

    /// Someone other than the scanner is hung up on without an answer.
    #[tokio::test]
    async fn listener_ignores_other_hosts() {
        let l = Listener::bind_on("127.0.0.1".parse().unwrap()).await.unwrap();
        let url = reqwest::Url::parse(&l.notify_to).unwrap();
        let addr = format!("127.0.0.1:{}", url.port().unwrap());
        let (path, secret) = (url.path().to_string(), l.secret.clone());
        let (tx, mut rx) = mpsc::channel(4);
        // The "scanner" is another address, so 127.0.0.1 is a stranger.
        tokio::spawn(l.serve("192.0.2.7".parse().unwrap(), tx));
        assert_eq!(post(&addr, &path, &event(&secret), false).await, "");
        assert!(rx.try_recv().is_err());
    }
}
