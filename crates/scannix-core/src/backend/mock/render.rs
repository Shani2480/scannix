//! Synthetic test pages, drawn at run time (no image files, nothing private or copyrighted).
//!
//! Everything is deterministic for a given seed, and the flatbed layout comes with its ground
//! truth (item centres, sizes, angles) so the CV tests can measure accuracy.

use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage, imageops};
use imageproc::geometric_transformations::{Border, Interpolation, rotate_about_center};

use crate::model::ItemKind;

pub const MM_PER_INCH: f32 = 25.4;

pub fn mm_to_px(mm: f32, dpi: u32) -> u32 {
    (mm / MM_PER_INCH * dpi as f32).round() as u32
}

/// Tiny deterministic PRNG (xorshift), so pages are identical on every run.
#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
}

/// Fast per-pixel sensor noise in ±amp, from a hash of the coordinates.
fn noise(x: u32, y: u32, seed: u32, amp: i32) -> i32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h >> 24) as i32 % (2 * amp + 1)) - amp
}

fn add(c: u8, d: i32) -> u8 {
    (c as i32 + d).clamp(0, 255) as u8
}

fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, c: Rgba<u8>) {
    let (iw, ih) = (img.width() as i32, img.height() as i32);
    for yy in y.max(0)..(y + h).min(ih) {
        for xx in x.max(0)..(x + w).min(iw) {
            img.put_pixel(xx as u32, yy as u32, c);
        }
    }
}

// ── 5×7 bitmap font (A–Z, 0–9, a few signs) ───────────────────────────────

fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '€' => [0x07, 0x08, 0x1E, 0x08, 0x1E, 0x08, 0x07],
        _ => [0; 7],
    }
}

/// Draw `text` with its top-left at (x, y); `scale` = pixel size of one font dot.
pub fn draw_text(img: &mut RgbaImage, text: &str, x: i32, y: i32, scale: i32, c: Rgba<u8>) {
    let mut cx = x;
    for ch in text.chars() {
        let g = glyph(ch);
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) != 0 {
                    fill_rect(img, cx + col * scale, y + row as i32 * scale, scale, scale, c);
                }
            }
        }
        cx += 6 * scale;
    }
}

pub fn text_width(text: &str, scale: i32) -> i32 {
    text.chars().count() as i32 * 6 * scale - scale
}

// ── Items ─────────────────────────────────────────────────────────────────

const INK: Rgba<u8> = Rgba([38, 40, 48, 255]);
const SOFT_INK: Rgba<u8> = Rgba([120, 124, 132, 255]);
const PAPER: Rgba<u8> = Rgba([247, 246, 241, 255]);

