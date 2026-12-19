//! Blank page detection by luminance statistics.
//!
//! The page is reduced to a small greyscale image (which also averages away dust specks), the outer
//! margin is ignored (feeder shadows, paper edges), and pixels clearly darker than the paper are
//! counted as ink. A page is blank when the ink share stays under a threshold set by sensitivity.

use image::{DynamicImage, GrayImage, imageops::FilterType};

use crate::model::BlankScore;

/// Width the page is reduced to before measuring.
const PROBE_WIDTH: u32 = 256;
/// Share of each edge that is ignored.
const MARGIN: f32 = 0.05;
/// How much darker than the paper a pixel must be to count as ink (0–255).
const INK_DELTA: u8 = 38;

/// Largest ink share still called blank, for a sensitivity of 0.0–1.0.
pub fn max_ink_ratio(sensitivity: f32) -> f32 {
    0.0005 + sensitivity.clamp(0.0, 1.0) * 0.006
}

pub fn score(img: &DynamicImage, sensitivity: f32) -> BlankScore {
    let probe_h = ((img.height() as f32 / img.width().max(1) as f32) * PROBE_WIDTH as f32).round().clamp(1.0, (PROBE_WIDTH * crate::limits::MAX_ASPECT) as f32) as u32;
    let gray: GrayImage = img.resize_exact(PROBE_WIDTH, probe_h, FilterType::Triangle).to_luma8();
    let (w, h) = gray.dimensions();
    let (mx, my) = ((w as f32 * MARGIN) as u32, (h as f32 * MARGIN) as u32);

    let mut hist = [0u32; 256];
    let (mut sum, mut sum_sq, mut n) = (0f64, 0f64, 0u32);
    for y in my..h.saturating_sub(my) {
        for x in mx..w.saturating_sub(mx) {
            let v = gray.get_pixel(x, y).0[0];
            hist[v as usize] += 1;
            sum += v as f64;
            sum_sq += (v as f64) * (v as f64);
            n += 1;
        }
    }
    if n == 0 {
        return BlankScore { ink_ratio: 0.0, mean_luma: 0.0, luma_stddev: 0.0, is_blank: true };
    }

    // Paper colour = median luminance (robust against the ink itself).
    let mut acc = 0;
    let mut paper = 0u8;
    for (v, &c) in hist.iter().enumerate() {
        acc += c;
        if acc * 2 >= n {
            paper = v as u8;
            break;
        }
    }
    let cutoff = paper.saturating_sub(INK_DELTA) as usize;
    let ink: u32 = hist[..cutoff].iter().sum();

    let mean = sum / n as f64;
    let var = (sum_sq / n as f64 - mean * mean).max(0.0);
    let ink_ratio = ink as f32 / n as f32;
    BlankScore {
        ink_ratio,
        mean_luma: mean as f32,
        luma_stddev: var.sqrt() as f32,
        is_blank: ink_ratio <= max_ink_ratio(sensitivity),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn paper(w: u32, h: u32) -> RgbImage {
        // Off-white paper with deterministic sensor noise.
        RgbImage::from_fn(w, h, |x, y| {
            let n = ((x * 7919 + y * 104_729) % 13) as u8;
            Rgb([238 + n / 2, 236 + n / 2, 230 + n / 2])
        })
    }

    #[test]
    fn empty_paper_is_blank() {
        let s = score(&DynamicImage::ImageRgb8(paper(850, 1100)), 0.5);
        assert!(s.is_blank, "{s:?}");
    }

    #[test]
    fn paper_with_a_few_dust_specks_is_blank() {
        let mut img = paper(850, 1100);
        for (x, y) in [(200, 300), (600, 900), (420, 500)] {
            for dx in 0..3 {
                for dy in 0..3 {
                    img.put_pixel(x + dx, y + dy, Rgb([20, 20, 20]));
                }
            }
        }
        assert!(score(&DynamicImage::ImageRgb8(img), 0.5).is_blank);
    }

    #[test]
    fn a_page_with_text_lines_is_not_blank() {
        let mut img = paper(850, 1100);
        for line in 0..20 {
            let y0 = 150 + line * 40;
            for y in y0..y0 + 10 {
                for x in 100..700 {
                    img.put_pixel(x, y, Rgb([40, 40, 45]));
                }
            }
        }
        let s = score(&DynamicImage::ImageRgb8(img), 1.0);
        assert!(!s.is_blank, "{s:?}");
        assert!(s.ink_ratio > 0.05);
    }

    #[test]
    fn a_single_short_line_is_kept_at_low_sensitivity() {
        let mut img = paper(850, 1100);
        for y in 500..512 {
            for x in 200..500 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        assert!(!score(&DynamicImage::ImageRgb8(img), 0.0).is_blank);
    }

    #[test]
    fn dark_edge_shadow_in_the_margin_is_ignored() {
        let mut img = paper(850, 1100);
        for y in 0..1100 {
            for x in 0..30 {
                img.put_pixel(x, y, Rgb([60, 60, 60]));
            }
        }
        assert!(score(&DynamicImage::ImageRgb8(img), 0.5).is_blank);
    }
}
