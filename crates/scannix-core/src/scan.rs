//! Scan orchestration: runs a device job, stores each page, checks for blanks, places pages into
//! groups, and reports progress. Manual duplex is two calls with a flip in between.

use std::sync::Arc;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::backend::{RawPage, ScannerDevice};
use crate::duplex::{InterleaveOptions, interleave};
use crate::grouping::{GroupingEngine, Placement};
use crate::imaging::blank;
use crate::model::*;
use crate::session::{Session, SessionStore};
use crate::{Error, Result};

/// Everything one press of "Scan" needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    pub scanner_id: String,
    pub settings: ScanSettings,
    pub duplex: DuplexMode,
    pub blank: BlankPolicy,
    pub grouping: GroupingRule,
    /// Straighten feeder pages and crop the background around them as they arrive.
    #[serde(default)]
    pub auto_straighten: bool,
}

/// Progress reported to the UI while scanning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", tag = "event")]
pub enum ScanEvent {
    /// A pass begins (manual duplex has two).
    PassStarted { pass: u32, passes: u32 },
    /// The scan head is on page `page` (1-based within the pass).
    PageProgress { page: u32, fraction: f32 },
    /// The session changed (a page arrived, a group was created).
    SessionChanged { session: Session },
    /// Manual duplex: fronts done; turn the stack over and continue.
    AwaitingFlip { fronts: u32 },
    Finished { kept: u32, skipped: u32 },
    Cancelled,
    Failed { message: String },
}

/// Fronts held between the two manual duplex passes.
#[derive(Debug, Clone)]
pub struct PendingDuplex {
    pub request: ScanRequest,
    pub fronts: Vec<PageDocument>,
}

pub enum ScanOutcome {
    Completed { kept: u32, skipped: u32 },
    AwaitingFlip(PendingDuplex),
}

/// Shared state a scan writes into.
#[derive(Clone)]
pub struct ScanContext {
    pub store: SessionStore,
    pub session: Arc<Mutex<Session>>,
}

pub type Emit = Arc<dyn Fn(ScanEvent) + Send + Sync>;

/// Start a scan. Returns after the job, or after pass 1 of a manual duplex scan.
pub async fn run_scan(
    ctx: &ScanContext,
    device: Arc<dyn ScannerDevice>,
    request: ScanRequest,
    cancel: CancellationToken,
    emit: Emit,
) -> Result<ScanOutcome> {
    let mut settings = request.settings.clone();
    let manual = matches!(request.duplex, DuplexMode::Manual { .. });
    if matches!(request.duplex, DuplexMode::Hardware) {
        settings.source = InputSource::AdfDuplex;
    }
    if manual && settings.source == InputSource::AdfDuplex {
        settings.source = InputSource::Adf;
    }
    let duplex_batch = settings.source == InputSource::AdfDuplex;

    emit(ScanEvent::PassStarted { pass: 1, passes: if manual { 2 } else { 1 } });

    if manual {
        let fronts = scan_pass(ctx, &device, &request, &settings, 0, &cancel, &emit, |_| None).await?;
        emit(ScanEvent::AwaitingFlip { fronts: fronts.len() as u32 });
        return Ok(ScanOutcome::AwaitingFlip(PendingDuplex { request, fronts }));
    }

    let mut engine = {
        let s = ctx.session.lock().await;
        GroupingEngine::new(request.grouping, request.blank, s.active_group_len(), duplex_batch)
    };
    let (mut kept, mut skipped) = (0u32, 0u32);
    scan_pass(ctx, &device, &request, &settings, 0, &cancel, &emit, |page| {
        let placement = engine.place(page.blank.is_some_and(|b| b.is_blank), page.side);
        if placement == Placement::SkipBlank { skipped += 1 } else { kept += 1 }
        Some(placement)
    })
    .await?;
    emit(ScanEvent::Finished { kept, skipped });
    Ok(ScanOutcome::Completed { kept, skipped })
}

