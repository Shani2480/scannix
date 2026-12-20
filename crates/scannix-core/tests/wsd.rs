//! WS-Scan subscription against a fake scanner over real HTTP, ending with a Scan press.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{Router, body::Bytes, extract::State, http::StatusCode, routing::post};
use scannix_core::backend::wsd::{self, Listener, WsdDevice};
use tokio::sync::mpsc;

#[derive(Default)]
struct Seen {
    actions: Vec<String>,
    bodies: Vec<String>,
}

type Shared = Arc<(Mutex<Seen>, String)>;

async fn device(State(s): State<Shared>, body: Bytes) -> (StatusCode, String) {
    let text = String::from_utf8_lossy(&body).into_owned();
    let action = ["Get", "Subscribe", "Renew", "Unsubscribe"].into_iter().find(|a| text.contains(&format!("/{a}</wsa:Action>"))).unwrap_or("?");
    {
        let mut seen = s.0.lock().unwrap();
        seen.actions.push(action.to_string());
        seen.bodies.push(text.clone());
    }
    let base = &s.1;
    let env = |b: &str| format!(r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:e="http://schemas.xmlsoap.org/ws/2004/08/eventing" xmlns:m="http://schemas.xmlsoap.org/ws/2004/09/mex" xmlns:d="http://schemas.xmlsoap.org/ws/2006/02/devprof"><s:Header/><s:Body>{b}</s:Body></s:Envelope>"#);
    let body = match action {
        "Get" => env(&format!(r#"<m:Metadata><m:MetadataSection Dialect="http://schemas.xmlsoap.org/ws/2006/02/devprof/Relationship"><d:Relationship><d:Hosted><a:EndpointReference><a:Address>{base}/scan</a:Address></a:EndpointReference><d:Types>wscn:ScannerServiceType</d:Types></d:Hosted><d:Hosted><a:EndpointReference><a:Address>http://203.0.113.9/elsewhere</a:Address></a:EndpointReference><d:Types>wscn:ScannerServiceType</d:Types></d:Hosted></d:Relationship></m:MetadataSection></m:Metadata>"#)),
        "Subscribe" => env(&format!(r#"<e:SubscribeResponse><e:SubscriptionManager><a:Address>{base}/scan</a:Address><a:ReferenceParameters><e:Identifier>urn:uuid:sub-1</e:Identifier></a:ReferenceParameters></e:SubscriptionManager><e:Expires>PT30M</e:Expires></e:SubscribeResponse>"#)),
        "Renew" => env("<e:RenewResponse><e:Expires>PT1H</e:Expires></e:RenewResponse>"),
        _ => env(""),
    };
    (StatusCode::OK, body)
}

#[tokio::test]
async fn subscribe_renew_and_hear_a_press() {
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", sock.local_addr().unwrap());
    let shared: Shared = Arc::new((Mutex::new(Seen::default()), base.clone()));
    let app = Router::new().route("/wsd", post(device)).route("/scan", post(device)).with_state(shared.clone());
    tokio::spawn(async move { axum::serve(sock, app).await.unwrap() });

    let ip = "127.0.0.1".parse().unwrap();
    let dev = WsdDevice { endpoint: "urn:uuid:fake-scanner".into(), xaddrs: vec![format!("{base}/wsd")] };
    // The service on another host is never used.
    let service = wsd::scan_service(&dev, ip).await.unwrap();
    assert_eq!(service, format!("{base}/scan"));

    let listener = Listener::bind_on(ip).await.unwrap();
    let (notify_to, secret) = (listener.notify_to.clone(), listener.secret.clone());
    let sub = wsd::subscribe(&service, &notify_to, "Scannix test-pc", &secret).await.unwrap();
    assert_eq!(sub.identifier.as_deref(), Some("urn:uuid:sub-1"));
    assert_eq!(sub.expires, Duration::from_secs(1800));
    let sent = shared.0.lock().unwrap().bodies.last().unwrap().clone();
    assert!(sent.contains("<sca:ClientDisplayName>Scannix test-pc</sca:ClientDisplayName>"), "{sent}");
    assert!(sent.contains(&notify_to) && sent.contains(&secret));

    assert_eq!(wsd::renew(&sub).await.unwrap(), Duration::from_secs(3600));
    assert!(shared.0.lock().unwrap().bodies.last().unwrap().contains("urn:uuid:sub-1"), "renew names the subscription");

    // The scanner posts ScanAvailableEvent when someone picks our name on its panel.
    let (tx, mut rx) = mpsc::channel(4);
    tokio::spawn(listener.serve(ip, tx));
    let event = format!(r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:a="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:e="http://schemas.xmlsoap.org/ws/2004/08/eventing" xmlns:sca="http://schemas.microsoft.com/windows/2006/08/wdp/scan"><s:Header><a:Action>http://schemas.microsoft.com/windows/2006/08/wdp/scan/ScanAvailableEvent</a:Action><e:Identifier>urn:uuid:{secret}</e:Identifier></s:Header><s:Body><sca:ScanAvailableEvent><sca:ClientContext>Scannix</sca:ClientContext><sca:ScanIdentifier>7</sca:ScanIdentifier></sca:ScanAvailableEvent></s:Body></s:Envelope>"#);
    let r = reqwest::Client::new().post(&notify_to).body(event).send().await.unwrap();
    assert_eq!(r.status(), 202);
    assert_eq!(tokio::time::timeout(Duration::from_secs(2), rx.recv()).await.unwrap(), Some(()));

    wsd::unsubscribe(&sub).await;
    assert_eq!(shared.0.lock().unwrap().actions, ["Get", "Subscribe", "Renew", "Unsubscribe"]);
}
