//! A small PDF writer for scanned pages: one image per page, optional invisible text (so the PDF
//! can be searched and copied from) and bookmarks.

use fax::{Color, VecWriter, encoder::Encoder};
use image::{DynamicImage, GrayImage, codecs::jpeg::JpegEncoder};
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::TextRenderingMode;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use crate::imaging::ocr::Word;
use crate::model::PdfCompression;
use crate::{Error, Result};

/// One encoded page image.
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub gray: bool,
    pub bits: u8,
    pub filter: Filter,
    pub data: Vec<u8>,
    /// CCITT only.
    pub ccitt: bool,
}

/// A page ready to be written.
pub struct PdfPage {
    pub image: PageImage,
    /// Page size in points.
    pub size_pt: (f32, f32),
    /// Text found on the page, in image pixels.
    pub words: Vec<Word>,
}

/// Otsu's threshold: the grey level that best splits ink from paper.
pub fn otsu(img: &GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for p in img.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist.iter().enumerate().map(|(i, &n)| i as f64 * n as f64).sum();
    let (mut sum_b, mut w_b, mut best, mut best_t) = (0.0, 0u64, 0.0, 128u8);
    for (t, &n) in hist.iter().enumerate() {
        w_b += n;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as f64 * n as f64;
        let (m_b, m_f) = (sum_b / w_b as f64, (sum - sum_b) / w_f as f64);
        let between = w_b as f64 * w_f as f64 * (m_b - m_f).powi(2);
        if between > best {
            best = between;
            best_t = t as u8;
        }
    }
    best_t
}

/// Encode a page image for the PDF.
pub fn encode(img: &DynamicImage, gray: bool, compression: PdfCompression, quality: u8) -> Result<PageImage> {
    let (width, height) = (img.width(), img.height());
    match compression {
        PdfCompression::Jpeg => {
            let mut data = Vec::new();
            let enc = JpegEncoder::new_with_quality(&mut data, quality.clamp(1, 100));
            if gray { img.to_luma8().write_with_encoder(enc)? } else { img.to_rgb8().write_with_encoder(enc)? }
            Ok(PageImage { width, height, gray, bits: 8, filter: Filter::DctDecode, data, ccitt: false })
        }
        PdfCompression::Lossless => {
            let raw = if gray { img.to_luma8().into_raw() } else { img.to_rgb8().into_raw() };
            Ok(PageImage { width, height, gray, bits: 8, filter: Filter::FlateDecode, data: compress_to_vec_zlib(&raw, 6), ccitt: false })
        }
        PdfCompression::Ccitt => {
            let g = img.to_luma8();
            let t = otsu(&g);
            let mut enc = Encoder::new(VecWriter::new());
            for y in 0..height {
                let row = (0..width).map(|x| if g.get_pixel(x, y).0[0] <= t { Color::Black } else { Color::White });
                enc.encode_line(row, width).map_err(|_| Error::Invalid("fax encoding failed".into()))?;
            }
            let data = enc.finish().map_err(|_| Error::Invalid("fax encoding failed".into()))?.finish();
            Ok(PageImage { width, height, gray: true, bits: 1, filter: Filter::CcittFaxDecode, data, ccitt: true })
        }
    }
}

/// Text in the PDF's standard font encoding; characters it can't show become "?" (they are
/// invisible, only there for search and copy).
fn win_ansi(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) < 256 && !c.is_control() { c as u8 } else { b'?' }).collect()
}

/// Where the image sits on the page (points): fitted and centred.
fn placement(img: &PageImage, (pw, ph): (f32, f32)) -> (f32, f32, f32, f32) {
    let s = (pw / img.width as f32).min(ph / img.height as f32);
    let (w, h) = (img.width as f32 * s, img.height as f32 * s);
    ((pw - w) / 2.0, (ph - h) / 2.0, w, h)
}

