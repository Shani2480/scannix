//! Finding separate items (photos, receipts, cards) on a flatbed scan: everything that differs
//! from the lid colour, cleaned up with morphology, split into connected regions, each fitted
//! with its smallest rotated rectangle.

use image::{DynamicImage, GrayImage, Luma};
use imageproc::distance_transform::Norm;
use imageproc::geometry::min_area_rect;
use imageproc::morphology::{close_mut, open_mut};
use imageproc::point::Point as IPoint;
use imageproc::region_labelling::{Connectivity, connected_components};
use uuid::Uuid;

use super::deskew::border_colour;
use super::fit_within;
use crate::model::{DetectedRegion, ItemKind, Point};

const WORK_SIDE: u32 = 700;
/// Colour distance from the lid that counts as "something is here".
const DIFF: i32 = 13;
/// Items smaller than this (each side, in mm) are dust or noise.
const MIN_SIDE_MM: f32 = 18.0;

/// Items lying on the glass, in reading order. Corners are in pixels of `img`, clockwise from the
/// item's own top-left; `angle_deg` is the item's counter-clockwise tilt (−45…45).
pub fn detect_items(img: &DynamicImage, dpi: u32) -> Vec<DetectedRegion> {
    let small = fit_within(img, WORK_SIDE).to_rgb8();
    let (w, h) = small.dimensions();
    if w < 32 || h < 32 {
        return Vec::new();
    }
    let k = img.width() as f32 / w as f32; // small → full pixels
    let px_per_mm = dpi as f32 / 25.4 / k;
    let bg = border_colour(img).map(|c| c as i32);

    let mut mask = GrayImage::from_fn(w, h, |x, y| {
        let p = small.get_pixel(x, y).0;
        let d = (0..3).map(|c| (p[c] as i32 - bg[c]).abs()).max().unwrap_or(0);
        Luma([if d > DIFF { 255 } else { 0 }])
    });
    // Close small gaps inside items (light skies, white borders), then drop speckles.
    let r = (px_per_mm * 1.5).round().clamp(1.0, 8.0) as u8;
    close_mut(&mut mask, Norm::LInf, r);
    open_mut(&mut mask, Norm::LInf, (r / 2).max(1));

    let labels = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
    let mut groups: std::collections::HashMap<u32, Vec<IPoint<f32>>> = Default::default();
    for (x, y, l) in labels.enumerate_pixels() {
        if l.0[0] != 0 {
            groups.entry(l.0[0]).or_default().push(IPoint::new(x as f32, y as f32));
        }
    }

    let mut out: Vec<DetectedRegion> = Vec::new();
    for pts in groups.into_values() {
        let area = pts.len() as f32;
        let rect = min_area_rect(&pts);
        let c = rect.map(|p| (p.x, p.y));
        let side = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let (s1, s2) = (side(c[0], c[1]), side(c[1], c[2]));
        if s1.min(s2) < MIN_SIDE_MM * px_per_mm {
            continue;
        }
        // Something covering nearly the whole bed is a single page, not items on it.
        if s1 * s2 > 0.92 * (w * h) as f32 {
            continue;
        }
        let fill = (area / (s1 * s2).max(1.0)).min(1.0);
        let (corners, angle) = normalise(c);
        let full: Vec<Point> = corners.iter().map(|&(x, y)| Point { x: x * k, y: y * k }).collect();
        let (wd, ht) = (side(corners[0], corners[1]) / px_per_mm, side(corners[1], corners[2]) / px_per_mm);
        out.push(DetectedRegion {
            id: Uuid::new_v4(),
            kind: classify(img, &full, wd, ht),
            corners: full,
            angle_deg: angle,
            confidence: (fill * 100.0).round() / 100.0,
        });
    }
    reading_order(&mut out);
    out
}

/// Order the corners clockwise from the item's own top-left and work out its tilt in −45…45°.
fn normalise(c: [(f32, f32); 4]) -> ([(f32, f32); 4], f32) {
    let cx = c.iter().map(|p| p.0).sum::<f32>() / 4.0;
    let cy = c.iter().map(|p| p.1).sum::<f32>() / 4.0;
    // Clockwise on screen (y down) = increasing atan2.
    let mut v: Vec<(f32, f32)> = c.to_vec();
    v.sort_by(|a, b| (a.1 - cy).atan2(a.0 - cx).total_cmp(&(b.1 - cy).atan2(b.0 - cx)));
    // Edge from v[i] to v[i+1]: choose the start whose outgoing edge is closest to horizontal
    // pointing right; that start is the top-left.
    let mut best = 0;
    let mut best_ang = f32::MAX;
    for i in 0..4 {
        let (a, b) = (v[i], v[(i + 1) % 4]);
        let ang = (b.1 - a.1).atan2(b.0 - a.0).to_degrees(); // screen angle, clockwise positive
        if ang.abs() < best_ang.abs() {
            best_ang = ang;
            best = i;
        }
    }
    let ordered = [v[best], v[(best + 1) % 4], v[(best + 2) % 4], v[(best + 3) % 4]];
    // Screen angles are clockwise-positive; the model uses counter-clockwise.
    (ordered, -best_ang)
}

