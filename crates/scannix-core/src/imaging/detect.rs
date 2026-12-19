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
use crate::model::{DetectedRegion, ItemKind, Point, ScanArea};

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
        // An item lying over the edge of the glass: keep its frame inside the scan.
        let corners = fit_inside(corners, w as f32, h as f32);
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

/// Pixel positions at `dpi` → millimetres (for items found on a preview of the whole glass).
pub fn regions_to_mm(regions: Vec<DetectedRegion>, dpi: u32) -> Vec<DetectedRegion> {
    let k = MM_PER_INCH / dpi.max(1) as f32;
    regions
        .into_iter()
        .map(|mut r| {
            r.corners.iter_mut().for_each(|p| *p = Point { x: p.x * k, y: p.y * k });
            r
        })
        .collect()
}

const MM_PER_INCH: f32 = 25.4;

/// Place items chosen on the preview (corners in mm on the glass) onto a sharp scan of `area`
/// (`w × h` px at `dpi`). Each one takes the frame found on the sharp scan nearest to where the
/// preview put it, which is more exact; without a good match it keeps the preview's frame,
/// trimmed to the scan. Ids and order stay those of the preview.
pub fn fit_to_scan(items_mm: &[DetectedRegion], area: ScanArea, dpi: u32, w: u32, h: u32, found: &[DetectedRegion]) -> Vec<DetectedRegion> {
    let k = dpi as f32 / MM_PER_INCH;
    let centre = |r: &DetectedRegion| region_frame(r).0;
    let mut used = vec![false; found.len()];
    items_mm
        .iter()
        .filter(|r| r.corners.len() == 4)
        .map(|r| {
            let corners: Vec<Point> = r.corners.iter().map(|p| Point { x: (p.x - area.x_mm) * k, y: (p.y - area.y_mm) * k }).collect();
            let guess = DetectedRegion { corners, ..r.clone() };
            let ((gx, gy), gw, gh) = region_frame(&guess);
            // Within a quarter of the item's size (at least 8 mm), and about the same size.
            let reach = (gw.min(gh) * 0.25).max(8.0 * k);
            let best = found
                .iter()
                .enumerate()
                .filter(|(i, _)| !used[*i])
                .filter(|(_, f)| {
                    let ((_, _), fw, fh) = region_frame(f);
                    let ratio = (fw * fh) / (gw * gh).max(1.0);
                    (0.6..1.6).contains(&ratio)
                })
                .map(|(i, f)| {
                    let (fx, fy) = centre(f);
                    (i, (fx - gx).hypot(fy - gy))
                })
                .filter(|(_, d)| *d <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((i, _)) => {
                    used[i] = true;
                    DetectedRegion { id: r.id, ..found[i].clone() }
                }
                None => {
                    let c: [(f32, f32); 4] = std::array::from_fn(|j| (guess.corners[j].x, guess.corners[j].y));
                    let c = fit_inside(c, w as f32, h as f32);
                    DetectedRegion { corners: c.iter().map(|&(x, y)| Point { x, y }).collect(), ..guess }
                }
            }
        })
        .collect()
}

/// The part of the glass to scan for the chosen items: around all of them with a margin,
/// within the glass (`bed` in mm).
pub fn area_around(items_mm: &[DetectedRegion], bed: (f32, f32), margin_mm: f32) -> Option<ScanArea> {
    let pts = items_mm.iter().flat_map(|r| r.corners.iter());
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    if x0 > x1 {
        return None;
    }
    let (x0, y0) = ((x0 - margin_mm).max(0.0), (y0 - margin_mm).max(0.0));
    let (x1, y1) = ((x1 + margin_mm).min(bed.0), (y1 + margin_mm).min(bed.1));
    Some(ScanArea { x_mm: x0, y_mm: y0, width_mm: x1 - x0, height_mm: y1 - y0 })
}

