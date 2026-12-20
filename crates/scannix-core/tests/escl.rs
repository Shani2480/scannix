//! eSCL client against a fake scanner over real HTTP.

#[path = "support/fake_escl.rs"]
mod fake_escl;

use std::sync::Arc;
use std::time::Duration;

use fake_escl::{FakeOptions, start};
use scannix_core::Error;
use scannix_core::backend::escl::{EsclDiscovery, EsclOptions};
use scannix_core::backend::{BackendRegistry, ScannerDiscovery};
use scannix_core::model::*;
use scannix_core::scan::{ScanContext, ScanEvent, ScanOutcome, ScanRequest, run_scan};
use scannix_core::session::SessionStore;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

fn offline_discovery() -> EsclDiscovery {
    EsclDiscovery::new(EsclOptions { mdns: false, ipp_usb: false, ..Default::default() }, None)
}

fn settings(source: InputSource) -> ScanSettings {
    ScanSettings { source, dpi: 150, color_mode: ColorMode::Grayscale, ..Default::default() }
}

#[tokio::test]
async fn add_by_address_then_scan_two_sided_with_separator() {
    let (addr, state) = start(FakeOptions::default()).await;
    let escl = Arc::new(offline_discovery());
    let info = escl.add_by_address(&addr.to_string(), false).await.unwrap();
    assert_eq!(info.name, "Example Imaging MF-4200");
    assert_eq!(info.id, "escl:4509a320-00a0-008f-00b6-002507510eca");

    let registry = BackendRegistry::new().with(escl.clone());
    let listed = registry.discover_all().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, ScannerStatus::Idle);
    let dev = registry.open(&info.id).await.unwrap();
    let caps = dev.capabilities().await.unwrap();
    assert!(caps.source(InputSource::AdfDuplex).is_some());

    let tmp = tempfile::tempdir().unwrap();
    let store = SessionStore::new(tmp.path());
    let ctx = ScanContext { session: Arc::new(Mutex::new(store.open_latest_or_new().unwrap())), store };
    let req = ScanRequest {
        scanner_id: info.id.clone(),
        settings: settings(InputSource::AdfDuplex),
        duplex: DuplexMode::Hardware,
        blank: BlankPolicy { skip_blanks: true, sensitivity: 0.5 },
        grouping: GroupingRule::BlankSeparator,
        auto_straighten: false,
        clean_documents: false,
        find_duplicates: true,
    };
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let ev = events.clone();
    let out = run_scan(&ctx, dev, req, CancellationToken::new(), Arc::new(move |e| ev.lock().unwrap().push(e))).await.unwrap();
    assert!(matches!(out, ScanOutcome::Completed { kept: 7, skipped: 3, duplicates: 0 }), "{:?}", match &out { ScanOutcome::Completed { kept, skipped, duplicates } => (*kept, *skipped, *duplicates), _ => (0, 0, 0) });
    let s = ctx.session.lock().await;
    assert_eq!(s.groups.iter().map(|g| g.pages.len()).collect::<Vec<_>>(), vec![3, 4]);
    assert!(events.lock().unwrap().iter().any(|e| matches!(e, ScanEvent::PageProgress { fraction, .. } if *fraction > 0.0)));

    let body = state.lock().unwrap().settings.last().cloned().unwrap();
    assert!(body.contains("<scan:Duplex>true</scan:Duplex>"));
    assert!(body.contains("<scan:ColorMode>Grayscale8</scan:ColorMode>"));
    assert!(body.contains("<scan:XResolution>150</scan:XResolution>"));
}

