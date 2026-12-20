//! Classic (no model) clean-ups: reviving faded photo colour, cleaning document pages, and
//! telling whether two pages are the same sheet scanned twice.

use image::{GrayImage, Luma, RgbImage, imageops};
use imageproc::filter::gaussian_blur_f32;
use imageproc::morphology::grayscale_dilate;
use imageproc::morphology::Mask;

/// Bring back a faded print: stretch each channel between its darkest and brightest real values
/// (this takes away the red/orange cast that fading leaves), then lift the saturation.
/// `strength` 0…1 blends from the original to the full correction.
pub fn revive(img: &mut RgbImage, strength: f32) {
    let s = strength.clamp(0.0, 1.0);
    if s < 1e-3 || img.width() == 0 || img.height() == 0 {
        return;
    }
    // Levels from a small copy: fast, and a few hot pixels don't count.
    let small = imageops::thumbnail(img, 256.min(img.width()), 256.min(img.height()));
    let mut lo = [0f32; 3];
    let mut hi = [255f32; 3];
    for c in 0..3 {
        let mut hist = [0u32; 256];
        for p in small.pixels() {
            hist[p.0[c] as usize] += 1;
        }
        let total = small.width() * small.height();
        lo[c] = percentile(&hist, total, 0.005);
        hi[c] = percentile(&hist, total, 0.995);
        // A channel with almost no range (a near-flat image) is left alone.
        if hi[c] - lo[c] < 24.0 {
            lo[c] = 0.0;
            hi[c] = 255.0;
        }
    }
    let luts: [[u8; 256]; 3] = std::array::from_fn(|c| {
        std::array::from_fn(|v| {
            let x = ((v as f32 - lo[c]) / (hi[c] - lo[c])).clamp(0.0, 1.0) * 255.0;
            (v as f32 + (x - v as f32) * s).round().clamp(0.0, 255.0) as u8
        })
    });
    let sat = 1.0 + 0.35 * s;
    for p in img.pixels_mut() {
        let [r, g, b] = [luts[0][p.0[0] as usize] as f32, luts[1][p.0[1] as usize] as f32, luts[2][p.0[2] as usize] as f32];
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        p.0 = [r, g, b].map(|v| (y + (v - y) * sat).round().clamp(0.0, 255.0) as u8);
    }
}

fn percentile(hist: &[u32; 256], total: u32, q: f32) -> f32 {
    let target = (total as f32 * q).max(1.0);
    let mut acc = 0u32;
    for (v, &n) in hist.iter().enumerate() {
        acc += n;
        if acc as f32 >= target {
            return v as f32;
        }
    }
    255.0
}

/// Clean a document page: find the paper's own brightness everywhere (text filled in, then
/// smoothed), divide the page by it so shadows, stains and uneven light become flat white, then
/// push faint show-through to white and darken the text. Colour (stamps, logos) is kept.
pub fn clean_document(img: &mut RgbImage) {
    let (w, h) = (img.width(), img.height());
    if w < 8 || h < 8 {
        return;
    }
    // The background at low resolution: about 2 px per mm on an A4 page.
    let scale = (480.0 / w.max(h) as f32).min(1.0);
    let (sw, sh) = (((w as f32 * scale).round() as u32).max(4), ((h as f32 * scale).round() as u32).max(4));
    let small = imageops::resize(img, sw, sh, imageops::FilterType::Triangle);
    // Text strokes are a few small pixels wide; a 7×7 max fills them with the paper around them.
    let mask = Mask::square(3);
    let bg: [GrayImage; 3] = std::array::from_fn(|c| {
        let ch = GrayImage::from_fn(sw, sh, |x, y| Luma([small.get_pixel(x, y).0[c]]));
        let filled = grayscale_dilate(&ch, &mask);
        let smooth = gaussian_blur_f32(&filled, 3.0);
        imageops::resize(&smooth, w, h, imageops::FilterType::Triangle)
    });
    // After dividing: ≥ 0.88 of the paper is paper (white), ≤ 0.3 is ink (black); a soft curve
    // in between keeps anti-aliased edges smooth.
    let curve: [u8; 256] = std::array::from_fn(|v| {
        let x = v as f32 / 255.0;
        let t = ((x - 0.3) / (0.88 - 0.3)).clamp(0.0, 1.0);
        (t.powf(1.35) * 255.0).round() as u8
    });
    for (x, y, p) in img.enumerate_pixels_mut() {
        for (c, plane) in bg.iter().enumerate() {
            let paper = (plane.get_pixel(x, y).0[0] as f32).max(24.0);
            let ratio = (p.0[c] as f32 / paper).min(1.0);
            p.0[c] = curve[(ratio * 255.0).round() as usize];
        }
    }
}

