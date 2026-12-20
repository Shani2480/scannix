//! Shared domain model. Every type here is plain data (serde), platform-neutral, and exported to
//! TypeScript through specta when the `specta` feature is on.
//!
//! Units: lengths in millimetres (`_mm`), resolutions in dots per inch, angles in degrees
//! (positive = counter-clockwise, as seen on screen).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type PageId = Uuid;
pub type GroupId = Uuid;
pub type PresetId = Uuid;

macro_rules! model {
    ($($item:item)*) => {
        $(
            #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
            #[cfg_attr(feature = "specta", derive(specta::Type))]
            #[serde(rename_all = "camelCase")]
            $item
        )*
    };
}

// ── Scanners ────────────────────────────────────────────────────────────────

model! {
    /// How the app talks to a scanner.
    #[derive(Copy, Eq, Hash)]
    pub enum Transport {
        /// Driverless network/USB scanning over HTTP(S) (AirScan / Mopria, also `ipp-usb`).
        Escl,
        /// Linux SANE (`libsane`), loaded at run time.
        Sane,
        /// Built-in virtual scanner for development and tests.
        Mock,
        /// Windows Image Acquisition (later).
        Wia,
        /// macOS Image Capture (later).
        Ica,
        /// Android host bridge (later).
        AndroidBridge,
    }

    /// Live readiness of a scanner.
    #[derive(Copy, Eq)]
    pub enum ScannerStatus {
        Idle,
        Processing,
        PaperJam,
        CoverOpen,
        FeederEmpty,
        Offline,
        Unknown,
    }

    /// A scanner the app can see, as listed in the scanner picker.
    pub struct ScannerInfo {
        /// Stable id, unique across transports, e.g. `mock:duplex` or `escl:uuid`.
        pub id: String,
        pub name: String,
        pub manufacturer: String,
        pub model: String,
        pub transport: Transport,
        /// Host/URL for network scanners, device name for SANE; `None` for the mock.
        pub address: Option<String>,
        pub status: ScannerStatus,
        /// Set when this is a second driver for a scanner already listed under that id
        /// (e.g. SANE and eSCL both seeing one USB scanner). Shown under "Other drivers".
        pub duplicate_of: Option<String>,
    }

    /// Where the paper is.
    #[derive(Copy, Eq, Hash)]
    pub enum InputSource {
        Flatbed,
        /// Automatic document feeder, one side.
        Adf,
        /// Automatic document feeder, both sides in one pass (hardware duplex).
        AdfDuplex,
    }

    #[derive(Copy, Eq, Hash)]
    pub enum ColorMode {
        Color,
        Grayscale,
        /// 1-bit black and white.
        BlackWhite,
    }

    /// What one input source of a scanner can do.
    pub struct SourceCapabilities {
        pub source: InputSource,
        /// Supported resolutions, ascending.
        pub resolutions: Vec<u32>,
        pub color_modes: Vec<ColorMode>,
        pub max_width_mm: f32,
        pub max_height_mm: f32,
    }

    /// Everything a scanner reports about itself, normalised across transports.
    pub struct ScannerCapabilities {
        pub sources: Vec<SourceCapabilities>,
    }

    /// A rectangle on the scan bed, measured from the top-left corner.
    #[derive(Copy)]
    pub struct ScanArea {
        pub x_mm: f32,
        pub y_mm: f32,
        pub width_mm: f32,
        pub height_mm: f32,
    }

    #[derive(Copy)]
    #[serde(tag = "kind")]
    pub enum PaperSize {
        /// Whole bed / whatever the feeder detects.
        Auto,
        A4,
        A5,
        Letter,
        /// 10 × 15 cm photo.
        Photo10x15,
        Custom {
            #[serde(rename = "widthMm")]
            width_mm: f32,
            #[serde(rename = "heightMm")]
            height_mm: f32,
        },
    }

    /// One scan request as sent to a device.
    pub struct ScanSettings {
        pub source: InputSource,
        pub dpi: u32,
        pub color_mode: ColorMode,
        pub paper: PaperSize,
        /// Explicit area; overrides `paper` when set (from a preview selection).
        pub area: Option<ScanArea>,
        /// Fast low-resolution framing scan; never added to a document group.
        pub preview: bool,
    }
}