#[tokio::test]
async fn flatbed_with_paper_size_sends_the_region() {
    let (addr, state) = start(FakeOptions::default()).await;
    let escl = offline_discovery();
    let info = escl.add_by_address(&format!("http://{addr}/eSCL"), false).await.unwrap();
    let dev = escl.open(&info.id).await.unwrap();
    let mut s = settings(InputSource::Flatbed);
    s.paper = PaperSize::A5;
    let mut job = dev.start_job(&s).await.unwrap();
    let cancel = CancellationToken::new();
    let page = job.next_page(&cancel, &mut |_| {}).await.unwrap().unwrap();
    assert!(page.image.width() > 1000);
    assert!(job.next_page(&cancel, &mut |_| {}).await.unwrap().is_none());
    let body = state.lock().unwrap().settings.last().cloned().unwrap();
    // A5 = 148 × 210 mm = 1748 × 2480 in 1/300 inch.
    assert!(body.contains("<pwg:Width>1748</pwg:Width>"), "{body}");
    assert!(body.contains("<pwg:Height>2480</pwg:Height>"));
    assert!(body.contains("<pwg:InputSource>Platen</pwg:InputSource>"));
}

#[tokio::test]
async fn busy_scanner_is_retried() {
    let (addr, _) = start(FakeOptions { busy_first: true, ..Default::default() }).await;
    let escl = offline_discovery();
    let info = escl.add_by_address(&addr.to_string(), false).await.unwrap();
    let dev = escl.open(&info.id).await.unwrap();
    let mut job = dev.start_job(&settings(InputSource::Flatbed)).await.unwrap();
    assert!(job.next_page(&CancellationToken::new(), &mut |_| {}).await.unwrap().is_some());
}

#[tokio::test]
async fn empty_feeder_is_reported() {
    let (addr, _) = start(FakeOptions { empty_feeder: true, ..Default::default() }).await;
    let escl = offline_discovery();
    let info = escl.add_by_address(&addr.to_string(), false).await.unwrap();
    let dev = escl.open(&info.id).await.unwrap();
    let mut job = dev.start_job(&settings(InputSource::Adf)).await.unwrap();
    let r = job.next_page(&CancellationToken::new(), &mut |_| {}).await;
    assert!(matches!(r, Err(Error::FeederEmpty)), "{:?}", r.err());
}

#[tokio::test]
async fn cancel_deletes_the_job_on_the_scanner() {
    let (addr, state) = start(FakeOptions { page_delay: Duration::from_secs(5), ..Default::default() }).await;
    let escl = offline_discovery();
    let info = escl.add_by_address(&addr.to_string(), false).await.unwrap();
    let dev = escl.open(&info.id).await.unwrap();
    let mut job = dev.start_job(&settings(InputSource::Adf)).await.unwrap();
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        c2.cancel();
    });
    let started = std::time::Instant::now();
    let r = job.next_page(&cancel, &mut |_| {}).await;
    assert!(matches!(r, Err(Error::Cancelled)));
    assert!(started.elapsed() < Duration::from_secs(2), "cancel must not wait for the page");
    assert_eq!(state.lock().unwrap().deleted, vec![1]);
}

#[tokio::test]
async fn nothing_listening_gives_a_plain_message() {
    let escl = offline_discovery();
    // Port 9 (discard) on localhost: nothing answers.
    let e = escl.add_by_address("127.0.0.1:9", false).await.unwrap_err().to_string();
    assert!(e.contains("no scanner answered"), "{e}");
    assert!(escl.saved().is_empty());
}

#[tokio::test]
async fn saved_scanners_persist_and_can_be_removed() {
    let (addr, _) = start(FakeOptions::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scanners.json");
    let opts = EsclOptions { mdns: false, ipp_usb: false, ..Default::default() };
    let id = EsclDiscovery::new(opts.clone(), Some(path.clone())).add_by_address(&addr.to_string(), false).await.unwrap().id;
    let again = EsclDiscovery::new(opts.clone(), Some(path.clone()));
    assert_eq!(again.discover().await.unwrap()[0].id, id);
    assert!(again.remove_saved(&id).unwrap());
    assert!(EsclDiscovery::new(opts, Some(path)).discover().await.unwrap().is_empty());
}
