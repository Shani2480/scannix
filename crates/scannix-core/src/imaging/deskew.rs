//! Skew estimation for document pages: the angle at which text lines (and the page's own edges)
//! line up best, found with a projection profile over the dark pixels.

use image::{DynamicImage, GenericImageView};

use super::fit_within;

/// Largest tilt looked for, in degrees.
pub const MAX_SKEW_DEG: f32 = 15.0;

/// Work size: long side in pixels. Text lines stay several pixels tall at this size.
const WORK_SIDE: u32 = 1400;

/// Counter-clockwise tilt of the page content in degrees, or `None` when there is too little
/// text or structure to tell (photos, blank pages).
pub fn estimate_skew(img: &DynamicImage) -> Option<f32> {
    let small = fit_within(img, WORK_SIDE).to_luma8();
    let (w, h) = small.dimensions();
    if w < 64 || h < 64 {
        return None;
    }
    // Paper brightness = 90th percentile; ink = clearly darker than paper.
    let mut hist = [0u32; 256];
    for p in small.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total = (w * h) as u64;
    let paper = percentile(&hist, total, 0.90) as f32;
    let cut = (paper * 0.62) as u8;
    // Ignore a 2 % margin: scanner edges and shadows are not text.
    let (mx, my) = (w / 50, h / 50);
    let mut pts: Vec<(f32, f32)> = Vec::new();
    for y in my..h - my {
        for x in mx..w - mx {
            if small.get_pixel(x, y).0[0] < cut {
                pts.push((x as f32 - w as f32 / 2.0, y as f32 - h as f32 / 2.0));
            }
        }
    }
    if pts.len() < 400 || pts.len() as u64 > total / 2 {
        return None;
    }
    // Keep it quick on dense pages.
    if pts.len() > 120_000 {
        let step = pts.len() / 120_000 + 1;
        pts = pts.into_iter().step_by(step).collect();
    }
    let diag = ((w * w + h * h) as f32).sqrt();
    let bins = diag.ceil() as usize + 2;
    let mut counts = vec![0u32; bins];
    let mut score = |deg: f32| -> f64 {
        let (s, c) = deg.to_radians().sin_cos();
        counts.iter_mut().for_each(|v| *v = 0);
        for &(x, y) in &pts {
            // A line tilted counter-clockwise by `deg` has constant y·cos + x·sin.
            let v = y * c + x * s + diag / 2.0;
            counts[(v as usize).min(bins - 1)] += 1;
        }
        counts.iter().map(|&n| (n as f64) * (n as f64)).sum()
    };
    let mut best = (0.0f32, f64::MIN);
    let mut scores = Vec::new();
    let mut a = -MAX_SKEW_DEG;
    while a <= MAX_SKEW_DEG + 1e-3 {
        let sc = score(a);
        scores.push(sc);
        if sc > best.1 {
            best = (a, sc);
        }
        a += 0.5;
    }
    let mean = scores.iter().sum::<f64>() / scores.len() as f64;
    // No clear winner: nothing line-like on the page.
    if best.1 < mean * 1.08 {
        return None;
    }
    let centre = best.0;
    let mut a = centre - 0.6;
    while a <= centre + 0.6 {
        let sc = score(a);
        if sc > best.1 {
            best = (a, sc);
        }
        a += 0.05;
    }
    Some((best.0 * 100.0).round() / 100.0)
}

fn percentile(hist: &[u32; 256], total: u64, q: f64) -> u8 {
    let target = (total as f64 * q) as u64;
    let mut acc = 0u64;
    for (v, &n) in hist.iter().enumerate() {
        acc += n as u64;
        if acc >= target {
            return v as u8;
        }
    }
    255
}

/// Median colour of a thin frame along the image border (the scanner lid or feeder background).
pub fn border_colour(img: &DynamicImage) -> [u8; 3] {
    let small = fit_within(img, 400).to_rgb8();
    let (w, h) = small.dimensions();
    let t = (w.min(h) / 50).max(1);
    let mut ch: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (x, y, p) in small.enumerate_pixels() {
        if x < t || y < t || x >= w - t || y >= h - t {
            for (c, v) in ch.iter_mut().zip(p.0) {
                c.push(v);
            }
        }
    }
    let mut out = [255u8; 3];
    for c in 0..3 {
        ch[c].sort_unstable();
        out[c] = ch[c].get(ch[c].len() / 2).copied().unwrap_or(255);
    }
    out
}

/// Whether the image is mostly grey (documents, receipts) rather than colourful (photos).
pub fn mean_saturation(img: &DynamicImage) -> f32 {
    let small = fit_within(img, 200);
    let (w, h) = small.dimensions();
    let mut sum = 0.0;
    for (_, _, p) in small.pixels() {
        let [r, g, b, _] = p.0;
        let (mx, mn) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
        sum += if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
    }
    sum / (w * h).max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::render::{SideContent, render_sheet_side};

    #[test]
    fn finds_feeder_skew_within_half_a_degree() {
        let page = SideContent::Text { title: "Rental agreement".into(), page: 2 };
        for skew in [-11.0f32, -4.2, -0.8, 0.0, 1.6, 6.5, 13.0] {
            let img = render_sheet_side(&page, 150, 7, skew);
            let got = estimate_skew(&img).expect("a text page has lines");
            assert!((got - skew).abs() <= 0.5, "skew {skew}: estimated {got}");
        }
    }

    #[test]
    fn blank_pages_have_no_skew() {
        let img = render_sheet_side(&SideContent::Blank, 150, 3, 2.0);
        assert_eq!(estimate_skew(&img), None);
    }
}