/// A made-up landscape "photo": sky gradient, sun, hills, white border.
fn photo(w: u32, h: u32, rng: &mut Rng) -> RgbaImage {
    let hue = rng.f();
    let sky_top = [(40.0 + 80.0 * hue) as u8, (90.0 + 60.0 * hue) as u8, (170.0 + 50.0 * hue) as u8];
    let sky_bot = [250u8, (190.0 + 40.0 * hue) as u8, (140.0 + 30.0 * (1.0 - hue)) as u8];
    let hill = [(40.0 + 50.0 * hue) as u8, (110.0 + 40.0 * (1.0 - hue)) as u8, (60.0 + 30.0 * hue) as u8];
    let border = (w.min(h) as f32 * 0.04) as u32;
    let sun = (rng.range(0.2, 0.8) * w as f32, rng.range(0.15, 0.35) * h as f32, h as f32 * 0.09);
    let (p1, p2) = (rng.range(2.0, 5.0), rng.range(0.0, 6.0));
    // Old prints: a few specks of dust and one fine scratch.
    let specks: Vec<(f32, f32, f32, bool)> = (0..9).map(|_| (rng.range(0.1, 0.9) * w as f32, rng.range(0.1, 0.9) * h as f32, rng.range(1.0, 2.6) * (w.min(h) as f32 / 400.0).max(1.0), rng.f() > 0.35)).collect();
    let (s0, s1) = ((rng.range(0.15, 0.4) * w as f32, rng.range(0.1, 0.3) * h as f32), (rng.range(0.55, 0.9) * w as f32, rng.range(0.6, 0.9) * h as f32));
    let scratch = |x: f32, y: f32| {
        let (dx, dy) = (s1.0 - s0.0, s1.1 - s0.1);
        let len2 = dx * dx + dy * dy;
        let t = (((x - s0.0) * dx + (y - s0.1) * dy) / len2).clamp(0.0, 1.0);
        (x - s0.0 - t * dx).hypot(y - s0.1 - t * dy) < 0.8
    };
    RgbaImage::from_fn(w, h, |x, y| {
        if x < border || y < border || x >= w - border || y >= h - border {
            return Rgba([250, 250, 246, 255]);
        }
        let t = y as f32 / h as f32;
        let fx = x as f32 / w as f32;
        let ridge = 0.62 + 0.08 * (fx * p1 + p2).sin() + 0.04 * (fx * 11.0).sin();
        // Soft edges, as a real print has: blend by how much of the pixel each part covers.
        let sky = [0, 1, 2].map(|i| sky_top[i] as f32 * (1.0 - t) + sky_bot[i] as f32 * t);
        let sun_cover = (sun.2 - (x as f32 - sun.0).hypot(y as f32 - sun.1) + 0.5).clamp(0.0, 1.0);
        let upper = [0, 1, 2].map(|i| sky[i] * (1.0 - sun_cover) + [255.0, 236.0, 170.0][i] * sun_cover);
        let d = ((t - ridge) * 2.5).clamp(0.0, 1.0);
        let ground = [0, 1, 2].map(|i| hill[i] as f32 * (1.0 - 0.45 * d));
        let hill_cover = ((t - ridge) * h as f32 + 0.5).clamp(0.0, 1.0);
        let px = [0, 1, 2].map(|i| (upper[i] * (1.0 - hill_cover) + ground[i] * hill_cover) as u8);
        let (fx, fy) = (x as f32, y as f32);
        if let Some(&(_, _, _, light)) = specks.iter().find(|(sx, sy, r, _)| (fx - sx).hypot(fy - sy) < *r) {
            return if light { Rgba([246, 244, 238, 255]) } else { Rgba([28, 24, 22, 255]) };
        }
        if scratch(fx, fy) {
            return Rgba([238, 236, 230, 255]);
        }
        Rgba([px[0], px[1], px[2], 255])
    })
}

/// A made-up shop receipt with fake but readable lines.
fn receipt(w: u32, h: u32, rng: &mut Rng) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(w, h, Rgba([252, 252, 248, 255]));
    let s = (w as i32 / 84).max(1);
    let mut y = s * 6;
    let title = "CORNER MARKET";
    draw_text(&mut img, title, (w as i32 - text_width(title, s)) / 2, y, s, INK);
    y += s * 12;
    let sub = "RECEIPT 0042";
    draw_text(&mut img, sub, (w as i32 - text_width(sub, s - (s > 1) as i32)) / 2, y, (s - (s > 1) as i32).max(1), SOFT_INK);
    y += s * 14;
    let items = ["COFFEE", "BREAD", "APPLES", "MILK", "PASTA", "TEA", "SOAP"];
    let mut total = 0.0;
    while y < h as i32 - s * 34 {
        let name = items[(rng.next_u64() % items.len() as u64) as usize];
        let price = (rng.range(0.5, 9.0) * 100.0).round() / 100.0;
        total += price;
        draw_text(&mut img, name, s * 5, y, s, INK);
        let p = format!("{price:.2}");
        draw_text(&mut img, &p, w as i32 - s * 5 - text_width(&p, s), y, s, INK);
        y += s * 11;
    }
    fill_rect(&mut img, s * 5, y, w as i32 - s * 10, s.max(1), SOFT_INK);
    y += s * 5;
    draw_text(&mut img, "TOTAL", s * 5, y, s, INK);
    let t = format!("{total:.2}");
    draw_text(&mut img, &t, w as i32 - s * 5 - text_width(&t, s), y, s, INK);
    img
}

/// One item on the mock flatbed, in millimetres on the bed.
#[derive(Debug, Clone, Copy)]
pub struct PlacedItem {
    pub kind: ItemKind,
    pub center_mm: (f32, f32),
    pub size_mm: (f32, f32),
    /// Counter-clockwise tilt in degrees.
    pub angle_deg: f32,
}

