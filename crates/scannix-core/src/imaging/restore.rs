//! Dust and scratch removal for old photos, without AI.
//!
//! Finding: a speck or scratch is a small or thin spot much lighter or darker than what lies
//! around it. The image is compared with a median-filtered copy (which removes such spots and
//! keeps edges); differences above a threshold that rises with the local texture are candidates.
//! Connected candidates are kept when they are small (dust) or long and thin (scratches), so
//! eyes, letters and other real detail stay. The user can add to or take away from the result
//! with a brush.
//!
//! Filling: masked pixels are filled from their surroundings with a push-pull pyramid (averages
//! of the known pixels at coarser and coarser scales, then back down), which is smooth, fast and
//! leaves no seams for spots of this size.

use image::{GrayImage, Luma, RgbImage};
use imageproc::filter::median_filter;
use imageproc::region_labelling::{Connectivity, connected_components};

use crate::model::MaskStroke;

/// The spots to fill (255) for `strength` 0 (only obvious ones) … 1 (fainter ones too), plus
/// the user's brush strokes (fractions of the image; erase strokes win).
pub fn find_mask(img: &RgbImage, strength: f32, strokes: &[MaskStroke], ai: bool) -> GrayImage {
    let (w, h) = img.dimensions();
    let mut mask = if strength <= 1e-3 {
        GrayImage::new(w, h)
    } else if w.max(h) > VIEW_SIZE + VIEW_SIZE / 8 {
        // Look at view size, so an export finds what the preview showed; then scale up.
        let k = VIEW_SIZE as f32 / w.max(h) as f32;
        let small = image::imageops::resize(img, ((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1), image::imageops::FilterType::Triangle);
        let m = auto_mask(&small, strength.clamp(0.0, 1.0));
        let big = image::imageops::resize(&m, w, h, image::imageops::FilterType::Triangle);
        GrayImage::from_fn(w, h, |x, y| Luma([if big.get_pixel(x, y).0[0] > 40 { 255 } else { 0 }]))
    } else {
        auto_mask(img, strength.clamp(0.0, 1.0))
    };
    // With the AI models: cracks and scratches the detector sees, on top of the specks.
    if ai && strength > 1e-3
        && let Some(found) = ai_detect(img, strength)
    {
        for (m, f) in mask.pixels_mut().zip(found.pixels()) {
            m.0[0] = m.0[0].max(f.0[0]);
        }
    }
    // Bounded, whatever a session file says: the newest strokes count.
    let strokes = &strokes[strokes.len().saturating_sub(MAX_STROKES)..];
    for s in strokes.iter().filter(|s| !s.erase) {
        paint_stroke(&mut mask, s, 255);
    }
    for s in strokes.iter().filter(|s| s.erase) {
        paint_stroke(&mut mask, s, 0);
    }
    mask
}

/// The size the app shows pages at (`render_view`).
const VIEW_SIZE: u32 = crate::session::VIEW_MAX_SIDE;
const MAX_STROKES: usize = 500;
const MAX_POINTS: usize = 4000;

#[cfg(feature = "ai")]
fn ai_detect(img: &RgbImage, strength: f32) -> Option<GrayImage> {
    super::ai::detect(img, strength)
}
#[cfg(not(feature = "ai"))]
fn ai_detect(_: &RgbImage, _: f32) -> Option<GrayImage> {
    None
}
#[cfg(feature = "ai")]
fn ai_fill(img: &mut RgbImage, mask: &GrayImage) -> bool {
    super::ai::fill(img, mask)
}
#[cfg(not(feature = "ai"))]
fn ai_fill(_: &mut RgbImage, _: &GrayImage) -> bool {
    false
}

fn luma(img: &RgbImage) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        Luma([((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8])
    })
}

