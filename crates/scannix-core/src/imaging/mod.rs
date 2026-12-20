//! Deterministic image helpers (no models, no downloads).

pub mod blank;
pub mod clean;
pub mod restore;
#[cfg(feature = "ai")]
pub mod ai;
pub mod deskew;
pub mod detect;
pub mod edit;
pub mod ocr;

use image::{DynamicImage, imageops::FilterType};

/// Downscale so the longest side is at most `max_side` (never upscales).
pub fn fit_within(img: &DynamicImage, max_side: u32) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    if w.max(h) <= max_side {
        return img.clone();
    }
    img.resize(max_side, max_side, FilterType::Triangle)
}