/// Move the edges of a rectangle (corners clockwise) inward until every corner lies inside a
/// `w × h` image. For each image border that a corner crosses, the edge of the rectangle facing
/// that border moves in. It stays a rectangle with the same tilt.
fn fit_inside(mut c: [(f32, f32); 4], w: f32, h: f32) -> [(f32, f32); 4] {
    const EPS: f32 = 0.01;
    // Image borders as an outward normal: left, right, top, bottom.
    const BORDERS: [(f32, f32); 4] = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
    let past_border = |b: usize, p: (f32, f32)| match b {
        0 => p.0 < -EPS,
        1 => p.0 > w + EPS,
        2 => p.1 < -EPS,
        _ => p.1 > h + EPS,
    };
    // Each edge: its two corners and the corners opposite them.
    const EDGES: [([usize; 2], [usize; 2]); 4] = [([0, 1], [3, 2]), ([1, 2], [0, 3]), ([2, 3], [1, 0]), ([3, 0], [2, 1])];
    for (bi, normal) in BORDERS.iter().enumerate() {
        let past = |p: (f32, f32)| past_border(bi, p);
        if !c.iter().any(|&p| past(p)) {
            continue;
        }
        let centre = (c.iter().map(|p| p.0).sum::<f32>() / 4.0, c.iter().map(|p| p.1).sum::<f32>() / 4.0);
        // The edge that faces this border most directly.
        let (side, opp) = *EDGES
            .iter()
            .max_by(|a, b| {
                let facing = |e: &([usize; 2], [usize; 2])| {
                    let m = ((c[e.0[0]].0 + c[e.0[1]].0) / 2.0 - centre.0, (c[e.0[0]].1 + c[e.0[1]].1) / 2.0 - centre.1);
                    (m.0 * normal.0 + m.1 * normal.1) / (m.0.hypot(m.1)).max(1e-6)
                };
                facing(a).total_cmp(&facing(b))
            })
            .unwrap();
        let at = |t: f32, i: usize, j: usize| (c[i].0 + (c[j].0 - c[i].0) * t, c[i].1 + (c[j].1 - c[i].1) * t);
        let clear = |t: f32| (0..4).all(|k| {
            let p = if k == side[0] { at(t, side[0], opp[0]) } else if k == side[1] { at(t, side[1], opp[1]) } else { c[k] };
            !past(p)
        });
        let (mut lo, mut hi) = (0.0f32, 0.9f32);
        if !clear(hi) {
            continue; // the opposite corners are past this border too: leave it
        }
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if clear(mid) { hi = mid } else { lo = mid }
        }
        let (a, b) = (at(hi, side[0], opp[0]), at(hi, side[1], opp[1]));
        c[side[0]] = a;
        c[side[1]] = b;
    }
    c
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
    // A black-and-white photo is grey too, but unlike paper it is mostly in-between tones.
    let luma = inner.to_luma8();
    let mid = luma.pixels().filter(|p| (35..=200).contains(&p.0[0])).count() as f32 / luma.pixels().len().max(1) as f32;
    let tonal = mid > 0.4;
    if (long - 85.6).abs() < 7.0 && (short - 54.0).abs() < 6.0 {
        ItemKind::Card
    } else if grey && tonal && long < 180.0 {
        ItemKind::Photo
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
    fn items_chosen_on_a_preview_land_on_the_sharp_scan() {
        // Preview of the whole glass at 50 dpi; the user keeps the first two items.
        let preview = detect_items(&render_flatbed(50, 3), 50);
        let picked: Vec<DetectedRegion> = regions_to_mm(preview, 50).into_iter().take(2).collect();
        let area = area_around(&picked, crate::backend::mock::render::BED_MM, 4.0).unwrap();
        // The sharp scan of just that area, at 150 dpi.
        let dpi = 150;
        let k = dpi as f32 / 25.4;
        let full = render_flatbed(dpi, 3);
        let (ax, ay) = ((area.x_mm * k) as u32, (area.y_mm * k) as u32);
        let scan = full.crop_imm(ax, ay, (area.width_mm * k) as u32, (area.height_mm * k) as u32);
        let found = detect_items(&scan, dpi);
        let fitted = fit_to_scan(&picked, area, dpi, scan.width(), scan.height(), &found);
        assert_eq!(fitted.len(), 2);
        let truth = flatbed_layout();
        for (f, p) in fitted.iter().zip(&picked) {
            assert_eq!(f.id, p.id, "ids follow the preview");
            let ((x, y), _, _) = region_frame(f);
            let (mx, my) = (x / k + area.x_mm, y / k + area.y_mm);
            let t = truth.iter().min_by(|a, b| {
                let d = |t: &crate::backend::mock::render::PlacedItem| (t.center_mm.0 - mx).hypot(t.center_mm.1 - my);
                d(a).total_cmp(&d(b))
            });
            let t = t.unwrap();
            assert!((t.center_mm.0 - mx).abs() < 1.5 && (t.center_mm.1 - my).abs() < 1.5, "{t:?} vs ({mx}, {my})");
            assert!((f.angle_deg - t.angle_deg).abs() < 1.0);
        }
        // Nothing found on the scan: the preview frames are used, inside the scan.
        let fallback = fit_to_scan(&picked, area, dpi, scan.width(), scan.height(), &[]);
        assert!(fallback.iter().all(|r| r.corners.iter().all(|p| p.x >= -0.1 && p.y >= -0.1 && p.x <= scan.width() as f32 + 0.1 && p.y <= scan.height() as f32 + 0.1)));
    }

    #[test]
    fn an_item_over_the_edge_keeps_its_frame_inside() {
        // A rectangle tilted 2° whose lower-left corner sticks out below a 100 × 100 image.
        let c = [(10.0, 50.0), (60.0, 52.0), (56.0, 104.0), (6.0, 102.0)];
        let f = fit_inside(c, 100.0, 100.0);
        assert!(f.iter().all(|p| p.0 >= -0.01 && p.1 <= 100.01), "{f:?}");
        // Still the same tilt and only trimmed a little.
        let slope = |a: (f32, f32), b: (f32, f32)| (b.1 - a.1) / (b.0 - a.0);
        assert!((slope(f[0], f[1]) - slope(c[0], c[1])).abs() < 1e-3);
        assert!((f[0].1 - 50.0).abs() < 0.01 && f[3].1 > 95.0);
        // The bottom edge moved, not the sides: the width is unchanged.
        let w = |a: (f32, f32), b: (f32, f32)| (b.0 - a.0).hypot(b.1 - a.1);
        assert!((w(f[0], f[1]) - w(c[0], c[1])).abs() < 0.01 && (w(f[3], f[2]) - w(c[3], c[2])).abs() < 0.01, "{f:?}");
    }

    #[test]
    fn a_black_and_white_photo_is_a_photo() {
        // Grey tones everywhere, like an old photo, on a light lid.
        let mut img = image::RgbImage::from_pixel(600, 600, image::Rgb([236, 236, 236]));
        for y in 100..400 {
            for x in 100..340 {
                let v = (60 + (x * 3 + y * 2) % 120) as u8;
                img.put_pixel(x, y, image::Rgb([v, v, v]));
            }
        }
        let found = detect_items(&DynamicImage::ImageRgb8(img), 100);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].kind, ItemKind::Photo);
    }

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
