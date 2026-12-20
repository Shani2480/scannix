//! Blacking out sensitive text: suggestions found in recognised words (BSN, IBAN, email,
//! phone numbers, dates of birth), painting the black boxes, and keeping them in place when
//! the crop changes.

use std::sync::LazyLock;

use image::{Rgb, RgbImage};
use regex::Regex;
use uuid::Uuid;

use crate::imaging::ocr::Word;
use crate::model::{CropRect, PageEdits, Redaction, RedactKind};

/// Extra margin around a found word, as a fraction of its height, so no ink edge shows.
const PAD: f32 = 0.25;

/// Paint the black boxes onto a page (straightened and cropped, not yet turned).
pub fn paint(img: &mut RgbImage, redactions: &[Redaction]) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    for r in redactions {
        let x0 = (r.x.clamp(0.0, 1.0) * w).floor() as u32;
        let y0 = (r.y.clamp(0.0, 1.0) * h).floor() as u32;
        let x1 = ((r.x + r.width).clamp(0.0, 1.0) * w).ceil() as u32;
        let y1 = ((r.y + r.height).clamp(0.0, 1.0) * h).ceil() as u32;
        for y in y0..y1.min(img.height()) {
            for x in x0..x1.min(img.width()) {
                img.put_pixel(x, y, Rgb([0, 0, 0]));
            }
        }
    }
}

/// Keep boxes on the same paper when the tilt or crop changes. Straightening turns the scan
/// about its centre on a canvas of the scan's own size (`w × h` pixels), so a box is carried
/// over by turning its corners by the change in tilt; the box becomes the bounding box of
/// those corners, so it can only grow and never uncovers what it covered.
pub fn refit(redactions: &mut [Redaction], old: &PageEdits, new: &PageEdits, w: f32, h: f32) {
    let full = CropRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };
    let (o, n) = (old.crop.unwrap_or(full), new.crop.unwrap_or(full));
    let turn = (new.deskew_deg.clamp(-45.0, 45.0) - old.deskew_deg.clamp(-45.0, 45.0)) * if old.deskew_deg.abs() > 0.01 || new.deskew_deg.abs() > 0.01 { 1.0 } else { 0.0 };
    if o == n && turn.abs() < 1e-4 {
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (cx, cy) = (w / 2.0, h / 2.0);
    for r in redactions {
        // Corners in pixels of the whole straightened page, turned counter-clockwise on screen.
        let (x0, y0) = ((o.x + r.x * o.width) * w, (o.y + r.y * o.height) * h);
        let (x1, y1) = (x0 + r.width * o.width * w, y0 + r.height * o.height * h);
        let pts = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| {
            let (dx, dy) = (x - cx, y - cy);
            (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos)
        });
        let min_x = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let max_x = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let min_y = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let max_y = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        r.x = (min_x / w - n.x) / n.width.max(1e-6);
        r.y = (min_y / h - n.y) / n.height.max(1e-6);
        r.width = (max_x - min_x) / w / n.width.max(1e-6);
        r.height = (max_y - min_y) / h / n.height.max(1e-6);
    }
}

/// Strokes (dust & scratch brush) stay on the same paper when the tilt or crop changes.
pub fn refit_strokes(strokes: &mut [crate::model::MaskStroke], old: &PageEdits, new: &PageEdits, w: f32, h: f32) {
    let full = CropRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };
    let (o, n) = (old.crop.unwrap_or(full), new.crop.unwrap_or(full));
    let turn = new.deskew_deg.clamp(-45.0, 45.0) - old.deskew_deg.clamp(-45.0, 45.0);
    if o == n && turn.abs() < 1e-4 {
        return;
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let (cx, cy) = (w / 2.0, h / 2.0);
    // Radii are fractions of the shorter side of the cropped page.
    let short = |c: &CropRect| (c.width * w).min(c.height * h).max(1.0);
    let scale = short(&o) / short(&n);
    for s in strokes {
        for p in s.points.chunks_exact_mut(2) {
            let (x, y) = ((o.x + p[0] * o.width) * w, (o.y + p[1] * o.height) * h);
            let (dx, dy) = (x - cx, y - cy);
            let (x, y) = (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos);
            p[0] = (x / w - n.x) / n.width.max(1e-6);
            p[1] = (y / h - n.y) / n.height.max(1e-6);
        }
        s.radius *= scale;
    }
}