impl Default for ScanSettings {
    fn default() -> Self {
        Self {
            source: InputSource::Flatbed,
            dpi: 300,
            color_mode: ColorMode::Color,
            paper: PaperSize::Auto,
            area: None,
            preview: false,
        }
    }
}

impl PaperSize {
    /// Size in millimetres, `None` for `Auto`.
    pub fn size_mm(&self) -> Option<(f32, f32)> {
        match *self {
            PaperSize::Auto => None,
            PaperSize::A4 => Some((210.0, 297.0)),
            PaperSize::A5 => Some((148.0, 210.0)),
            PaperSize::Letter => Some((215.9, 279.4)),
            PaperSize::Photo10x15 => Some((100.0, 150.0)),
            PaperSize::Custom { width_mm, height_mm } => Some((width_mm, height_mm)),
        }
    }
}

impl ScannerCapabilities {
    pub fn source(&self, source: InputSource) -> Option<&SourceCapabilities> {
        self.sources.iter().find(|s| s.source == source)
    }
}

// ── Batch behaviour ─────────────────────────────────────────────────────────

model! {
    /// Two-sided scanning.
    #[derive(Copy)]
    #[serde(tag = "kind")]
    pub enum DuplexMode {
        Off,
        /// The scanner turns the sheets itself (`InputSource::AdfDuplex`).
        Hardware,
        /// Two passes: fronts first, then the user flips the stack and the backs are scanned.
        Manual {
            /// Pass 2 arrives last-page-first (the usual case when the stack is turned over).
            #[serde(rename = "reverseEven")]
            reverse_even: bool,
            /// Pass 2 pages are upside down (stack flipped over its short edge).
            #[serde(rename = "rotateEven180")]
            rotate_even_180: bool,
        },
    }

    /// Blank page detection settings.
    #[derive(Copy)]
    pub struct BlankPolicy {
        /// Move blank pages to the recoverable "Skipped blanks" bin.
        pub skip_blanks: bool,
        /// 0.0 = only perfectly empty pages count as blank, 1.0 = faint pages count too.
        pub sensitivity: f32,
    }

    /// How incoming pages are distributed over document groups.
    #[derive(Copy)]
    #[serde(tag = "kind")]
    pub enum GroupingRule {
        /// Append to the selected group.
        ActiveGroup,
        /// Start a new group after every `n` kept pages.
        EveryNPages { n: u32 },
        /// A blank sheet between documents starts a new group and is dropped into the bin.
        BlankSeparator,
    }

    /// Where items split out of one flatbed scan go.
    #[derive(Copy, Eq)]
    pub enum SplitGrouping {
        SameGroup,
        ByKind,
    }

    /// Local AI / computer-vision switches. All off means the app does no analysis.
    #[derive(Copy)]
    pub struct AiOptions {
        pub enabled: bool,
        pub auto_straighten: bool,
        pub split_multiple: bool,
        pub auto_enhance: bool,
        pub split_grouping: SplitGrouping,
        /// Clean document pages from the feeder, and documents and receipts cut from the glass.
        #[serde(default)]
        pub clean_documents: bool,
        /// Revive the colour of photos cut from the glass.
        #[serde(default)]
        pub revive_photos: bool,
    }
}

impl Default for BlankPolicy {
    fn default() -> Self {
        Self { skip_blanks: false, sensitivity: 0.5 }
    }
}

impl Default for AiOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_straighten: true,
            split_multiple: false,
            auto_enhance: false,
            split_grouping: SplitGrouping::SameGroup,
            clean_documents: false,
            revive_photos: false,
        }
    }
}

// ── Pages, groups, sessions ─────────────────────────────────────────────────