fn auto_mask(img: &RgbImage, strength: f32) -> GrayImage {
    let (w, h) = img.dimensions();
    let l = luma(img);
    // Spots up to ~0.4 % of the short side are found at this scale (≥ 3 px radius).
    let r = ((w.min(h) as f32 * 0.004).round() as u32).clamp(3, 8);
    let med = median_filter(&l, r, r);
    let diff = GrayImage::from_fn(w, h, |x, y| Luma([(l.get_pixel(x, y).0[0] as i16 - med.get_pixel(x, y).0[0] as i16).unsigned_abs().min(255) as u8]));
    // How busy each neighbourhood is: in fine texture (hair, grass, fabric) only strong spots count.
    let busy = imageproc::filter::box_filter(&diff, r * 3, r * 3);
    let base = 46.0 - 30.0 * strength;
    let cand = GrayImage::from_fn(w, h, |x, y| {
        let t = base + 1.6 * busy.get_pixel(x, y).0[0] as f32;
        Luma([if diff.get_pixel(x, y).0[0] as f32 > t { 255 } else { 0 }])
    });

    // Keep small blobs (dust) and long thin ones (scratches and hairs).
    let labels = connected_components(&cand, Connectivity::Eight, Luma([0u8]));
    let n = labels.pixels().map(|p| p.0[0]).max().unwrap_or(0) as usize;
    #[derive(Clone, Copy)]
    struct B {
        area: u32,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
    }
    let mut boxes = vec![B { area: 0, x0: u32::MAX, y0: u32::MAX, x1: 0, y1: 0 }; n + 1];
    for (x, y, p) in labels.enumerate_pixels() {
        let b = &mut boxes[p.0[0] as usize];
        b.area += 1;
        b.x0 = b.x0.min(x);
        b.y0 = b.y0.min(y);
        b.x1 = b.x1.max(x);
        b.y1 = b.y1.max(y);
    }
    let short = w.min(h) as f32;
    let max_dust = (short * 0.012).powi(2).max(9.0) as u32;
    let keep: Vec<bool> = boxes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            if i == 0 || b.area == 0 {
                return false;
            }
            let (bw, bh) = ((b.x1 - b.x0 + 1) as f32, (b.y1 - b.y0 + 1) as f32);
            let long = bw.max(bh);
            let fill = b.area as f32 / (bw * bh);
            // Spots at the very edge are where the picture meets the scanner lid, not dust.
            let m = (r + 1).max((short * 0.015) as u32);
            if b.x0 < m || b.y0 < m || b.x1 + m >= w || b.y1 + m >= h {
                return false;
            }
            // A speck sits on an even surround; a corner or the end of a line doesn't.
            let dust = b.area <= max_dust && long <= short * 0.03 && even_surround(&med, b.x0, b.y0, b.x1, b.y1, r);
            // Thin: little area for its length (a diagonal scratch has a sparse box).
            let thin = long >= short * 0.03 && b.area as f32 / long <= 4.0 + short * 0.002 && (fill < 0.35 || bw.min(bh) <= 5.0);
            dust || thin
        })
        .collect();
    let mut mask = GrayImage::from_fn(w, h, |x, y| Luma([if keep[labels.get_pixel(x, y).0[0] as usize] { 255 } else { 0 }]));
    // Grow by a pixel so no dark rim of the spot is left.
    mask = imageproc::morphology::grayscale_dilate(&mask, &imageproc::morphology::Mask::square(3));
    mask
}

/// The ring just outside a box varies little (a speck on sky, skin or paper).
fn even_surround(med: &GrayImage, x0: u32, y0: u32, x1: u32, y1: u32, r: u32) -> bool {
    let (w, h) = med.dimensions();
    let (ax, ay, bx, by) = (x0.saturating_sub(r), y0.saturating_sub(r), (x1 + r).min(w - 1), (y1 + r).min(h - 1));
    let (mut n, mut sum, mut sq) = (0f32, 0f32, 0f32);
    for y in ay..=by {
        for x in ax..=bx {
            if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                continue;
            }
            let v = med.get_pixel(x, y).0[0] as f32;
            n += 1.0;
            sum += v;
            sq += v * v;
        }
    }
    n > 0.0 && (sq / n - (sum / n).powi(2)).max(0.0).sqrt() < 18.0
}

