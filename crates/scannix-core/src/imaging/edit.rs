//! The non-destructive edit pipeline (raw scan → what the user sees and exports) and the
//! automatic clean-ups that fill in edits: straighten + crop, and cutting out detected items.

use image::{DynamicImage, Rgb, RgbImage, imageops};
use imageproc::geometric_transformations::{Border, Interpolation, rotate_about_center};

use super::deskew::{border_colour, estimate_skew};
use super::detect::region_frame;
use super::fit_within;
use crate::model::{CropRect, DetectedRegion, PageEdits};

/// Rotate counter-clockwise by `deg`, filling the uncovered corners with `fill`.
fn rotate_ccw(img: &RgbImage, deg: f32, fill: [u8; 3]) -> RgbImage {
    // imageproc turns clockwise for a positive angle on screen.
    rotate_about_center(img, (-deg).to_radians(), Interpolation::Bilinear, Border::Constant(Rgb(fill)))
}

fn crop_px(img: &RgbImage, c: &CropRect) -> RgbImage {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let x = (c.x.clamp(0.0, 1.0) * w) as u32;
    let y = (c.y.clamp(0.0, 1.0) * h) as u32;
    let cw = ((c.width.clamp(0.0, 1.0) * w) as u32).clamp(1, img.width() - x.min(img.width() - 1));
    let ch = ((c.height.clamp(0.0, 1.0) * h) as u32).clamp(1, img.height() - y.min(img.height() - 1));
    imageops::crop_imm(img, x, y, cw, ch).to_image()
}