model! {
    /// Which side of the sheet a page shows.
    #[derive(Copy, Eq)]
    pub enum Side {
        Front,
        Back,
    }

    /// What a page or detected item looks like.
    #[derive(Copy, Eq, Hash)]
    pub enum ItemKind {
        Document,
        Photo,
        Receipt,
        Card,
        Unknown,
    }

    #[derive(Copy)]
    pub struct Point {
        pub x: f32,
        pub y: f32,
    }

    /// A crop as fractions (0–1) of the straightened image, so it survives resizing.
    #[derive(Copy)]
    pub struct CropRect {
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
    }

    /// Non-destructive edits; the raw scan is never touched. Applied in this order: fine
    /// rotation, crop, tone, quarter turns.
    pub struct PageEdits {
        /// Quarter turns clockwise (0–3).
        pub quarter_turns: u8,
        /// Fine rotation applied to the raw scan (counter-clockwise positive, ±15°). Straightening
        /// a page tilted 2° counter-clockwise sets −2.
        pub deskew_deg: f32,
        /// Crop of the straightened image.
        pub crop: Option<CropRect>,
        /// −1…1, 0 = unchanged.
        pub brightness: f32,
        /// −1…1, 0 = unchanged.
        pub contrast: f32,
        /// 0.3…3, 1 = unchanged.
        pub gamma: f32,
        /// Lift the paper to white and drop the scanner's grey cast.
        #[serde(default)]
        pub whiten: bool,
        /// Revive a faded photo's colour, 0 (off) … 1.
        #[serde(default)]
        pub revive: f32,
        /// Clean a document page: flat white paper, crisp text, no shadows or show-through.
        #[serde(default)]
        pub clean_document: bool,
        /// Areas blacked out, painted over the pixels of everything shown and exported.
        #[serde(default)]
        pub redactions: Vec<Redaction>,
        /// Dust & scratch removal: how hard to look, 0 (off) … 1.
        #[serde(default)]
        pub restore: f32,
        /// Brush corrections to what dust & scratch removal fixes.
        #[serde(default)]
        pub restore_strokes: Vec<MaskStroke>,
        /// Use the AI models (when downloaded) to find cracks and fill what's found.
        #[serde(default)]
        pub restore_ai: bool,
    }

    /// A brush stroke on the page (straightened and cropped, before quarter turns).
    pub struct MaskStroke {
        /// x, y, x, y … as fractions of the page.
        pub points: Vec<f32>,
        /// As a fraction of the page's shorter side.
        pub radius: f32,
        /// Takes away from what gets fixed, instead of adding.
        pub erase: bool,
    }

    /// A blacked-out area, as fractions (0–1) of the straightened and cropped page before
    /// quarter turns (so turning the page keeps it in place).
    pub struct Redaction {
        pub id: Uuid,
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
        pub kind: RedactKind,
        /// What was found there (for suggestions); never exported.
        #[serde(default)]
        pub text: Option<String>,
    }

    /// Why an area is blacked out.
    #[derive(Copy, Eq, Hash)]
    pub enum RedactKind {
        Manual,
        /// Dutch citizen service number (BSN), checked with the 11-test.
        Bsn,
        /// Bank account number, checked with its mod-97 checksum.
        Iban,
        Email,
        Phone,
        BirthDate,
    }

    /// Where a page came from.
    #[serde(tag = "kind")]
    pub enum PageOrigin {
        Scan {
            #[serde(rename = "scannerId")]
            scanner_id: String,
        },
        Split { parent: PageId },
    }

    /// Blank detector measurements for one page.
    #[derive(Copy)]
    pub struct BlankScore {
        /// Share of the inner page area that holds marks (0–1).
        pub ink_ratio: f32,
        /// Mean luminance (0–255).
        pub mean_luma: f32,
        /// Luminance standard deviation.
        pub luma_stddev: f32,
        pub is_blank: bool,
    }

    /// One page in a session: a raw scan plus its edits.
    pub struct PageDocument {
        pub id: PageId,
        pub width_px: u32,
        pub height_px: u32,
        pub dpi: u32,
        pub color_mode: ColorMode,
        pub side: Side,
        pub scanned_at: DateTime<Utc>,
        pub origin: PageOrigin,
        pub edits: PageEdits,
        pub blank: Option<BlankScore>,
        pub kind: ItemKind,
        /// Text read by OCR (Tesseract), if it was run.
        #[serde(default)]
        pub ocr_text: Option<String>,
        /// The earlier page of the same scan this one looks identical to (a sheet fed twice).
        #[serde(default)]
        pub duplicate_of: Option<PageId>,
    }

    /// A named stack of pages that exports as one document.
    pub struct DocumentGroup {
        pub id: GroupId,
        pub name: String,
        pub pages: Vec<PageId>,
        pub collapsed: bool,
        /// Export settings for this group only.
        pub export_override: Option<ExportOptions>,
    }

    /// A detected item on a flatbed scan (multi-photo split).
    pub struct DetectedRegion {
        pub id: Uuid,
        /// Four corners in raw-image pixels, clockwise from top-left.
        pub corners: Vec<Point>,
        pub angle_deg: f32,
        pub kind: ItemKind,
        pub confidence: f32,
    }
}