/// Pass 2 of a manual duplex scan, after the user turned the stack over.
pub async fn continue_manual_duplex(
    ctx: &ScanContext,
    device: Arc<dyn ScannerDevice>,
    pending: PendingDuplex,
    cancel: CancellationToken,
    emit: Emit,
) -> Result<ScanOutcome> {
    let DuplexMode::Manual { reverse_even, rotate_even_180 } = pending.request.duplex else {
        return Err(Error::Invalid("not a manual duplex scan".into()));
    };
    device.notify_stack_flipped();
    let mut settings = pending.request.settings.clone();
    settings.source = InputSource::Adf;
    emit(ScanEvent::PassStarted { pass: 2, passes: 2 });
    let turns = if rotate_even_180 { 2 } else { 0 };
    let backs =
        scan_pass(ctx, &device, &pending.request, &settings, turns, &cancel, &emit, |_| None).await?;

    let pages = interleave(pending.fronts, backs, InterleaveOptions { reverse_even });
    let mut session = ctx.session.lock().await;
    let mut engine = GroupingEngine::new(pending.request.grouping, pending.request.blank, session.active_group_len(), true);
    let (mut kept, mut skipped) = (0u32, 0u32);
    for (i, mut page) in pages.into_iter().enumerate() {
        // Reading order alternates front/back even if a pass came up short.
        page.side = if i % 2 == 0 { Side::Front } else { Side::Back };
        let placement = engine.place(page.blank.is_some_and(|b| b.is_blank), page.side);
        if placement == Placement::SkipBlank { skipped += 1 } else { kept += 1 }
        session.add_page(page, placement);
    }
    ctx.store.save(&session)?;
    emit(ScanEvent::SessionChanged { session: session.clone() });
    drop(session);
    emit(ScanEvent::Finished { kept, skipped });
    Ok(ScanOutcome::Completed { kept, skipped })
}

/// Run one device job to the end. Each page is stored and measured, then handed to `place`:
/// A quick low-resolution look at the whole flatbed, for choosing an area. Not kept in the
/// session: written to `<sessions>/preview.jpg` (replaced by the next preview).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub width_px: u32,
    pub height_px: u32,
    /// The bed area the image covers, in mm (the selection is measured against this).
    pub width_mm: f32,
    pub height_mm: f32,
    /// Items found on the glass (photos, receipts, cards), corners in mm from the glass's
    /// top-left. Empty when there is one page or nothing on the glass.
    pub items: Vec<DetectedRegion>,
}

pub const PREVIEW_FILE: &str = "preview.jpg";

pub async fn preview(
    store: &SessionStore,
    device: Arc<dyn ScannerDevice>,
    base: &ScanSettings,
    cancel: CancellationToken,
    emit: Emit,
) -> Result<Preview> {
    let caps = device.capabilities().await?;
    let src = caps.source(InputSource::Flatbed).ok_or_else(|| Error::Unsupported("this scanner has no flatbed to preview".into()))?;
    // The lowest resolution of at least 75 dpi, ideally ≤ 100.
    let dpi = src.resolutions.iter().copied().filter(|d| *d >= 75).min().or(src.resolutions.first().copied()).unwrap_or(75);
    let color_mode = if src.color_modes.contains(&ColorMode::Color) { ColorMode::Color } else { base.color_mode };
    let settings = ScanSettings { source: InputSource::Flatbed, dpi, color_mode, paper: PaperSize::Auto, area: None, preview: true };
    let mut job = device.start_job(&settings).await?;
    let emit_p = emit.clone();
    let mut progress = move |f: f32| emit_p(ScanEvent::PageProgress { page: 1, fraction: f });
    let raw = match job.next_page(&cancel, &mut progress).await {
        Ok(Some(r)) => r,
        Ok(None) => return Err(Error::Device("the scanner sent no preview".into())),
        Err(e) => {
            let _ = job.cancel().await;
            emit(if matches!(e, Error::Cancelled) { ScanEvent::Cancelled } else { ScanEvent::Failed { message: e.to_string() } });
            return Err(e);
        }
    };
    let _ = job.cancel().await;
    let path = store.root().join(PREVIEW_FILE);
    let (w, h) = (raw.image.width(), raw.image.height());
    let dpi = raw.dpi as f32;
    let items = tokio::task::spawn_blocking(move || -> Result<Vec<DetectedRegion>> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let img = crate::imaging::fit_within(&raw.image, 1600);
        img.to_rgb8().save_with_format(&path, image::ImageFormat::Jpeg)?;
        let found = crate::imaging::detect::detect_items(&raw.image, raw.dpi);
        Ok(crate::imaging::detect::regions_to_mm(found, raw.dpi))
    })
    .await
    .map_err(|e| Error::Device(e.to_string()))??;
    Ok(Preview { width_px: w, height_px: h, width_mm: w as f32 / dpi * 25.4, height_mm: h as f32 / dpi * 25.4, items })
}