fn paint_stroke(mask: &mut GrayImage, s: &MaskStroke, v: u8) {
    let (w, h) = (mask.width() as f32, mask.height() as f32);
    let radius = if s.radius.is_finite() { s.radius.clamp(0.0, 0.1) } else { 0.0 };
    let r = (radius * w.min(h)).max(1.0);
    let pts: Vec<(f32, f32)> = s.points.chunks_exact(2).take(MAX_POINTS).filter(|p| p[0].is_finite() && p[1].is_finite()).map(|p| (p[0].clamp(-0.1, 1.1) * w, p[1].clamp(-0.1, 1.1) * h)).collect();
    let mut dab = |cx: f32, cy: f32| {
        let (x0, x1) = ((cx - r).floor().max(0.0) as u32, ((cx + r).ceil() as u32).min(mask.width()));
        let (y0, y1) = ((cy - r).floor().max(0.0) as u32, ((cy + r).ceil() as u32).min(mask.height()));
        for y in y0..y1 {
            for x in x0..x1 {
                if (x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2) <= r * r {
                    mask.put_pixel(x, y, Luma([v]));
                }
            }
        }
    };
    let mut prev: Option<(f32, f32)> = None;
    for &(x, y) in &pts {
        if let Some((px, py)) = prev {
            // Dabs every half radius along the segment.
            let steps = (((x - px).hypot(y - py)) / (r * 0.5)).ceil().max(1.0) as u32;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                dab(px + (x - px) * t, py + (y - py) * t);
            }
        } else {
            dab(x, y);
        }
        prev = Some((x, y));
    }
}

/// Fill the masked pixels from their surroundings.
pub fn fill(img: &mut RgbImage, mask: &GrayImage) {
    if !mask.pixels().any(|p| p.0[0] > 0) {
        return;
    }
    // Level 0: known pixels carry weight 1.
    let (w, h) = img.dimensions();
    let mut levels: Vec<(u32, u32, Vec<[f32; 4]>)> = vec![(
        w,
        h,
        img.enumerate_pixels()
            .map(|(x, y, p)| if mask.get_pixel(x, y).0[0] > 0 { [0.0; 4] } else { [p.0[0] as f32, p.0[1] as f32, p.0[2] as f32, 1.0] })
            .collect(),
    )];
    // Push: halve until one pixel, summing colour × weight.
    while levels.last().is_some_and(|l| l.0 > 1 || l.1 > 1) {
        let (pw, ph, prev) = levels.last().unwrap();
        let (nw, nh) = (pw.div_ceil(2), ph.div_ceil(2));
        let mut next = vec![[0f32; 4]; (nw * nh) as usize];
        for y in 0..*ph {
            for x in 0..*pw {
                let s = prev[(y * pw + x) as usize];
                let d = &mut next[((y / 2) * nw + x / 2) as usize];
                for c in 0..3 {
                    d[c] += s[c] * s[3];
                }
                d[3] += s[3];
            }
        }
        for d in &mut next {
            if d[3] > 0.0 {
                for c in 0..3 {
                    d[c] /= d[3];
                }
                d[3] = d[3].min(1.0);
            }
        }
        levels.push((nw, nh, next));
    }
    // Pull: fill each level's gaps from the coarser one (bilinear), from the top down.
    for i in (0..levels.len() - 1).rev() {
        let (cw, ch, coarse) = levels[i + 1].clone();
        let (fw, fh, fine) = &mut levels[i];
        let sample = |x: f32, y: f32| -> [f32; 3] {
            let (x, y) = ((x - 0.5).clamp(0.0, cw as f32 - 1.0), (y - 0.5).clamp(0.0, ch as f32 - 1.0));
            let (x0, y0) = (x.floor() as u32, y.floor() as u32);
            let (x1, y1) = ((x0 + 1).min(cw - 1), (y0 + 1).min(ch - 1));
            let (tx, ty) = (x - x0 as f32, y - y0 as f32);
            let at = |xx: u32, yy: u32| coarse[(yy * cw + xx) as usize];
            let mut out = [0f32; 3];
            for (c, o) in out.iter_mut().enumerate() {
                let top = at(x0, y0)[c] * (1.0 - tx) + at(x1, y0)[c] * tx;
                let bottom = at(x0, y1)[c] * (1.0 - tx) + at(x1, y1)[c] * tx;
                *o = top * (1.0 - ty) + bottom * ty;
            }
            out
        };
        for y in 0..*fh {
            for x in 0..*fw {
                let p = &mut fine[(y * *fw + x) as usize];
                if p[3] < 1.0 {
                    let up = sample((x as f32 + 0.5) / 2.0, (y as f32 + 0.5) / 2.0);
                    for c in 0..3 {
                        p[c] = p[c] * p[3] + up[c] * (1.0 - p[3]);
                    }
                    p[3] = 1.0;
                }
            }
        }
    }
    let base = &levels[0].2;
    for (x, y, p) in img.enumerate_pixels_mut() {
        if mask.get_pixel(x, y).0[0] > 0 {
            let v = base[(y * w + x) as usize];
            p.0 = [v[0].round().clamp(0.0, 255.0) as u8, v[1].round().clamp(0.0, 255.0) as u8, v[2].round().clamp(0.0, 255.0) as u8];
        }
    }
}