impl Default for PageEdits {
    fn default() -> Self {
        Self { quarter_turns: 0, deskew_deg: 0.0, crop: None, brightness: 0.0, contrast: 0.0, gamma: 1.0, whiten: false, revive: 0.0, clean_document: false, redactions: Vec::new(), restore: 0.0, restore_strokes: Vec::new(), restore_ai: false }
    }
}

impl DocumentGroup {
    pub fn new(name: impl Into<String>) -> Self {
        Self { id: Uuid::new_v4(), name: name.into(), pages: Vec::new(), collapsed: false, export_override: None }
    }
}

// ── Export and presets ──────────────────────────────────────────────────────

model! {
    #[derive(Copy, Eq)]
    pub enum ExportFormat {
        Pdf,
        Png,
        Jpeg,
        Webp,
        Tiff,
    }

    #[derive(Copy, Eq)]
    pub enum ExportMode {
        /// One file (or folder of images) per group.
        PerGroup,
        /// All selected groups in one file.
        Merged,
        /// One file per page.
        PerPage,
    }

    #[derive(Copy, Eq)]
    pub enum PdfCompression {
        Jpeg,
        Lossless,
        /// 1-bit CCITT G4, black-and-white only.
        Ccitt,
    }

    pub struct PdfOptions {
        pub page_size: PaperSize,
        pub compression: PdfCompression,
        pub jpeg_quality: u8,
        pub ocr_text_layer: bool,
        pub bookmarks_per_group: bool,
    }

    pub struct ExportOptions {
        pub format: ExportFormat,
        pub mode: ExportMode,
        pub pdf: PdfOptions,
        /// JPEG quality, 1–100 (WebP is written lossless).
        pub quality: u8,
        /// e.g. `{group}_{YYYY-MM-DD}`.
        pub filename_template: String,
    }

    /// A named, one-click scan + AI + grouping + export setup.
    pub struct WorkflowPreset {
        pub id: PresetId,
        pub name: String,
        pub scan: ScanSettings,
        pub duplex: DuplexMode,
        pub blank: BlankPolicy,
        pub grouping: GroupingRule,
        pub ai: AiOptions,
        pub export: ExportOptions,
    }
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Pdf,
            mode: ExportMode::PerGroup,
            pdf: PdfOptions {
                page_size: PaperSize::Auto,
                compression: PdfCompression::Jpeg,
                jpeg_quality: 85,
                ocr_text_layer: false,
                bookmarks_per_group: true,
            },
            quality: 90,
            filename_template: "{group}_{YYYY-MM-DD}".into(),
        }
    }
}

impl WorkflowPreset {
    /// The presets a fresh install starts with.
    pub fn builtin() -> Vec<WorkflowPreset> {
        let base = |name: &str| WorkflowPreset {
            id: Uuid::new_v4(),
            name: name.into(),
            scan: ScanSettings::default(),
            duplex: DuplexMode::Off,
            blank: BlankPolicy::default(),
            grouping: GroupingRule::ActiveGroup,
            ai: AiOptions::default(),
            export: ExportOptions::default(),
        };
        let mut receipts = base("Tax receipts");
        receipts.scan.source = InputSource::Adf;
        receipts.scan.color_mode = ColorMode::Grayscale;
        receipts.blank.skip_blanks = true;
        receipts.grouping = GroupingRule::BlankSeparator;

        let mut photos = base("Archive photos");
        photos.scan.dpi = 600;
        photos.ai.split_multiple = true;
        photos.export.format = ExportFormat::Png;
        photos.export.mode = ExportMode::PerPage;
        photos.export.filename_template = "{group}_p{index}".into();

        let mut contracts = base("Duplex contracts");
        contracts.scan.source = InputSource::AdfDuplex;
        contracts.duplex = DuplexMode::Hardware;
        contracts.blank.skip_blanks = true;
        contracts.export.mode = ExportMode::Merged;

        vec![receipts, photos, contracts]
    }
}