/// A box in the page as shown (after `turns` quarter turns clockwise, `w × h` pixels) back to
/// fractions of the page before turning.
fn unturn(x: f32, y: f32, bw: f32, bh: f32, w: f32, h: f32, turns: u8) -> (f32, f32, f32, f32) {
    let (u, v, uw, vh) = (x / w, y / h, bw / w, bh / h);
    match turns % 4 {
        // Shown = turned 90° clockwise: shown (u, v) came from (v, 1 − u).
        1 => (v, 1.0 - u - uw, vh, uw),
        2 => (1.0 - u - uw, 1.0 - v - vh, uw, vh),
        3 => (1.0 - v - vh, u, vh, uw),
        _ => (u, v, uw, vh),
    }
}

/// Fractions of the page before turning → a pixel box in the page as shown.
pub fn turned_px(r: &Redaction, w: f32, h: f32, turns: u8) -> (f32, f32, f32, f32) {
    let (x, y, rw, rh) = (r.x, r.y, r.width, r.height);
    let (u, v, uw, vh) = match turns % 4 {
        1 => (1.0 - y - rh, x, rh, rw),
        2 => (1.0 - x - rw, 1.0 - y - rh, rw, rh),
        3 => (y, 1.0 - x - rw, rh, rw),
        _ => (x, y, rw, rh),
    };
    (u * w, v * h, uw * w, vh * h)
}

/// Words that a black box covers are left out of a PDF's text layer.
pub fn uncovered(words: Vec<Word>, redactions: &[Redaction], w: f32, h: f32, turns: u8) -> Vec<Word> {
    if redactions.is_empty() {
        return words;
    }
    let boxes: Vec<_> = redactions.iter().map(|r| turned_px(r, w, h, turns)).collect();
    words
        .into_iter()
        .filter(|wd| {
            let (x0, y0, x1, y1) = (wd.left as f32, wd.top as f32, (wd.left + wd.width) as f32, (wd.top + wd.height) as f32);
            !boxes.iter().any(|&(bx, by, bw, bh)| x0 < bx + bw && bx < x1 && y0 < by + bh && by < y1)
        })
        .collect()
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}\b").unwrap());
static IBAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,4})?\b").unwrap());
static BSN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{4}[. ]?\d{2}[. ]?\d{3}\b|\b\d{3}[. ]?\d{3}[. ]?\d{3}\b|\b\d{8,9}\b").unwrap());
static PHONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\+|00)\d{2}[\s-]?(?:\(0\))?[\s-]?\d(?:[\s-]?\d){6,11}|\b0\d(?:[\s-]?\d){8}\b|\b0\d{2,3}[\s-]\d{6,7}\b").unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b\d{1,2}[-./ ](?:\d{1,2}|jan|feb|mrt|mar|apr|mei|may|jun|jul|aug|sep|okt|oct|nov|dec)[a-z]*\.?[-./ ]\d{2,4}\b|\b\d{4}-\d{2}-\d{2}\b").unwrap()
});
static BIRTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)geboren|geboorte|geb\.|date of birth|birth ?date|\bborn\b|\bdob\b").unwrap());

/// The 11-test of a Dutch citizen service number.
pub fn bsn_ok(digits: &str) -> bool {
    let d: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    let d = match d.len() {
        9 => d,
        8 => [vec![0], d].concat(),
        _ => return false,
    };
    if d.iter().all(|x| *x == 0) {
        return false;
    }
    let sum: i64 = d.iter().take(8).enumerate().map(|(i, x)| (9 - i as i64) * *x as i64).sum::<i64>() - d[8] as i64;
    sum % 11 == 0
}

/// The mod-97 checksum of an IBAN.
pub fn iban_ok(s: &str) -> bool {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&s.len()) || !s.is_char_boundary(4) {
        return false;
    }
    let moved = format!("{}{}", &s[4..], &s[..4]);
    let mut rem = 0u32;
    for c in moved.chars() {
        let v = match c {
            '0'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => c as u32 - 'A' as u32 + 10,
            _ => return false,
        };
        for digit in if v >= 10 { vec![v / 10, v % 10] } else { vec![v] } {
            rem = (rem * 10 + digit) % 97;
        }
    }
    rem == 1
}