fn classify(img: &DynamicImage, corners: &[Point], w_mm: f32, h_mm: f32) -> ItemKind {
    let (long, short) = (w_mm.max(h_mm), w_mm.min(h_mm));
    let xs = corners.iter().map(|p| p.x);
    let ys = corners.iter().map(|p| p.y);
    let (x0, x1) = (xs.clone().fold(f32::MAX, f32::min), xs.fold(0.0, f32::max));
    let (y0, y1) = (ys.clone().fold(f32::MAX, f32::min), ys.fold(0.0, f32::max));
    // Saturation of the middle half of the item's bounding box.
    let (qw, qh) = ((x1 - x0) / 4.0, (y1 - y0) / 4.0);
    let inner = img.crop_imm((x0 + qw).max(0.0) as u32, (y0 + qh).max(0.0) as u32, (qw * 2.0).max(1.0) as u32, (qh * 2.0).max(1.0) as u32);
    let sat = super::deskew::mean_saturation(&inner);
    let grey = sat < 0.12;
    if (long - 85.6).abs() < 7.0 && (short - 54.0).abs() < 6.0 {
        ItemKind::Card
    } else if grey && long / short >= 1.7 && short < 100.0 {
        ItemKind::Receipt
    } else if grey && long >= 180.0 {
        ItemKind::Document
    } else if !grey {
        ItemKind::Photo
    } else {
        ItemKind::Unknown
    }
}

/// Top to bottom in rows, left to right within a row.
fn reading_order(items: &mut [DetectedRegion]) {
    let centre = |r: &DetectedRegion| {
        let n = r.corners.len() as f32;
        (r.corners.iter().map(|p| p.x).sum::<f32>() / n, r.corners.iter().map(|p| p.y).sum::<f32>() / n)
    };
    let height = |r: &DetectedRegion| {
        let ys = r.corners.iter().map(|p| p.y);
        ys.clone().fold(0.0, f32::max) - ys.fold(f32::MAX, f32::min)
    };
    items.sort_by(|a, b| {
        let (ca, cb) = (centre(a), centre(b));
        let row = height(a).min(height(b)) / 2.0;
        if (ca.1 - cb.1).abs() < row { ca.0.total_cmp(&cb.0) } else { ca.1.total_cmp(&cb.1) }
    });
}

/// Centre, width and height (pixels) of a region from its corners.
pub fn region_frame(r: &DetectedRegion) -> ((f32, f32), f32, f32) {
    let c = &r.corners;
    let side = |a: &Point, b: &Point| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
    let cx = c.iter().map(|p| p.x).sum::<f32>() / 4.0;
    let cy = c.iter().map(|p| p.y).sum::<f32>() / 4.0;
    ((cx, cy), side(&c[0], &c[1]), side(&c[1], &c[2]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::mock::render::{flatbed_layout, render_flatbed};

    #[test]
    fn finds_every_item_on_the_mock_glass() {
        let dpi = 100;
        let img = render_flatbed(dpi, 11);
        let found = detect_items(&img, dpi);
        let truth = flatbed_layout();
        assert_eq!(found.len(), truth.len(), "{found:#?}");
        let mm = 25.4 / dpi as f32;
        for t in &truth {
            let r = found
                .iter()
                .min_by(|a, b| {
                    let d = |r: &DetectedRegion| {
                        let ((x, y), _, _) = region_frame(r);
                        (x * mm - t.center_mm.0).powi(2) + (y * mm - t.center_mm.1).powi(2)
                    };
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            let ((x, y), w, h) = region_frame(r);
            assert!((x * mm - t.center_mm.0).abs() < 3.0 && (y * mm - t.center_mm.1).abs() < 3.0, "centre of {t:?}: {r:?}");
            let (gw, gh) = (w * mm, h * mm);
            let (tw, th) = t.size_mm;
            assert!((gw.max(gh) - tw.max(th)).abs() < 4.0 && (gw.min(gh) - tw.min(th)).abs() < 4.0, "size of {t:?}: {gw}×{gh}");
            assert!((r.angle_deg - t.angle_deg).abs() < 1.0, "angle of {t:?}: {}", r.angle_deg);
            assert_eq!(r.kind, t.kind, "kind of {t:?}");
        }
    }
}
