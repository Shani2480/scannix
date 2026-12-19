//! Upper bounds for data that comes from a scanner. A scanner (or anything pretending to be one on
//! the network) decides sizes, counts and lengths; these keep one hostile answer from exhausting
//! memory or freezing the app. They are far above any real page: A3 at 1200 dpi is 14 000 × 19 800 px.

/// Longest side of a page, in pixels.
pub const MAX_SIDE_PX: u32 = 40_000;
/// Pixels in one page (≈ A3 at 1200 dpi with room to spare).
pub const MAX_PIXELS: u64 = 400_000_000;
/// Raw bytes of one page as the scanner sends it (16-bit colour of the largest page above fits).
pub const MAX_PAGE_BYTES: usize = 1 << 30;
/// Width / height ratio beyond which an image is not a page (a receipt is about 1:8).
pub const MAX_ASPECT: u32 = 40;
/// Pages in one scan job (a long feeder batch is a few hundred).
pub const MAX_PAGES_PER_JOB: usize = 5_000;
/// One XML document from a scanner (capabilities, status).
pub const MAX_XML_BYTES: usize = 4 << 20;
/// Element nesting in scanner XML.
pub const MAX_XML_DEPTH: usize = 64;
/// Elements in one scanner XML document.
pub const MAX_XML_NODES: usize = 100_000;

/// Whether a page of this size is acceptable.
pub fn page_size_ok(w: u64, h: u64) -> bool {
    w > 0
        && h > 0
        && w <= MAX_SIDE_PX as u64
        && h <= MAX_SIDE_PX as u64
        && w.saturating_mul(h) <= MAX_PIXELS
        && w.max(h) <= w.min(h).saturating_mul(MAX_ASPECT as u64)
}

/// Image decoding limits matching the above.
pub fn decode_limits() -> image::Limits {
    let mut l = image::Limits::default();
    l.max_image_width = Some(MAX_SIDE_PX);
    l.max_image_height = Some(MAX_SIDE_PX);
    l.max_alloc = Some(MAX_PAGE_BYTES as u64);
    l
}

/// Decode an image from scanner bytes with the limits above, and reject odd shapes.
pub fn decode_page(bytes: &[u8]) -> crate::Result<image::DynamicImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| crate::Error::Device(format!("the scanner sent an unreadable image ({e})")))?;
    r.limits(decode_limits());
    let img = r.decode().map_err(|e| crate::Error::Device(format!("the scanner sent an unreadable image ({e})")))?;
    if !page_size_ok(img.width() as u64, img.height() as u64) {
        return Err(crate::Error::Device(format!("the scanner sent an image of an impossible size ({} × {} px)", img.width(), img.height())));
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_sizes() {
        assert!(page_size_ok(2480, 3508));
        assert!(page_size_ok(14_000, 19_800));
        assert!(!page_size_ok(0, 100));
        assert!(!page_size_ok(1, 1_000_000));
        assert!(!page_size_ok(40_000, 40_000));
        assert!(!page_size_ok(100, 30_000)); // 1:300
    }

    #[test]
    fn decode_rejects_absurd_shapes() {
        let img = image::GrayImage::new(2, 500);
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(decode_page(&png).is_err());
        let ok = image::GrayImage::new(200, 300);
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(ok).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(decode_page(&png).is_ok());
    }
}