/// A grey picture of a page for comparing pages: about 1 px per mm, straightened and cropped
/// as the page will be shown, softened so a little feeder shift doesn't count.
#[derive(Debug, Clone)]
pub struct Fingerprint(GrayImage);

const PRINT_WIDTH: u32 = 200;

pub fn fingerprint(img: &image::DynamicImage, edits: &crate::model::PageEdits) -> Fingerprint {
    // Only the geometry: the same sheet must line up however it was toned.
    let geometry = crate::model::PageEdits { deskew_deg: edits.deskew_deg, crop: edits.crop, ..Default::default() };
    let small = super::edit::apply_edits(&super::fit_within(img, 640), &geometry).to_luma8();
    let h = ((small.height() as f32 * PRINT_WIDTH as f32 / small.width().max(1) as f32).round() as u32).max(1);
    let g = imageops::resize(&small, PRINT_WIDTH, h, imageops::FilterType::Triangle);
    Fingerprint(gaussian_blur_f32(&g, 1.2))
}

/// The same sheet scanned twice: every part of the two pages matches closely, allowing a shift
/// of up to 2 px. Strict on purpose: two copies of one form with different handwriting differ in
/// one area, and that area alone keeps them apart.
pub fn same_page(a: &Fingerprint, b: &Fingerprint) -> bool {
    let (a, b) = (&a.0, &b.0);
    if a.width() != b.width() || a.height().abs_diff(b.height()) > 4 {
        return false;
    }
    let (w, h) = (a.width() as i32, a.height().min(b.height()) as i32);
    // Brightness can differ a little between passes: compare after removing the mean.
    let mean = |g: &GrayImage| g.pixels().map(|p| p.0[0] as f32).sum::<f32>() / (g.width() * g.height()) as f32;
    let off = (mean(a) - mean(b)).round() as i32;
    let at = |g: &GrayImage, x: i32, y: i32| g.get_pixel(x as u32, y as u32).0[0] as i32;
    const M: i32 = 3;
    // Cheap first look on a sparse grid without shifting: clearly different pages stop here.
    let mut sum = 0i64;
    let mut n = 0i64;
    for y in (M..h - M).step_by(4) {
        for x in (M..w - M).step_by(4) {
            sum += (at(a, x, y) - at(b, x, y) - off).abs() as i64;
            n += 1;
        }
    }
    if n == 0 || sum as f32 / n as f32 > 14.0 {
        return false;
    }
    for dy in -2..=2 {
        for dx in -2..=2 {
            let mut hist = [0u32; 256];
            let mut count = 0u32;
            for y in M..h - M {
                for x in M..w - M {
                    let d = (at(a, x, y) - at(b, x + dx, y + dy) - off).unsigned_abs().min(255);
                    hist[d as usize] += 1;
                    count += 1;
                }
            }
            if percentile(&hist, count, 0.5) < 3.0 && percentile(&hist, count, 0.99) < 16.0 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, Rgb};

    fn page(text_rows: &[u32], shadow: bool) -> RgbImage {
        RgbImage::from_fn(600, 800, |x, y| {
            let paper = if shadow { 235.0 - (x as f32 / 600.0) * 90.0 } else { 235.0 };
            let ink = text_rows.iter().any(|r| y >= *r && y < r + 6 && (x / 9) % 3 != 0 && x > 60 && x < 540);
            let v = if ink { paper * 0.25 } else { paper } as u8;
            Rgb([v, v, (v as f32 * 0.93) as u8])
        })
    }

    #[test]
    fn clean_flattens_a_shadow_and_keeps_the_text() {
        let mut img = page(&[100, 200, 300, 400], true);
        clean_document(&mut img);
        // Paper on the bright side and in the shadow both end up white.
        let left = img.get_pixel(30, 600).0;
        let right = img.get_pixel(580, 600).0;
        assert!(left.iter().all(|v| *v >= 245), "{left:?}");
        assert!(right.iter().all(|v| *v >= 245), "{right:?}");
        // Text in the shadow is still dark.
        let ink = img.get_pixel(500, 402).0;
        assert!(ink[0] < 90, "{ink:?}");
    }

    #[test]
    fn revive_takes_away_a_red_cast() {
        // A faded print: everything pushed towards orange and low contrast.
        let mut img = RgbImage::from_fn(200, 200, |x, y| {
            let t = (x + y) as f32 / 400.0;
            Rgb([(150.0 + t * 80.0) as u8, (110.0 + t * 70.0) as u8, (90.0 + t * 60.0) as u8])
        });
        let before = img.get_pixel(100, 100).0;
        revive(&mut img, 1.0);
        let after = img.get_pixel(100, 100).0;
        let cast = |p: [u8; 3]| p[0] as i32 - p[2] as i32;
        assert!(cast(after) < cast(before) / 2, "{before:?} -> {after:?}");
        // And the full range is used again.
        assert!(img.get_pixel(0, 0).0[0] < 20 && img.get_pixel(199, 199).0[0] > 235);
        // Strength 0 changes nothing.
        let mut same = RgbImage::from_pixel(10, 10, Rgb([150, 110, 90]));
        revive(&mut same, 0.0);
        assert_eq!(same.get_pixel(0, 0).0, [150, 110, 90]);
    }

    #[test]
    fn the_same_sheet_twice_matches_and_a_filled_in_copy_does_not() {
        let a = page(&[100, 200, 300, 400], false);
        // The same sheet, two pixels lower and a bit brighter, as a second pass through a feeder.
        let b = RgbImage::from_fn(600, 800, |x, y| {
            let p = a.get_pixel(x, y.saturating_sub(2)).0;
            Rgb(p.map(|v| v.saturating_add(6)))
        });
        // The same form with an extra line filled in.
        let c = page(&[100, 200, 300, 400, 560], false);
        let e = crate::model::PageEdits::default();
        let fa = fingerprint(&DynamicImage::ImageRgb8(a), &e);
        assert!(same_page(&fa, &fingerprint(&DynamicImage::ImageRgb8(b), &e)));
        assert!(!same_page(&fa, &fingerprint(&DynamicImage::ImageRgb8(c), &e)));
    }

    #[test]
    fn different_pages_of_text_are_not_duplicates() {
        use crate::backend::mock::render::{SideContent, render_sheet_side};
        let e = crate::model::PageEdits::default();
        let page = |n: u32, skew: f32| render_sheet_side(&SideContent::Text { title: "Annual report".into(), page: n }, 150, 1, skew);
        let p1 = fingerprint(&page(1, 0.0), &e);
        for n in 2..6 {
            assert!(!same_page(&p1, &fingerprint(&page(n, 0.0), &e)), "page {n}");
        }
        // The same sheet fed twice with a slightly different tilt, straightened as on arrival.
        let again = page(1, 0.6);
        let (deskew, crop) = crate::imaging::edit::auto_straighten(&again).unwrap_or((0.0, None));
        let e2 = crate::model::PageEdits { deskew_deg: deskew, crop, ..Default::default() };
        let (d1, c1) = crate::imaging::edit::auto_straighten(&page(1, 0.0)).unwrap_or((0.0, None));
        let e1 = crate::model::PageEdits { deskew_deg: d1, crop: c1, ..Default::default() };
        assert!(same_page(&fingerprint(&page(1, 0.0), &e1), &fingerprint(&again, &e2)));
    }
}