/// Levels for "whiten": map the paper's brightness to white, per channel.
fn whiten_lut(img: &RgbImage) -> [[u8; 256]; 3] {
    let mut luts = [[0u8; 256]; 3];
    for (c, lut) in luts.iter_mut().enumerate() {
        let mut hist = [0u32; 256];
        for p in img.pixels() {
            hist[p.0[c] as usize] += 1;
        }
        let total: u32 = hist.iter().sum();
        // The paper is the bright majority: its level is the 75th percentile, clamped so a dark
        // photo isn't blown out.
        let mut acc = 0;
        let mut white = 255u8;
        for (v, &n) in hist.iter().enumerate() {
            acc += n;
            if acc as f32 >= total as f32 * 0.75 {
                white = v as u8;
                break;
            }
        }
        let white = (white as f32).clamp(150.0, 255.0) - 4.0;
        for (v, out) in lut.iter_mut().enumerate() {
            *out = ((v as f32 / white) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    luts
}

fn tone(img: &mut RgbImage, e: &PageEdits) {
    // A cleaned document already has white paper: "whiten" has nothing left to do.
    let whiten = e.whiten && !e.clean_document;
    let neutral = e.brightness.abs() < 1e-3 && e.contrast.abs() < 1e-3 && (e.gamma - 1.0).abs() < 1e-3;
    if neutral && !whiten {
        return;
    }
    let base = if whiten { whiten_lut(img) } else { [std::array::from_fn(|v| v as u8); 3] };
    let gamma = e.gamma.clamp(0.3, 3.0);
    let contrast = 1.0 + e.contrast.clamp(-1.0, 1.0);
    let bright = e.brightness.clamp(-1.0, 1.0) * 0.4;
    let mut luts = base;
    for lut in luts.iter_mut() {
        for v in lut.iter_mut() {
            let mut x = *v as f32 / 255.0;
            x = x.powf(1.0 / gamma);
            x = (x - 0.5) * contrast + 0.5 + bright;
            *v = (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    for p in img.pixels_mut() {
        for c in 0..3 {
            p.0[c] = luts[c][p.0[c] as usize];
        }
    }
}

/// The page as the user sees it: straightened, cropped, toned, turned.
pub fn apply_edits(raw: &DynamicImage, e: &PageEdits) -> DynamicImage {
    let mut img = raw.to_rgb8();
    if e.deskew_deg.abs() > 0.01 {
        img = rotate_ccw(&img, e.deskew_deg.clamp(-45.0, 45.0), border_colour(raw));
    }
    if let Some(c) = &e.crop {
        img = crop_px(&img, c);
    }
    if e.restore > 1e-3 || !e.restore_strokes.is_empty() {
        super::restore::restore(&mut img, e.restore, &e.restore_strokes, e.restore_ai);
    }
    if e.clean_document {
        super::clean::clean_document(&mut img);
    }
    if e.revive > 1e-3 {
        super::clean::revive(&mut img, e.revive);
    }
    tone(&mut img, e);
    // Last before turning, so nothing (tone, clean-up) can lift ink back out of a black box.
    crate::redact::paint(&mut img, &e.redactions);
    let out = DynamicImage::ImageRgb8(img);
    match e.quarter_turns % 4 {
        1 => out.rotate90(),
        2 => out.rotate180(),
        3 => out.rotate270(),
        _ => out,
    }
}

/// Where the paper is on a straightened scan, when the scanner's background shows around it.
pub fn find_paper(img: &RgbImage, bg: [u8; 3]) -> Option<CropRect> {
    let (w, h) = img.dimensions();
    let differs = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (0..3).any(|c| (p[c] as i32 - bg[c] as i32).abs() > 14)
    };
    let row_full = |y: u32| (0..w).step_by(2).filter(|&x| differs(x, y)).count() as f32 > w as f32 / 2.0 * 0.6;
    let col_full = |x: u32| (0..h).step_by(2).filter(|&y| differs(x, y)).count() as f32 > h as f32 / 2.0 * 0.6;
    let top = (0..h).find(|&y| row_full(y))?;
    let bottom = (0..h).rev().find(|&y| row_full(y))?;
    let left = (0..w).find(|&x| col_full(x))?;
    let right = (0..w).rev().find(|&x| col_full(x))?;
    if bottom <= top || right <= left {
        return None;
    }
    let (cw, ch) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
    // Nothing worth cutting off.
    if cw * ch > 0.985 * (w * h) as f32 {
        return None;
    }
    // Step in a little so no background sliver remains.
    let inset = 0.004;
    Some(CropRect {
        x: left as f32 / w as f32 + inset,
        y: top as f32 / h as f32 + inset,
        width: cw / w as f32 - 2.0 * inset,
        height: ch / h as f32 - 2.0 * inset,
    })
}

/// Straighten a document page and crop the background around it. Returns the edits to apply
/// (`deskew_deg`, `crop`); `None` when the page already looks straight and full.
pub fn auto_straighten(raw: &DynamicImage) -> Option<(f32, Option<CropRect>)> {
    let small = fit_within(raw, 1400);
    let tilt = estimate_skew(&small).filter(|t| t.abs() >= 0.15).unwrap_or(0.0);
    let bg = border_colour(&small);
    let mut work = small.to_rgb8();
    if tilt != 0.0 {
        work = rotate_ccw(&work, -tilt, bg);
    }
    let crop = find_paper(&work, bg);
    (tilt != 0.0 || crop.is_some()).then_some((-tilt, crop))
}

/// Cut a detected item out of the raw scan, straightened, as a new image.
pub fn extract_region(raw: &DynamicImage, r: &DetectedRegion) -> DynamicImage {
    let ((cx, cy), w, h) = region_frame(r);
    // An axis-aligned window around the item, big enough to hold it at any rotation.
    let half = (w * w + h * h).sqrt() / 2.0 + 2.0;
    let x0 = (cx - half).max(0.0) as u32;
    let y0 = (cy - half).max(0.0) as u32;
    let x1 = ((cx + half) as u32).min(raw.width());
    let y1 = ((cy + half) as u32).min(raw.height());
    let window = raw.crop_imm(x0, y0, x1 - x0, y1 - y0).to_rgb8();
    let bg = border_colour(raw);
    let straight = rotate_ccw(&window, -r.angle_deg, bg);
    let (lx, ly) = (cx - x0 as f32, cy - y0 as f32);
    // One pixel in from each edge so no lid colour shows.
    let (ow, oh) = ((w - 2.0).max(1.0), (h - 2.0).max(1.0));
    let sx = (lx - ow / 2.0).max(0.0) as u32;
    let sy = (ly - oh / 2.0).max(0.0) as u32;
    let cw = (ow as u32).min(straight.width() - sx);
    let ch = (oh as u32).min(straight.height() - sy);
    DynamicImage::ImageRgb8(imageops::crop_imm(&straight, sx, sy, cw, ch).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::render::{SideContent, flatbed_layout, render_flatbed, render_sheet_side};
    use crate::imaging::detect::detect_items;

    /// A page lying on a darker background with a margin around it, tilted like a feeder does.
    fn tilted_on_background(deg: f32) -> (DynamicImage, (f32, f32)) {
        let page = render_sheet_side(&SideContent::Text { title: "Energy bill".into(), page: 1 }, 150, 5, 0.0).to_rgb8();
        let m = 60;
        let mut canvas = RgbImage::from_pixel(page.width() + 2 * m, page.height() + 2 * m, Rgb([96, 98, 104]));
        imageops::overlay(&mut canvas, &page, m as i64, m as i64);
        let share = (page.width() as f32 / canvas.width() as f32, page.height() as f32 / canvas.height() as f32);
        (DynamicImage::ImageRgb8(rotate_ccw(&canvas, deg, [96, 98, 104])), share)
    }

    #[test]
    fn auto_straighten_undoes_the_tilt_and_crops_the_background() {
        let (raw, (sw, sh)) = tilted_on_background(5.0);
        let (deskew, crop) = auto_straighten(&raw).expect("tilted page");
        assert!((deskew + 5.0).abs() <= 0.5, "deskew {deskew}");
        let crop = crop.expect("the background around the page is cropped");
        assert!((crop.width - sw).abs() < 0.03 && (crop.height - sh).abs() < 0.03, "{crop:?} vs {sw}×{sh}");
        let out = apply_edits(&raw, &PageEdits { deskew_deg: deskew, crop: Some(crop), ..Default::default() });
        let again = estimate_skew(&out).unwrap();
        assert!(again.abs() <= 0.5, "after straightening: {again}");
    }

    #[test]
    fn feeder_skew_without_margin_is_straightened_without_a_crop() {
        let raw = render_sheet_side(&SideContent::Text { title: "Energy bill".into(), page: 1 }, 150, 5, -3.0);
        let (deskew, _) = auto_straighten(&raw).expect("tilted page");
        assert!((deskew - 3.0).abs() <= 0.5, "deskew {deskew}");
    }

    #[test]
    fn a_straight_full_page_needs_nothing() {
        let raw = render_sheet_side(&SideContent::Text { title: "Letter".into(), page: 1 }, 150, 2, 0.0);
        assert!(auto_straighten(&raw).is_none());
    }

    #[test]
    fn tone_and_turns_keep_sizes_sensible() {
        let raw = DynamicImage::ImageRgb8(RgbImage::from_pixel(40, 20, Rgb([200, 200, 200])));
        let e = PageEdits { quarter_turns: 1, whiten: true, contrast: 0.2, ..Default::default() };
        let out = apply_edits(&raw, &e).to_rgb8();
        assert_eq!(out.dimensions(), (20, 40));
        assert!(out.get_pixel(0, 0).0[0] > 240, "paper is lifted to white");
    }

    #[test]
    fn cut_out_items_match_their_real_size() {
        let dpi = 100;
        let raw = render_flatbed(dpi, 11);
        let px = |mm: f32| mm * dpi as f32 / 25.4;
        for r in detect_items(&raw, dpi) {
            let img = extract_region(&raw, &r);
            let truth = flatbed_layout().into_iter().find(|t| t.kind == r.kind).unwrap();
            let (long, short) = (img.width().max(img.height()) as f32, img.width().min(img.height()) as f32);
            let any = flatbed_layout().iter().any(|t| {
                (long - px(t.size_mm.0.max(t.size_mm.1))).abs() < px(4.0) && (short - px(t.size_mm.0.min(t.size_mm.1))).abs() < px(4.0)
            });
            assert!(any, "cut-out {long}×{short} px matches no item (e.g. {truth:?})");
        }
    }
}
