//! SANE backend against SANE's own `test` driver (skipped when libsane-test isn't installed).
#![cfg(all(feature = "sane", target_os = "linux"))]

use std::sync::Once;

use scannix_core::Error;
use scannix_core::backend::sane::SaneDiscovery;
use scannix_core::backend::{BackendRegistry, ScannerDiscovery};
use scannix_core::model::*;
use tokio_util::sync::CancellationToken;

static SETUP: Once = Once::new();

/// Point SANE at a private config that enables only the test driver. Returns false (skip) if
/// the driver isn't installed.
fn setup() -> bool {
    let present = ["/usr/lib/sane/libsane-test.so.1", "/usr/lib/x86_64-linux-gnu/sane/libsane-test.so.1", "/usr/lib64/sane/libsane-test.so.1"]
        .iter()
        .any(|p| std::path::Path::new(p).exists());
    if !present {
        eprintln!("libsane-test not installed; skipping");
        return false;
    }
    SETUP.call_once(|| {
        let dir = std::env::temp_dir().join(format!("scannix-sane-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dll.conf"), "test\n").unwrap();
        std::fs::write(dir.join("test.conf"), "number_of_devices 1\n").unwrap();
        // SAFETY: done once, before libsane is loaded and before other threads read the environment.
        unsafe { std::env::set_var("SANE_CONFIG_DIR", &dir) };
    });
    true
}

fn settings(source: InputSource, mode: ColorMode, dpi: u32) -> ScanSettings {
    ScanSettings { source, dpi, color_mode: mode, ..Default::default() }
}

/// One test function so the single libsane instance is used in order.
#[tokio::test]
async fn test_driver_end_to_end() {
    if !setup() {
        return;
    }
    let sane = SaneDiscovery::new();
    let list = sane.discover().await.unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].id, "sane:test:0");
    assert_eq!(list[0].transport, Transport::Sane);

    let reg = BackendRegistry::new().with(std::sync::Arc::new(SaneDiscovery::new()));
    reg.discover_all().await;
    let dev = reg.open("sane:test:0").await.unwrap();
    let caps = dev.capabilities().await.unwrap();
    let kinds: Vec<_> = caps.sources.iter().map(|s| s.source).collect();
    assert_eq!(kinds, vec![InputSource::Flatbed, InputSource::Adf]);
    let flat = caps.source(InputSource::Flatbed).unwrap();
    assert!(flat.resolutions.contains(&300) && flat.resolutions.contains(&75));
    assert_eq!(flat.color_modes, vec![ColorMode::Color, ColorMode::Grayscale]);
    assert!((flat.max_width_mm - 200.0).abs() < 0.5, "{}", flat.max_width_mm);

    // Flatbed, colour, a 50 × 40 mm area at 100 dpi → about 197 × 157 px.
    let mut s = settings(InputSource::Flatbed, ColorMode::Color, 100);
    s.area = Some(ScanArea { x_mm: 10.0, y_mm: 10.0, width_mm: 50.0, height_mm: 40.0 });
    let mut job = dev.start_job(&s).await.unwrap();
    let mut fractions = Vec::new();
    let page = job.next_page(&CancellationToken::new(), &mut |f| fractions.push(f)).await.unwrap().unwrap();
    assert!(matches!(page.image, image::DynamicImage::ImageRgb8(_)));
    assert!((page.image.width() as i32 - 197).abs() <= 2, "{}", page.image.width());
    assert!((page.image.height() as i32 - 157).abs() <= 2, "{}", page.image.height());
    assert_eq!(page.dpi, 100);
    assert_eq!(fractions.last().copied(), Some(1.0));
    assert!(job.next_page(&CancellationToken::new(), &mut |_| {}).await.unwrap().is_none());
    drop(job);

    // Grey, whole bed, from the feeder: several pages, then it runs out.
    let mut job = dev.start_job(&settings(InputSource::Adf, ColorMode::Grayscale, 75)).await.unwrap();
    let mut pages = 0;
    while let Some(p) = job.next_page(&CancellationToken::new(), &mut |_| {}).await.unwrap() {
        assert!(matches!(p.image, image::DynamicImage::ImageLuma8(_)));
        pages += 1;
        assert!(pages < 50, "feeder never ran out");
    }
    assert!(pages >= 1);
    drop(job);

    // A second job while one runs is refused.
    let job = dev.start_job(&settings(InputSource::Flatbed, ColorMode::Grayscale, 75)).await.unwrap();
    assert!(matches!(dev.start_job(&settings(InputSource::Flatbed, ColorMode::Grayscale, 75)).await, Err(Error::Busy)));
    drop(job);

    // Cancel before reading.
    let mut job = dev.start_job(&settings(InputSource::Flatbed, ColorMode::Color, 600)).await.unwrap();
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert!(matches!(job.next_page(&cancel, &mut |_| {}).await, Err(Error::Cancelled)));
}