/// `Some(placement)` adds it to the session right away (live), `None` holds it and returns it.
#[allow(clippy::too_many_arguments)]
async fn scan_pass(
    ctx: &ScanContext,
    device: &Arc<dyn ScannerDevice>,
    request: &ScanRequest,
    settings: &ScanSettings,
    quarter_turns: u8,
    cancel: &CancellationToken,
    emit: &Emit,
    mut place: impl FnMut(&PageDocument) -> Option<Placement> + Send,
) -> Result<Vec<PageDocument>> {
    let session_id = ctx.session.lock().await.id;
    let mut job = device.start_job(settings).await?;
    let mut held = Vec::new();
    let mut n = 0u32;
    loop {
        if cancel.is_cancelled() {
            let _ = job.cancel().await;
            emit(ScanEvent::Cancelled);
            return Err(Error::Cancelled);
        }
        let page_no = n + 1;
        let emit_p = emit.clone();
        let mut progress = move |f: f32| emit_p(ScanEvent::PageProgress { page: page_no, fraction: f });
        let raw = match job.next_page(cancel, &mut progress).await {
            Ok(Some(raw)) => raw,
            Ok(None) => break,
            Err(Error::Cancelled) => {
                let _ = job.cancel().await;
                emit(ScanEvent::Cancelled);
                return Err(Error::Cancelled);
            }
            Err(e) => {
                let _ = job.cancel().await;
                emit(ScanEvent::Failed { message: e.to_string() });
                return Err(e);
            }
        };
        n += 1;
        // A real feeder batch never comes close; a scanner that keeps sending pages is stopped.
        if n as usize > crate::limits::MAX_PAGES_PER_JOB {
            let _ = job.cancel().await;
            let e = Error::Device(format!("the scanner kept sending pages; stopped after {}", crate::limits::MAX_PAGES_PER_JOB));
            emit(ScanEvent::Failed { message: e.to_string() });
            return Err(e);
        }
        let page = store_page(ctx, session_id, request, settings, raw, quarter_turns).await?;
        match place(&page) {
            Some(placement) => {
                let mut s = ctx.session.lock().await;
                s.add_page(page, placement);
                ctx.store.save(&s)?;
                emit(ScanEvent::SessionChanged { session: s.clone() });
            }
            None => held.push(page),
        }
    }
    Ok(held)
}