/// Suggest boxes for sensitive text found in recognised words. `w × h` is the size of the image
/// the words were read from (the page as shown, after `turns` quarter turns).
pub fn suggest(words: &[Word], w: u32, h: u32, turns: u8) -> Vec<Redaction> {
    let mut lines: Vec<(u32, Vec<&Word>)> = Vec::new();
    for wd in words {
        match lines.iter_mut().find(|(l, _)| *l == wd.line) {
            Some((_, v)) => v.push(wd),
            None => lines.push((wd.line, vec![wd])),
        }
    }
    let mut out = Vec::new();
    let mut birth_next_line = false;
    for (_, line) in &lines {
        // The line as text, remembering where each word starts and ends.
        let mut text = String::new();
        let mut spans = Vec::new();
        for wd in line {
            if !text.is_empty() {
                text.push(' ');
            }
            let start = text.len();
            text.push_str(&wd.text);
            spans.push((start, text.len()));
        }
        let mut found: Vec<(usize, usize, RedactKind)> = Vec::new();
        let taken = |found: &Vec<(usize, usize, RedactKind)>, a: usize, b: usize| found.iter().any(|&(s, e, _)| a < e && s < b);
        for m in EMAIL.find_iter(&text) {
            found.push((m.start(), m.end(), RedactKind::Email));
        }
        for m in IBAN.find_iter(&text) {
            if iban_ok(m.as_str()) && !taken(&found, m.start(), m.end()) {
                found.push((m.start(), m.end(), RedactKind::Iban));
            }
        }
        for m in BSN.find_iter(&text) {
            if bsn_ok(m.as_str()) && !taken(&found, m.start(), m.end()) {
                found.push((m.start(), m.end(), RedactKind::Bsn));
            }
        }
        let birth_here = BIRTH.is_match(&text);
        if birth_here || birth_next_line {
            let mut any = false;
            for m in DATE.find_iter(&text) {
                if !taken(&found, m.start(), m.end()) {
                    found.push((m.start(), m.end(), RedactKind::BirthDate));
                    any = true;
                }
            }
            // "Date of birth:" alone on a line: the date is on the next one.
            birth_next_line = birth_here && !any;
        }
        for m in PHONE.find_iter(&text) {
            let digits = m.as_str().chars().filter(char::is_ascii_digit).count();
            if (9..=15).contains(&digits) && !taken(&found, m.start(), m.end()) {
                found.push((m.start(), m.end(), RedactKind::Phone));
            }
        }
        for (a, b, kind) in found {
            let hit: Vec<&Word> = line.iter().zip(&spans).filter(|(_, (s, e))| *s < b && a < *e).map(|(wd, _)| *wd).collect();
            let Some(first) = hit.first() else { continue };
            let (mut x0, mut y0, mut x1, mut y1) = (first.left, first.top, first.left + first.width, first.top + first.height);
            for wd in &hit {
                x0 = x0.min(wd.left);
                y0 = y0.min(wd.top);
                x1 = x1.max(wd.left + wd.width);
                y1 = y1.max(wd.top + wd.height);
            }
            let pad = (y1 - y0) as f32 * PAD;
            let (bx, by) = ((x0 as f32 - pad).max(0.0), (y0 as f32 - pad).max(0.0));
            let (bw, bh) = ((x1 as f32 + pad).min(w as f32) - bx, (y1 as f32 + pad).min(h as f32) - by);
            let (x, y, width, height) = unturn(bx, by, bw, bh, w as f32, h as f32, turns);
            out.push(Redaction { id: Uuid::new_v4(), x, y, width, height, kind, text: Some(text[a..b].to_string()) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: u32, y: u32, words: &[&str]) -> Vec<Word> {
        let mut x = 10;
        words
            .iter()
            .map(|t| {
                let w = Word { text: t.to_string(), left: x, top: y, width: t.len() as u32 * 10, height: 20, line: n };
                x += t.len() as u32 * 10 + 10;
                w
            })
            .collect()
    }

    #[test]
    fn checksums() {
        assert!(bsn_ok("111222333"));
        assert!(bsn_ok("1112.22.333"));
        assert!(!bsn_ok("111222334"));
        assert!(!bsn_ok("000000000"));
        assert!(iban_ok("NL91 ABNA 0417 1643 00"));
        assert!(iban_ok("GB82WEST12345698765432"));
        assert!(!iban_ok("NL91 ABNA 0417 1643 01"));
    }

    #[test]
    fn finds_each_kind_and_skips_lookalikes() {
        let mut words = Vec::new();
        words.extend(line(1, 10, &["BSN:", "1112.22.333"]));
        words.extend(line(2, 40, &["IBAN", "NL91", "ABNA", "0417", "1643", "00"]));
        words.extend(line(3, 70, &["Mail", "j.jansen@example.nl", "or", "call", "06-12345678"]));
        words.extend(line(4, 100, &["Geboortedatum:", "12-03-1984"]));
        words.extend(line(5, 130, &["Invoice", "123456789", "dated", "01-02-2026"]));
        let s = suggest(&words, 1000, 400, 0);
        let kinds: Vec<_> = s.iter().map(|r| (r.kind, r.text.clone().unwrap())).collect();
        assert!(kinds.contains(&(RedactKind::Bsn, "1112.22.333".into())), "{kinds:?}");
        assert!(kinds.contains(&(RedactKind::Iban, "NL91 ABNA 0417 1643 00".into())), "{kinds:?}");
        assert!(kinds.contains(&(RedactKind::Email, "j.jansen@example.nl".into())), "{kinds:?}");
        assert!(kinds.contains(&(RedactKind::Phone, "06-12345678".into())), "{kinds:?}");
        assert!(kinds.contains(&(RedactKind::BirthDate, "12-03-1984".into())), "{kinds:?}");
        // An invoice number that fails the 11-test and a date that isn't a birth date stay.
        assert!(!kinds.iter().any(|(_, t)| t == "123456789" || t == "01-02-2026"), "{kinds:?}");
        // The IBAN box covers all five words of the number, and not the label.
        let iban = s.iter().find(|r| r.kind == RedactKind::Iban).unwrap();
        assert!(iban.x > 50.0 / 1000.0 && iban.x + iban.width > 0.25);
    }

    #[test]
    fn boxes_follow_turns_and_crops() {
        let r = Redaction { id: Uuid::nil(), x: 0.1, y: 0.2, width: 0.3, height: 0.1, kind: RedactKind::Manual, text: None };
        for t in 0..4u8 {
            let (x, y, w, h) = turned_px(&r, 200.0, 100.0, t);
            let back = unturn(x, y, w, h, 200.0, 100.0, t);
            assert!((back.0 - 0.1).abs() < 1e-4 && (back.1 - 0.2).abs() < 1e-4 && (back.2 - 0.3).abs() < 1e-4, "turn {t}: {back:?}");
        }
        // Cropping away the left half moves the box left and makes it wider in fractions.
        let mut v = vec![Redaction { x: 0.6, ..r.clone() }];
        let crop = PageEdits { crop: Some(CropRect { x: 0.5, y: 0.0, width: 0.5, height: 1.0 }), ..Default::default() };
        refit(&mut v, &PageEdits::default(), &crop, 200.0, 100.0);
        assert!((v[0].x - 0.2).abs() < 1e-4 && (v[0].width - 0.6).abs() < 1e-4);
    }

    /// A red mark under a box never shows, however the tilt and crop change afterwards.
    #[test]
    fn a_box_keeps_covering_its_mark_after_tilt_and_crop() {
        use crate::imaging::edit::apply_edits;
        use image::{DynamicImage, Rgb, RgbImage};
        let mut raw = RgbImage::from_pixel(800, 600, Rgb([255, 255, 255]));
        // A mark near a corner, where turning moves things the most.
        for y in 500..530 {
            for x in 640..760 {
                raw.put_pixel(x, y, Rgb([220, 0, 0]));
            }
        }
        let raw = DynamicImage::ImageRgb8(raw);
        let red = |img: &DynamicImage| img.to_rgb8().pixels().filter(|p| p.0[0] > 150 && p.0[1] < 90).count();
        let first = PageEdits { deskew_deg: 1.0, ..Default::default() };
        // The box drawn on the page as shown: find where the mark is.
        let shown = apply_edits(&raw, &first);
        assert!(red(&shown) > 1000);
        let rgb = shown.to_rgb8();
        let hits: Vec<(u32, u32)> = rgb.enumerate_pixels().filter(|(_, _, p)| p.0[0] > 150 && p.0[1] < 90).map(|(x, y, _)| (x, y)).collect();
        let (x0, x1) = (hits.iter().map(|p| p.0).min().unwrap(), hits.iter().map(|p| p.0).max().unwrap());
        let (y0, y1) = (hits.iter().map(|p| p.1).min().unwrap(), hits.iter().map(|p| p.1).max().unwrap());
        let boxed = Redaction {
            id: Uuid::nil(),
            x: (x0 as f32 - 2.0) / 800.0,
            y: (y0 as f32 - 2.0) / 600.0,
            width: (x1 - x0 + 5) as f32 / 800.0,
            height: (y1 - y0 + 5) as f32 / 600.0,
            kind: RedactKind::Manual,
            text: None,
        };
        let mut prev = PageEdits { redactions: vec![boxed], ..first };
        assert_eq!(red(&apply_edits(&raw, &prev)), 0);
        for (deg, crop) in [(-4.0, None), (6.5, Some(CropRect { x: 0.2, y: 0.1, width: 0.75, height: 0.85 })), (0.0, Some(CropRect { x: 0.3, y: 0.3, width: 0.69, height: 0.69 }))] {
            let mut next = PageEdits { deskew_deg: deg, crop, ..prev.clone() };
            let target = next.clone();
            refit(&mut next.redactions, &prev, &target, 800.0, 600.0);
            assert_eq!(red(&apply_edits(&raw, &next)), 0, "mark showed at {deg}° {crop:?}");
            prev = next;
        }
    }
}