/// The fixed mock flatbed layout: three tilted photos and a receipt on an A4-sized bed.
pub fn flatbed_layout() -> Vec<PlacedItem> {
    vec![
        PlacedItem { kind: ItemKind::Photo, center_mm: (62.0, 58.0), size_mm: (90.0, 65.0), angle_deg: 4.5 },
        PlacedItem { kind: ItemKind::Photo, center_mm: (156.0, 70.0), size_mm: (75.0, 100.0), angle_deg: -7.0 },
        PlacedItem { kind: ItemKind::Photo, center_mm: (66.0, 165.0), size_mm: (100.0, 70.0), angle_deg: -2.5 },
        PlacedItem { kind: ItemKind::Receipt, center_mm: (165.0, 205.0), size_mm: (60.0, 130.0), angle_deg: 11.0 },
    ]
}

pub const BED_MM: (f32, f32) = (216.0, 297.0);

/// The scanner lid: slightly warm grey-white with sensor noise.
fn lid(w: u32, h: u32, seed: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let n = noise(x, y, seed, 3);
        let shade = -((y as f32 / h as f32) * 6.0) as i32;
        Rgb([add(226, n + shade), add(224, n + shade), add(219, n + shade)])
    })
}

/// Paste an RGBA tile onto the bed with a soft drop shadow, centred on (cx, cy).
fn paste_rotated(bed: &mut RgbImage, tile: &RgbaImage, cx: f32, cy: f32, angle_deg: f32) {
    // Pad so the rotation doesn't clip corners.
    let diag = ((tile.width().pow(2) + tile.height().pow(2)) as f32).sqrt().ceil() as u32 + 4;
    let mut padded = RgbaImage::new(diag, diag);
    imageops::overlay(&mut padded, tile, ((diag - tile.width()) / 2) as i64, ((diag - tile.height()) / 2) as i64);
    // imageproc rotates clockwise for positive theta in image coordinates; we want CCW-positive.
    let rotated = rotate_about_center(&padded, (-angle_deg).to_radians(), Interpolation::Bilinear, Border::Constant(Rgba([0, 0, 0, 0])));
    let ox = cx as i64 - diag as i64 / 2;
    let oy = cy as i64 - diag as i64 / 2;
    let shadow = (diag as f32 * 0.006).max(1.0) as i64;
    for (x, y, p) in rotated.enumerate_pixels() {
        let a = p.0[3] as u32;
        if a == 0 {
            continue;
        }
        // Shadow first, offset down-right.
        let (sx, sy) = (ox + x as i64 + shadow, oy + y as i64 + shadow);
        if sx >= 0 && sy >= 0 && (sx as u32) < bed.width() && (sy as u32) < bed.height() {
            let d = bed.get_pixel_mut(sx as u32, sy as u32);
            for c in 0..3 {
                d.0[c] = (d.0[c] as u32 * (255 - a * 22 / 100) / 255) as u8;
            }
        }
    }
    for (x, y, p) in rotated.enumerate_pixels() {
        let a = p.0[3] as u32;
        if a == 0 {
            continue;
        }
        let (bx, by) = (ox + x as i64, oy + y as i64);
        if bx < 0 || by < 0 || bx as u32 >= bed.width() || by as u32 >= bed.height() {
            continue;
        }
        let d = bed.get_pixel_mut(bx as u32, by as u32);
        for c in 0..3 {
            d.0[c] = ((p.0[c] as u32 * a + d.0[c] as u32 * (255 - a)) / 255) as u8;
        }
    }
}

/// The multi-item flatbed scan.
pub fn render_flatbed(dpi: u32, seed: u64) -> DynamicImage {
    let (w, h) = (mm_to_px(BED_MM.0, dpi), mm_to_px(BED_MM.1, dpi));
    let mut bed = lid(w, h, seed as u32);
    let mut rng = Rng::new(seed);
    for item in flatbed_layout() {
        let (iw, ih) = (mm_to_px(item.size_mm.0, dpi), mm_to_px(item.size_mm.1, dpi));
        let tile = match item.kind {
            ItemKind::Receipt => receipt(iw, ih, &mut rng),
            _ => photo(iw, ih, &mut rng),
        };
        let (cx, cy) = (item.center_mm.0 / MM_PER_INCH * dpi as f32, item.center_mm.1 / MM_PER_INCH * dpi as f32);
        paste_rotated(&mut bed, &tile, cx, cy, item.angle_deg);
    }
    DynamicImage::ImageRgb8(bed)
}

/// What is printed on one side of a mock sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum SideContent {
    /// A text page: document title and printed page number.
    Text { title: String, page: u32 },
    Blank,
}