/// Find and fill in one go.
pub fn restore(img: &mut RgbImage, strength: f32, strokes: &[MaskStroke], ai: bool) {
    let mask = find_mask(img, strength, strokes, ai);
    if !ai {
        return fill(img, &mask);
    }
    // Specks fill best smoothly; cracks and long scratches get the AI's realistic detail.
    let (big, small) = split_by_size(&mask);
    fill(img, &small);
    if !ai_fill(img, &big) {
        fill(img, &big);
    }
}

/// The marks long or large enough to be cracks, and the specks.
pub fn split_by_size(mask: &GrayImage) -> (GrayImage, GrayImage) {
    let (w, h) = mask.dimensions();
    let labels = connected_components(mask, Connectivity::Eight, Luma([0u8]));
    let n = labels.pixels().map(|p| p.0[0]).max().unwrap_or(0) as usize;
    let mut stats = vec![(0u32, u32::MAX, u32::MAX, 0u32, 0u32); n + 1];
    for (x, y, p) in labels.enumerate_pixels() {
        let s = &mut stats[p.0[0] as usize];
        *s = (s.0 + 1, s.1.min(x), s.2.min(y), s.3.max(x), s.4.max(y));
    }
    let short = w.min(h) as f32;
    let big: Vec<bool> = stats
        .iter()
        .map(|&(area, x0, y0, x1, y1)| area > 0 && ((x1 - x0 + 1).max(y1 - y0 + 1) as f32 >= short * 0.04 || area as f32 >= (short * 0.02).powi(2)))
        .collect();
    let pick = |want: bool| GrayImage::from_fn(w, h, |x, y| {
        let l = labels.get_pixel(x, y).0[0] as usize;
        Luma([if l > 0 && big[l] == want { 255 } else { 0 }])
    });
    (pick(true), pick(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    /// A soft photo-like gradient with a face-sized dark disc (real detail to keep).
    fn photo() -> RgbImage {
        let mut img = RgbImage::from_fn(600, 400, |x, y| Rgb([(90.0 + x as f32 * 0.2) as u8, (110.0 + y as f32 * 0.15) as u8, 140]));
        for y in 0..400u32 {
            for x in 0..600u32 {
                if (x as f32 - 420.0).hypot(y as f32 - 200.0) < 40.0 {
                    img.put_pixel(x, y, Rgb([40, 30, 30]));
                }
            }
        }
        img
    }

    #[test]
    fn removes_specks_and_a_scratch_and_keeps_detail() {
        let clean = photo();
        let mut img = clean.clone();
        // White dust specks and a thin dark diagonal scratch.
        for &(cx, cy) in &[(60u32, 50u32), (200, 300), (330, 90), (520, 360)] {
            for y in cy - 2..=cy + 2 {
                for x in cx - 2..=cx + 2 {
                    img.put_pixel(x, y, Rgb([250, 250, 250]));
                }
            }
        }
        for t in 0..260u32 {
            img.put_pixel(40 + t, 120 + t / 2, Rgb([20, 20, 20]));
            img.put_pixel(41 + t, 120 + t / 2, Rgb([20, 20, 20]));
        }
        let mask = find_mask(&img, 0.5, &[], false);
        // The dark disc (a face, a button…) isn't touched.
        assert_eq!(mask.get_pixel(420, 200).0[0], 0, "real detail stays");
        restore(&mut img, 0.5, &[], false);
        let err = |a: &RgbImage, x: u32, y: u32| {
            let (p, q) = (a.get_pixel(x, y).0, clean.get_pixel(x, y).0);
            (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).max().unwrap()
        };
        for &(x, y) in &[(60u32, 50u32), (200, 300), (330, 90), (520, 360), (140, 170), (240, 220)] {
            assert!(err(&img, x, y) < 12, "spot at {x},{y} still differs by {}", err(&img, x, y));
        }
        assert!(err(&img, 420, 200) == 0);
    }

    #[test]
    fn a_big_scan_finds_what_the_view_finds() {
        let mut img = RgbImage::from_fn(4800, 3200, |x, y| Rgb([(90 + x / 60) as u8, (110 + y / 60) as u8, 140]));
        // A 12 px speck at full size (6 px at view size).
        for y in 1594..1606 {
            for x in 2394..2406 {
                img.put_pixel(x, y, Rgb([250, 250, 250]));
            }
        }
        let mask = find_mask(&img, 0.5, &[], false);
        assert_eq!(mask.get_pixel(2400, 1600).0[0], 255);
        assert_eq!(mask.get_pixel(100, 100).0[0], 0);
    }

    #[test]
    fn the_brush_adds_and_erases() {
        let img = photo();
        let add = MaskStroke { points: vec![0.1, 0.1, 0.3, 0.1], radius: 0.02, erase: false };
        let erase = MaskStroke { points: vec![0.2, 0.1], radius: 0.03, erase: true };
        let m = find_mask(&img, 0.0, std::slice::from_ref(&add), false);
        assert_eq!(m.get_pixel(120, 40).0[0], 255);
        let m = find_mask(&img, 0.0, &[add, erase], false);
        assert_eq!(m.get_pixel(120, 40).0[0], 0, "erase wins");
        assert_eq!(m.get_pixel(170, 40).0[0], 255);
    }

    #[test]
    fn film_grain_is_not_dust() {
        // Grain: every pixel jitters a little (deterministic pseudo-random).
        let mut img = photo();
        let mut seed = 12345u32;
        for p in img.pixels_mut() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let n = ((seed >> 16) % 25) as i16 - 12;
            for c in p.0.iter_mut() {
                *c = (*c as i16 + n).clamp(0, 255) as u8;
            }
        }
        let marked = find_mask(&img, 0.6, &[], false).pixels().filter(|p| p.0[0] > 0).count();
        assert!(marked < 600 * 400 / 200, "{marked} grain pixels marked as dust");
    }

    #[test]
    fn frame_corners_and_edges_are_not_dust() {
        // A dark picture in a white border: its corners and the outer edge stay.
        let img = RgbImage::from_fn(500, 400, |x, y| if (20..480).contains(&x) && (20..380).contains(&y) { Rgb([40, 80, 60]) } else if x < 2 || y < 2 { Rgb([180, 180, 180]) } else { Rgb([250, 250, 246]) });
        let marked = find_mask(&img, 0.8, &[], false).pixels().filter(|p| p.0[0] > 0).count();
        assert_eq!(marked, 0);
    }

    #[test]
    fn a_clean_photo_is_left_alone() {
        let img = photo();
        let mask = find_mask(&img, 1.0, &[], false);
        let marked = mask.pixels().filter(|p| p.0[0] > 0).count();
        assert!(marked < 600 * 400 / 500, "{marked} pixels marked on a clean photo");
    }
}