/// Write a whole PDF. `outline` = (title, index of the first page) per bookmark.
pub fn write(pages: &[PdfPage], outline: &[(String, usize)], title: &str, producer: &str) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let (catalog, tree, info, font) = (alloc(), alloc(), alloc(), alloc());
    let ids: Vec<(Ref, Ref, Ref)> = pages.iter().map(|_| (alloc(), alloc(), alloc())).collect();
    let outline_root = (!outline.is_empty()).then(&mut alloc);
    let items: Vec<Ref> = outline.iter().map(|_| alloc()).collect();

    let mut cat = pdf.catalog(catalog);
    cat.pages(tree);
    if let Some(root) = outline_root {
        cat.outlines(root);
        cat.pair(Name(b"PageMode"), Name(b"UseOutlines"));
    }
    cat.finish();
    pdf.pages(tree).kids(ids.iter().map(|i| i.0)).count(pages.len() as i32);
    let mut di = pdf.document_info(info);
    di.title(TextStr(title)).producer(TextStr(producer));
    di.finish();
    pdf.type1_font(font).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));

    for (p, &(page_id, content_id, image_id)) in pages.iter().zip(&ids) {
        let (pw, ph) = p.size_pt;
        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, pw, ph)).parent(tree).contents(content_id);
        let mut res = page.resources();
        res.x_objects().pair(Name(b"Im0"), image_id);
        if !p.words.is_empty() {
            res.fonts().pair(Name(b"F1"), font);
        }
        res.finish();
        page.finish();

        let img = &p.image;
        let mut x = pdf.image_xobject(image_id, &img.data);
        x.filter(img.filter);
        x.width(img.width as i32).height(img.height as i32).bits_per_component(img.bits as i32);
        if img.gray { x.color_space().device_gray() } else { x.color_space().device_rgb() };
        if img.ccitt {
            x.decode_parms().k(-1).columns(img.width as i32).rows(img.height as i32);
        }
        x.finish();

        let (ox, oy, dw, dh) = placement(img, p.size_pt);
        let mut c = Content::new();
        c.save_state().transform([dw, 0.0, 0.0, dh, ox, oy]).x_object(Name(b"Im0")).restore_state();
        if !p.words.is_empty() {
            let s = dw / img.width as f32;
            c.begin_text().set_text_rendering_mode(TextRenderingMode::Invisible);
            for w in &p.words {
                let size = (w.height as f32 * s).max(1.0);
                let text = win_ansi(&w.text);
                // Helvetica averages about half an em per character: stretch to the word's box.
                let natural = 0.5 * size * text.len().max(1) as f32;
                let x = ox + w.left as f32 * s;
                let y = oy + dh - (w.top + w.height) as f32 * s + 0.2 * size;
                c.set_font(Name(b"F1"), size)
                    .set_horizontal_scaling((w.width as f32 * s / natural * 100.0).clamp(10.0, 1000.0))
                    .set_text_matrix([1.0, 0.0, 0.0, 1.0, x, y])
                    .show(Str(&text));
            }
            c.end_text();
        }
        pdf.stream(content_id, &c.finish());
    }

    if let Some(root) = outline_root {
        pdf.outline(root).first(items[0]).last(*items.last().unwrap()).count(items.len() as i32);
        for (i, ((t, first), &id)) in outline.iter().zip(&items).enumerate() {
            let mut it = pdf.outline_item(id);
            it.title(TextStr(t)).parent(root);
            if i > 0 {
                it.prev(items[i - 1]);
            }
            if let Some(n) = items.get(i + 1) {
                it.next(*n);
            }
            it.dest().page(ids[(*first).min(ids.len() - 1)].0).xyz(0.0, pages[*first].size_pt.1, None);
            it.finish();
        }
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgb, RgbImage};

    fn sample() -> DynamicImage {
        let mut img = RgbImage::from_pixel(64, 40, Rgb([245, 244, 240]));
        for x in 8..56 {
            img.put_pixel(x, 20, Rgb([20, 20, 30]));
        }
        DynamicImage::ImageRgb8(img)
    }

    #[test]
    fn writes_a_pdf_with_every_compression() {
        for c in [PdfCompression::Jpeg, PdfCompression::Lossless, PdfCompression::Ccitt] {
            let image = encode(&sample(), false, c, 80).unwrap();
            let words = vec![Word { text: "Total €".into(), left: 8, top: 12, width: 40, height: 10, line: 1 }];
            let pages = vec![PdfPage { image, size_pt: (200.0, 125.0), words }, PdfPage { image: encode(&sample(), true, c, 80).unwrap(), size_pt: (200.0, 125.0), words: vec![] }];
            let bytes = write(&pages, &[("Receipts".into(), 0), ("Letters".into(), 1)], "Scans", "Scannix test");
            let text = String::from_utf8_lossy(&bytes);
            assert!(bytes.starts_with(b"%PDF-"), "{c:?}");
            assert!(text.contains("/Count 2"));
            assert!(text.contains("Receipts") && text.contains("/Outlines"));
            assert!(text.contains("(Total ?)"), "unsupported characters are replaced");
            assert!(text.trim_end().ends_with("%%EOF"));
        }
    }

    #[test]
    fn otsu_splits_ink_from_paper() {
        let mut g = GrayImage::from_pixel(10, 10, Luma([230]));
        for x in 0..10 {
            g.put_pixel(x, 5, Luma([30]));
        }
        let t = otsu(&g);
        assert!((30..230).contains(&t));
    }
}
