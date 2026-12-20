//! Virtual scanners for development and tests, no hardware needed.
//!
//! * **Virtual Duo** (`mock:duo`): flatbed + feeder + hardware duplex feeder.
//! * **Virtual Feeder** (`mock:feeder`): flatbed + one-sided feeder, for the manual duplex wizard.
//!
//! The flatbed holds three tilted photos and a receipt. The feeder holds a fixed stack of five
//! sheets: a 3-page document whose last sheet has a blank back, a blank separator sheet, then a
//! 4-page document. Turning the stack over (the manual duplex flip) is simulated: after
//! [`ScannerDevice::notify_stack_flipped`] the next one-sided feeder job delivers the backs,
//! last sheet first and upside down, just like a real feeder.

pub mod render;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use image::{DynamicImage, GrayImage};
use tokio_util::sync::CancellationToken;

use super::{ProgressFn, RawPage, ScanJob, ScannerDevice, ScannerDiscovery};
use crate::model::*;
use crate::{Error, Result};
use render::SideContent;

pub const DUO_ID: &str = "mock:duo";
pub const FEEDER_ID: &str = "mock:feeder";
pub const RESOLUTIONS: [u32; 5] = [75, 100, 150, 300, 600];

/// One physical sheet in the mock feeder.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub front: SideContent,
    pub back: SideContent,
}

/// The fixed feeder stack, top sheet first.
pub fn feeder_stack() -> Vec<Sheet> {
    let t = |title: &str, page| SideContent::Text { title: title.into(), page };
    let mut stack = vec![
        Sheet { front: t("Rental agreement", 1), back: t("Rental agreement", 2) },
        Sheet { front: t("Rental agreement", 3), back: SideContent::Blank },
        Sheet { front: SideContent::Blank, back: SideContent::Blank },
        Sheet { front: t("Energy bill", 1), back: t("Energy bill", 2) },
        Sheet { front: t("Energy bill", 3), back: t("Energy bill", 4) },
    ];
    // Debug demos only: the last sheet goes through twice, to show "Possible duplicates".
    if cfg!(debug_assertions) && std::env::var_os("SCANNIX_DOUBLE_FEED").is_some() {
        stack.push(stack[stack.len() - 1].clone());
    }
    stack
}

/// Scan timing of the simulation. Tests use [`Timing::instant`].
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Seconds per A4 page at 300 dpi; scales with pixel count, minimum 0.3 s.
    pub secs_per_page_300dpi: f32,
}

impl Timing {
    pub const REALISTIC: Timing = Timing { secs_per_page_300dpi: 1.6 };
    pub fn instant() -> Timing {
        Timing { secs_per_page_300dpi: 0.0 }
    }
    fn page_duration(&self, dpi: u32) -> Duration {
        if self.secs_per_page_300dpi <= 0.0 {
            return Duration::ZERO;
        }
        let s = self.secs_per_page_300dpi * (dpi as f32 / 300.0).powi(2);
        Duration::from_secs_f32(s.clamp(0.3, 8.0))
    }
}

pub struct MockDiscovery {
    duo: Arc<MockScanner>,
    feeder: Arc<MockScanner>,
}

impl MockDiscovery {
    pub fn new(timing: Timing) -> Self {
        Self {
            duo: Arc::new(MockScanner::new(DUO_ID, "Virtual Duo", true, timing)),
            feeder: Arc::new(MockScanner::new(FEEDER_ID, "Virtual Feeder", false, timing)),
        }
    }
}

#[async_trait]
impl ScannerDiscovery for MockDiscovery {
    fn transport(&self) -> Transport {
        Transport::Mock
    }

    async fn discover(&self) -> Result<Vec<ScannerInfo>> {
        Ok(vec![self.duo.info(), self.feeder.info()])
    }

    async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        match id {
            DUO_ID => Ok(self.duo.clone()),
            FEEDER_ID => Ok(self.feeder.clone()),
            _ => Err(Error::ScannerNotFound(id.into())),
        }
    }
}

pub struct MockScanner {
    id: &'static str,
    name: &'static str,
    hardware_duplex: bool,
    timing: Timing,
    /// The feeder stack is currently turned over (between the two manual duplex passes).
    flipped: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
}