/// Write the raw scan and renditions, measure blankness, build the page record.
async fn store_page(
    ctx: &ScanContext,
    session_id: Uuid,
    request: &ScanRequest,
    settings: &ScanSettings,
    raw: RawPage,
    quarter_turns: u8,
) -> Result<PageDocument> {
    let id = Uuid::new_v4();
    let store = ctx.store.clone();
    let sensitivity = request.blank.sensitivity;
    let straighten = request.auto_straighten && settings.source != InputSource::Flatbed;
    let RawPage { image, dpi, side } = raw;
    let (w, h) = (image.width(), image.height());
    let (score, edits) = tokio::task::spawn_blocking(move || -> Result<(BlankScore, PageEdits)> {
        let score = blank::score(&image, sensitivity);
        let mut edits = PageEdits { quarter_turns, ..Default::default() };
        // Blank pages have nothing to line up; skip the work.
        if straighten
            && !score.is_blank
            && let Some((deskew, crop)) = crate::imaging::edit::auto_straighten(&image)
        {
            edits.deskew_deg = deskew;
            edits.crop = crop;
        }
        store.write_page_images(session_id, id, &image, &edits)?;
        Ok((score, edits))
    })
    .await
    .map_err(|e| Error::Device(e.to_string()))??;

    Ok(PageDocument {
        id,
        width_px: w,
        height_px: h,
        dpi,
        color_mode: settings.color_mode,
        side,
        scanned_at: Utc::now(),
        origin: PageOrigin::Scan { scanner_id: request.scanner_id.clone() },
        edits,
        blank: Some(score),
        kind: if settings.source == InputSource::Flatbed { ItemKind::Unknown } else { ItemKind::Document },
        ocr_text: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::ScannerDiscovery;
    use crate::backend::mock::{DUO_ID, FEEDER_ID, MockDiscovery, Timing};

    struct Fixture {
        _tmp: tempfile::TempDir,
        ctx: ScanContext,
        mock: MockDiscovery,
        events: Arc<std::sync::Mutex<Vec<ScanEvent>>>,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path());
        let session = store.open_latest_or_new().unwrap();
        Fixture {
            ctx: ScanContext { store, session: Arc::new(Mutex::new(session)) },
            _tmp: tmp,
            mock: MockDiscovery::new(Timing::instant()),
            events: Default::default(),
        }
    }

    impl Fixture {
        fn emit(&self) -> Emit {
            let ev = self.events.clone();
            Arc::new(move |e| ev.lock().unwrap().push(e))
        }
    }

    fn request(scanner: &str, source: InputSource, duplex: DuplexMode, grouping: GroupingRule, skip: bool) -> ScanRequest {
        ScanRequest {
            scanner_id: scanner.into(),
            settings: ScanSettings { source, dpi: 75, color_mode: ColorMode::Grayscale, ..Default::default() },
            duplex,
            blank: BlankPolicy { skip_blanks: skip, sensitivity: 0.5 },
            grouping,
            auto_straighten: false,
        }
    }

    /// Group sizes, then bin size.
    async fn shape(ctx: &ScanContext) -> (Vec<usize>, usize) {
        let s = ctx.session.lock().await;
        (s.groups.iter().map(|g| g.pages.len()).collect(), s.skipped_blanks.len())
    }

    #[tokio::test]
    async fn hardware_duplex_with_blank_separator_makes_two_documents() {
        let f = fixture();
        let dev = f.mock.open(DUO_ID).await.unwrap();
        let req = request(DUO_ID, InputSource::AdfDuplex, DuplexMode::Hardware, GroupingRule::BlankSeparator, true);
        let out = run_scan(&f.ctx, dev, req, CancellationToken::new(), f.emit()).await.unwrap();
        assert!(matches!(out, ScanOutcome::Completed { kept: 7, skipped: 3 }));
        // Rental agreement (3 pages) and Energy bill (4 pages); blank back + separator in the bin.
        assert_eq!(shape(&f.ctx).await, (vec![3, 4], 3));
        let ev = f.events.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(e, ScanEvent::PageProgress { .. })));
        assert!(matches!(ev.last(), Some(ScanEvent::Finished { kept: 7, skipped: 3 })));
    }

    #[tokio::test]
    async fn preview_covers_the_bed_and_leaves_the_session_alone() {
        let f = fixture();
        let dev = f.mock.open(DUO_ID).await.unwrap();
        let p = preview(&f.ctx.store, dev, &ScanSettings::default(), CancellationToken::new(), f.emit()).await.unwrap();
        // 75 dpi, whole 216 × 297 mm bed.
        assert!((p.width_mm - 216.0).abs() < 1.0 && (p.height_mm - 297.0).abs() < 1.0, "{p:?}");
        assert!(f.ctx.store.root().join(PREVIEW_FILE).exists());
        assert_eq!(shape(&f.ctx).await, (vec![0], 0));
    }

    #[tokio::test]
    async fn skip_blanks_without_separator_keeps_one_group() {
        let f = fixture();
        let dev = f.mock.open(DUO_ID).await.unwrap();
        let req = request(DUO_ID, InputSource::AdfDuplex, DuplexMode::Hardware, GroupingRule::ActiveGroup, true);
        run_scan(&f.ctx, dev, req, CancellationToken::new(), f.emit()).await.unwrap();
        assert_eq!(shape(&f.ctx).await, (vec![7], 3));
    }

    #[tokio::test]
    async fn every_two_pages_from_the_simplex_feeder() {
        let f = fixture();
        let dev = f.mock.open(FEEDER_ID).await.unwrap();
        let req = request(FEEDER_ID, InputSource::Adf, DuplexMode::Off, GroupingRule::EveryNPages { n: 2 }, true);
        run_scan(&f.ctx, dev, req, CancellationToken::new(), f.emit()).await.unwrap();
        // Fronts: R1, R3, (blank), E1, E3 → [R1 R3] [E1 E3].
        assert_eq!(shape(&f.ctx).await, (vec![2, 2], 1));
    }

    #[tokio::test]
    async fn feeder_pages_are_straightened_when_asked() {
        let f = fixture();
        let dev = f.mock.open(FEEDER_ID).await.unwrap();
        let mut req = request(FEEDER_ID, InputSource::Adf, DuplexMode::Off, GroupingRule::ActiveGroup, true);
        req.settings.dpi = 150;
        req.auto_straighten = true;
        run_scan(&f.ctx, dev, req, CancellationToken::new(), f.emit()).await.unwrap();
        let s = f.ctx.session.lock().await;
        let kept: Vec<_> = s.groups[0].pages.iter().map(|id| s.page(*id).unwrap().edits.clone()).collect();
        assert!(!kept.is_empty());
        // The mock feeder skews each sheet by up to ±1.6°.
        assert!(kept.iter().all(|e| e.deskew_deg.abs() <= 2.1), "{kept:?}");
        assert!(kept.iter().any(|e| e.deskew_deg.abs() >= 0.15), "{kept:?}");
    }

    #[tokio::test]
    async fn manual_duplex_interleaves_into_reading_order() {
        let f = fixture();
        let dev = f.mock.open(FEEDER_ID).await.unwrap();
        let duplex = DuplexMode::Manual { reverse_even: true, rotate_even_180: true };
        let req = request(FEEDER_ID, InputSource::Adf, duplex, GroupingRule::BlankSeparator, true);
        let out = run_scan(&f.ctx, dev.clone(), req, CancellationToken::new(), f.emit()).await.unwrap();
        let ScanOutcome::AwaitingFlip(pending) = out else { panic!("expected the flip prompt") };
        assert_eq!(pending.fronts.len(), 5);
        assert_eq!(shape(&f.ctx).await, (vec![0], 0), "nothing is placed before pass 2");

        continue_manual_duplex(&f.ctx, dev, pending, CancellationToken::new(), f.emit()).await.unwrap();
        assert_eq!(shape(&f.ctx).await, (vec![3, 4], 3));
        let s = f.ctx.session.lock().await;
        let sides: Vec<Side> = s.groups[1].pages.iter().map(|id| s.page(*id).unwrap().side).collect();
        assert_eq!(sides, vec![Side::Front, Side::Back, Side::Front, Side::Back]);
        let backs_turned = s.groups[1].pages.iter().filter(|id| s.page(**id).unwrap().edits.quarter_turns == 2).count();
        assert_eq!(backs_turned, 2, "upside-down backs are turned non-destructively");
    }

    #[tokio::test]
    async fn cancelling_keeps_pages_already_scanned() {
        let f = fixture();
        let dev = MockDiscovery::new(Timing { secs_per_page_300dpi: 3.0 }).open(DUO_ID).await.unwrap();
        let req = request(DUO_ID, InputSource::AdfDuplex, DuplexMode::Hardware, GroupingRule::ActiveGroup, false);
        let cancel = CancellationToken::new();
        let c2 = cancel.clone();
        let ev = f.events.clone();
        let emit: Emit = Arc::new(move |e| {
            if matches!(e, ScanEvent::SessionChanged { ref session } if session.pages.len() == 2) {
                c2.cancel();
            }
            ev.lock().unwrap().push(e);
        });
        let r = run_scan(&f.ctx, dev, req, cancel, emit).await;
        assert!(matches!(r, Err(Error::Cancelled)));
        assert_eq!(shape(&f.ctx).await, (vec![2], 0));
        assert!(f.events.lock().unwrap().iter().any(|e| matches!(e, ScanEvent::Cancelled)));
    }
}