/// A text page or an empty side, A4, with paper noise and a small feed skew.
pub fn render_sheet_side(content: &SideContent, dpi: u32, seed: u64, skew_deg: f32) -> DynamicImage {
    let (w, h) = (mm_to_px(210.0, dpi), mm_to_px(297.0, dpi));
    let mut page = RgbaImage::from_pixel(w, h, PAPER);
    if let SideContent::Text { title, page: n } = content {
        // The words follow from the page itself (title and number), like real paper: the same
        // sheet fed twice reads the same. Only the feed (tilt, noise) varies with `seed`.
        let content_seed = title.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let mut rng = Rng::new(content_seed ^ ((*n as u64) << 8));
        let s = (dpi as i32 / 50).max(1);
        let margin = mm_to_px(22.0, dpi) as i32;
        let mut y = mm_to_px(25.0, dpi) as i32;
        draw_text(&mut page, &title.to_uppercase(), margin, y, s * 2, INK);
        y += s * 26;
        fill_rect(&mut page, margin, y, w as i32 - 2 * margin, s.max(1), SOFT_INK);
        y += s * 12;
        let line_h = s * 11;
        let bottom = h as i32 - mm_to_px(35.0, dpi) as i32;
        while y < bottom {
            // Paragraphs of grey "text" bars with ragged right edges.
            let len = rng.range(0.55, 1.0) * (w as i32 - 2 * margin) as f32;
            let mut x = margin;
            while x < margin + len as i32 {
                let word = (rng.range(3.0, 11.0) * s as f32 * 3.0) as i32;
                fill_rect(&mut page, x, y, word.min(margin + len as i32 - x), s * 4, SOFT_INK);
                x += word + s * 3;
            }
            y += line_h;
            if rng.f() < 0.12 {
                y += line_h;
            }
        }
        let label = format!("PAGE {n}");
        draw_text(&mut page, &label, (w as i32 - text_width(&label, s * 2)) / 2, h as i32 - mm_to_px(20.0, dpi) as i32, s * 2, INK);
    }

    // Feed skew: rotate on a lid-grey background, as a real feeder would.
    let rotated = if skew_deg.abs() > f32::EPSILON {
        rotate_about_center(&page, (-skew_deg).to_radians(), Interpolation::Bilinear, Border::Constant(Rgba([210, 210, 206, 255])))
    } else {
        page
    };
    let seed32 = seed as u32;
    let out = RgbImage::from_fn(w, h, |x, y| {
        let p = rotated.get_pixel(x, y);
        let n = noise(x, y, seed32, 4);
        Rgb([add(p.0[0], n), add(p.0[1], n), add(p.0[2], n)])
    });
    DynamicImage::ImageRgb8(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatbed_is_bed_sized_and_deterministic() {
        let a = render_flatbed(50, 7);
        assert_eq!((a.width(), a.height()), (mm_to_px(216.0, 50), mm_to_px(297.0, 50)));
        assert_eq!(a.as_bytes(), render_flatbed(50, 7).as_bytes());
    }

    /// Axis-aligned bounding box of a placed item: (x0, y0, x1, y1) in mm.
    fn bbox(it: &PlacedItem) -> (f32, f32, f32, f32) {
        let (c, s) = (it.angle_deg.to_radians().cos().abs(), it.angle_deg.to_radians().sin().abs());
        let hx = (it.size_mm.0 * c + it.size_mm.1 * s) / 2.0;
        let hy = (it.size_mm.0 * s + it.size_mm.1 * c) / 2.0;
        (it.center_mm.0 - hx, it.center_mm.1 - hy, it.center_mm.0 + hx, it.center_mm.1 + hy)
    }

    #[test]
    fn layout_items_fit_on_the_bed_and_stay_apart() {
        let items = flatbed_layout();
        for it in &items {
            let (x0, y0, x1, y1) = bbox(it);
            assert!(x0 > 5.0 && y0 > 5.0 && x1 < BED_MM.0 - 5.0 && y1 < BED_MM.1 - 5.0, "{it:?}");
        }
        // At least 3 mm of lid between any two items, so splitting has a fair chance.
        for (i, a) in items.iter().enumerate() {
            for b in &items[i + 1..] {
                let (a, b) = (bbox(a), bbox(b));
                let apart = a.2 + 3.0 < b.0 || b.2 + 3.0 < a.0 || a.3 + 3.0 < b.1 || b.3 + 3.0 < a.1;
                assert!(apart, "{a:?} {b:?}");
            }
        }
    }
}