impl MockScanner {
    pub fn new(id: &'static str, name: &'static str, hardware_duplex: bool, timing: Timing) -> Self {
        Self {
            id,
            name,
            hardware_duplex,
            timing,
            flipped: Arc::new(AtomicBool::new(false)),
            busy: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[async_trait]
impl ScannerDevice for MockScanner {
    fn info(&self) -> ScannerInfo {
        ScannerInfo {
            id: self.id.into(),
            name: self.name.into(),
            manufacturer: "Scannix".into(),
            model: if self.hardware_duplex { "Virtual duplex scanner" } else { "Virtual simplex scanner" }.into(),
            transport: Transport::Mock,
            address: None,
            status: if self.busy.load(Ordering::Relaxed) { ScannerStatus::Processing } else { ScannerStatus::Idle },
            duplicate_of: None,
        }
    }

    async fn capabilities(&self) -> Result<ScannerCapabilities> {
        let src = |source, h| SourceCapabilities {
            source,
            resolutions: RESOLUTIONS.to_vec(),
            color_modes: vec![ColorMode::Color, ColorMode::Grayscale, ColorMode::BlackWhite],
            max_width_mm: 216.0,
            max_height_mm: h,
        };
        let mut sources = vec![src(InputSource::Flatbed, 297.0), src(InputSource::Adf, 356.0)];
        if self.hardware_duplex {
            sources.push(src(InputSource::AdfDuplex, 356.0));
        }
        Ok(ScannerCapabilities { sources })
    }

    async fn status(&self) -> Result<ScannerStatus> {
        Ok(self.info().status)
    }

    async fn start_job(&self, settings: &ScanSettings) -> Result<Box<dyn ScanJob>> {
        let caps = self.capabilities().await?;
        let src = caps
            .source(settings.source)
            .ok_or_else(|| Error::Unsupported(format!("{:?}", settings.source)))?;
        if !src.resolutions.contains(&settings.dpi) {
            return Err(Error::Unsupported(format!("{} dpi", settings.dpi)));
        }
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(Error::Busy);
        }

        let seed = rand_seed();
        let queue: Vec<(SideContent, Side, bool)> = match settings.source {
            InputSource::Flatbed => Vec::new(),
            InputSource::AdfDuplex => feeder_stack()
                .into_iter()
                .flat_map(|s| [(s.front, Side::Front, false), (s.back, Side::Back, false)])
                .collect(),
            InputSource::Adf if self.flipped.load(Ordering::SeqCst) => {
                // Stack turned over: backs, last sheet first, upside down.
                feeder_stack().into_iter().rev().map(|s| (s.back, Side::Back, true)).collect()
            }
            InputSource::Adf => feeder_stack().into_iter().map(|s| (s.front, Side::Front, false)).collect(),
        };
        Ok(Box::new(MockJob {
            settings: settings.clone(),
            flatbed_pending: settings.source == InputSource::Flatbed,
            queue: queue.into_iter().rev().collect(), // pop() from the end
            index: 0,
            seed,
            timing: self.timing,
            flipped: self.flipped.clone(),
            busy: self.busy.clone(),
            finished: false,
        }))
    }

    /// Debug builds with `SCANNIX_FAKE_BUTTON=<seconds>`: the Scan button is pressed once every
    /// that many seconds (for trying button scanning without a scanner).
    async fn pressed_buttons(&self) -> Result<Option<Vec<String>>> {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let every = std::env::var("SCANNIX_FAKE_BUTTON").ok().and_then(|v| v.parse::<f32>().ok()).filter(|_| cfg!(debug_assertions));
        let Some(every) = every.filter(|s| *s >= 2.0) else { return Ok(None) };
        if self.busy.load(Ordering::SeqCst) {
            return Ok(Some(Vec::new()));
        }
        let t = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
        Ok(Some(if t > every * 0.5 && t % every < 0.6 { vec!["scan".to_string()] } else { Vec::new() }))
    }

    fn notify_stack_flipped(&self) {
        self.flipped.store(true, Ordering::SeqCst);
    }
}

fn rand_seed() -> u64 {
    // Same pages every run keeps screenshots and tests stable.
    0x5CA7_71C5
}

struct MockJob {
    settings: ScanSettings,
    flatbed_pending: bool,
    queue: Vec<(SideContent, Side, bool)>,
    index: u32,
    seed: u64,
    timing: Timing,
    flipped: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    finished: bool,
}

impl MockJob {
    fn finish(&mut self, completed: bool) {
        if !self.finished {
            self.finished = true;
            self.busy.store(false, Ordering::SeqCst);
            // A completed pass over a turned stack means the user takes it out again.
            if completed && self.settings.source == InputSource::Adf {
                self.flipped.store(false, Ordering::SeqCst);
            }
        }
    }
}

impl Drop for MockJob {
    fn drop(&mut self) {
        self.finish(false);
    }
}

#[async_trait]
impl ScanJob for MockJob {
    async fn next_page(&mut self, cancel: &CancellationToken, progress: ProgressFn<'_>) -> Result<Option<RawPage>> {
        let (content, side, upside_down) = if self.flatbed_pending {
            self.flatbed_pending = false;
            (None, Side::Front, false)
        } else if let Some((c, s, u)) = self.queue.pop() {
            (Some(c), s, u)
        } else {
            self.finish(true);
            return Ok(None);
        };

        let dpi = self.settings.dpi;
        let seed = self.seed.wrapping_add(self.index as u64 * 7919);
        let skew = {
            let mut r = render::Rng::new(seed);
            r.range(-1.6, 1.6)
        };
        let color = self.settings.color_mode;
        let paper = self.settings.paper;
        let area = self.settings.area;
        let render = tokio::task::spawn_blocking(move || {
            let mut img = match &content {
                None => render::render_flatbed(dpi, seed),
                Some(c) => render::render_sheet_side(c, dpi, seed, skew),
            };
            if content.is_none() {
                img = crop_to(img, dpi, paper, area);
            }
            if upside_down {
                img = img.rotate180();
            }
            to_color_mode(img, color)
        });

        // Simulated scan head travel, cancellable.
        let total = self.timing.page_duration(dpi);
        let steps = 24u32;
        for i in 0..steps {
            if cancel.is_cancelled() {
                self.finish(false);
                return Err(Error::Cancelled);
            }
            progress(i as f32 / steps as f32 * 0.95);
            if !total.is_zero() {
                tokio::time::sleep(total / steps).await;
            }
        }
        let image = render.await.map_err(|e| Error::Device(e.to_string()))?;
        if cancel.is_cancelled() {
            self.finish(false);
            return Err(Error::Cancelled);
        }
        progress(1.0);
        self.index += 1;
        if self.settings.source == InputSource::Flatbed {
            self.finish(true);
        }
        Ok(Some(RawPage { image, dpi, side }))
    }

    async fn cancel(&mut self) -> Result<()> {
        self.finish(false);
        Ok(())
    }
}

fn crop_to(img: DynamicImage, dpi: u32, paper: PaperSize, area: Option<ScanArea>) -> DynamicImage {
    let px = |mm: f32| render::mm_to_px(mm, dpi);
    let (x, y, w, h) = match (area, paper.size_mm()) {
        (Some(a), _) => (px(a.x_mm), px(a.y_mm), px(a.width_mm), px(a.height_mm)),
        (None, Some((w, h))) => (0, 0, px(w), px(h)),
        (None, None) => return img,
    };
    let w = w.min(img.width().saturating_sub(x)).max(1);
    let h = h.min(img.height().saturating_sub(y)).max(1);
    img.crop_imm(x, y, w, h)
}

fn to_color_mode(img: DynamicImage, mode: ColorMode) -> DynamicImage {
    match mode {
        ColorMode::Color => img,
        ColorMode::Grayscale => DynamicImage::ImageLuma8(img.to_luma8()),
        ColorMode::BlackWhite => {
            let g = img.to_luma8();
            DynamicImage::ImageLuma8(GrayImage::from_fn(g.width(), g.height(), |x, y| {
                image::Luma([if g.get_pixel(x, y).0[0] > 160 { 255 } else { 0 }])
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::blank;

    async fn scan_all(dev: &Arc<dyn ScannerDevice>, s: &ScanSettings) -> Vec<RawPage> {
        let mut job = dev.start_job(s).await.unwrap();
        let cancel = CancellationToken::new();
        let mut out = Vec::new();
        while let Some(p) = job.next_page(&cancel, &mut |_| {}).await.unwrap() {
            out.push(p);
        }
        out
    }

    fn adf(source: InputSource) -> ScanSettings {
        ScanSettings { source, dpi: 75, color_mode: ColorMode::Grayscale, ..Default::default() }
    }

    #[tokio::test]
    async fn discovery_lists_both_virtual_scanners() {
        let d = MockDiscovery::new(Timing::instant());
        let ids: Vec<_> = d.discover().await.unwrap().into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![DUO_ID, FEEDER_ID]);
        assert!(d.open(FEEDER_ID).await.unwrap().capabilities().await.unwrap().source(InputSource::AdfDuplex).is_none());
    }

    #[tokio::test]
    async fn flatbed_yields_one_a4_bed_page() {
        let dev = MockDiscovery::new(Timing::instant()).open(DUO_ID).await.unwrap();
        let pages = scan_all(&dev, &ScanSettings { dpi: 75, ..Default::default() }).await;
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].image.width(), render::mm_to_px(216.0, 75));
    }

    #[tokio::test]
    async fn hardware_duplex_yields_both_sides_with_the_expected_blanks() {
        let dev = MockDiscovery::new(Timing::instant()).open(DUO_ID).await.unwrap();
        let pages = scan_all(&dev, &adf(InputSource::AdfDuplex)).await;
        assert_eq!(pages.len(), 10);
        let blanks: Vec<bool> = pages.iter().map(|p| blank::score(&p.image, 0.5).is_blank).collect();
        // Sheet 2 back, separator front + back.
        assert_eq!(blanks, vec![false, false, false, true, true, true, false, false, false, false]);
        assert!(pages.iter().step_by(2).all(|p| p.side == Side::Front));
    }

    #[tokio::test]
    async fn simplex_feeder_flip_delivers_backs_reversed_then_resets() {
        let dev = MockDiscovery::new(Timing::instant()).open(FEEDER_ID).await.unwrap();
        let fronts = scan_all(&dev, &adf(InputSource::Adf)).await;
        assert_eq!(fronts.len(), 5);
        dev.notify_stack_flipped();
        let backs = scan_all(&dev, &adf(InputSource::Adf)).await;
        assert!(backs.iter().all(|p| p.side == Side::Back));
        // Last sheet first: Energy bill p4 … ; sheet 2 back (blank) is 4th, separator back 3rd.
        let blanks: Vec<bool> = backs.iter().map(|p| blank::score(&p.image, 0.5).is_blank).collect();
        assert_eq!(blanks, vec![false, false, true, true, false]);
        let again = scan_all(&dev, &adf(InputSource::Adf)).await;
        assert!(again.iter().all(|p| p.side == Side::Front));
    }

    #[tokio::test]
    async fn cancel_stops_the_job_and_frees_the_scanner() {
        let dev = MockDiscovery::new(Timing { secs_per_page_300dpi: 5.0 }).open(DUO_ID).await.unwrap();
        let mut job = dev.start_job(&adf(InputSource::AdfDuplex)).await.unwrap();
        assert!(matches!(dev.start_job(&adf(InputSource::Adf)).await, Err(Error::Busy)));
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            c2.cancel();
        });
        let r = job.next_page(&cancel, &mut |_| {}).await;
        assert!(matches!(r, Err(Error::Cancelled)));
        assert!(dev.start_job(&adf(InputSource::Adf)).await.is_ok());
    }

    #[tokio::test]
    async fn unsupported_resolution_is_refused() {
        let dev = MockDiscovery::new(Timing::instant()).open(DUO_ID).await.unwrap();
        let s = ScanSettings { dpi: 1200, ..Default::default() };
        assert!(matches!(dev.start_job(&s).await, Err(Error::Unsupported(_))));
    }
}
