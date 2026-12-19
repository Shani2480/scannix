//! Reading one page from SANE and turning its frames into an image.

use std::sync::atomic::{AtomicBool, Ordering};

use image::{DynamicImage, GrayImage, RgbImage};

use super::ffi::{self, Parameters};
use super::{OpenHandle, params, status_error};
use crate::{Error, Result, limits};

/// Reject image parameters that can't describe a real page, before allocating anything for them.
pub fn check_params(p: &Parameters) -> Result<()> {
    let bad = || Error::Device("the scanner described an impossible page".into());
    if p.pixels_per_line <= 0 || p.bytes_per_line <= 0 || !matches!(p.depth, 1 | 8 | 16) {
        return Err(bad());
    }
    let channels: i64 = if p.format == ffi::FRAME_RGB { 3 } else { 1 };
    let min_bpl = (p.pixels_per_line as i64 * channels * p.depth as i64 + 7) / 8;
    // A row may be padded, but not by more than a few times its real width.
    if (p.bytes_per_line as i64) < min_bpl || (p.bytes_per_line as i64) > min_bpl * 4 + 64 {
        return Err(bad());
    }
    let w = p.pixels_per_line as u64;
    if w > limits::MAX_SIDE_PX as u64 {
        return Err(bad());
    }
    if p.lines > 0 && !limits::page_size_ok(w, p.lines as u64) {
        return Err(bad());
    }
    Ok(())
}

/// Start, read every frame, and decode. Blocks; run on a blocking thread.
pub(crate) fn read_page(h: &OpenHandle, stop: &AtomicBool, progress: &mut dyn FnMut(f32)) -> Result<DynamicImage> {
    let mut frames: Vec<(Parameters, Vec<u8>)> = Vec::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(Error::Cancelled);
        }
        // SAFETY: valid handle owned by this job.
        let s = unsafe { (h.lib.start)(h.raw) };
        if s != ffi::STATUS_GOOD {
            return Err(status_error(&h.lib, s));
        }
        let p = params(h).map_err(|s| status_error(&h.lib, s))?;
        check_params(&p)?;
        let expected = if p.lines > 0 { (p.bytes_per_line as usize) * (p.lines as usize) } else { 0 };
        // Never more than a page can hold: the declared size (plus slack), or the hard cap when the
        // length is unknown.
        let cap = if expected > 0 { expected.saturating_add(expected / 8 + (1 << 16)).min(limits::MAX_PAGE_BYTES) } else { limits::MAX_PAGE_BYTES };
        let mut data = Vec::with_capacity(expected.clamp(1 << 16, 64 << 20));
        let mut buf = vec![0u8; 64 * 1024];
        // Three-pass scanners send R, G, B as separate frames.
        let passes = if matches!(p.format, ffi::FRAME_RED | ffi::FRAME_GREEN | ffi::FRAME_BLUE) { 3.0 } else { 1.0 };
        let done_before = frames.len() as f32;
        loop {
            let mut n: i32 = 0;
            // SAFETY: buf is writable for its length; n receives the count.
            let s = unsafe { (h.lib.read)(h.raw, buf.as_mut_ptr(), buf.len() as i32, &mut n) };
            match s {
                ffi::STATUS_GOOD => {
                    let n = (n.max(0) as usize).min(buf.len());
                    if data.len() + n > cap {
                        // SAFETY: valid handle; stops the device before we give up on it.
                        unsafe { (h.lib.cancel)(h.raw) };
                        return Err(Error::Device("the scanner sent more data than a page can hold".into()));
                    }
                    data.extend_from_slice(&buf[..n]);
                    let f = if expected > 0 {
                        data.len() as f32 / expected as f32
                    } else {
                        1.0 - 1.0 / (1.0 + data.len() as f32 / 4_000_000.0)
                    };
                    progress(((done_before + f.min(1.0)) / passes).min(1.0));
                }
                ffi::STATUS_EOF => break,
                ffi::STATUS_CANCELLED => return Err(Error::Cancelled),
                s => return Err(status_error(&h.lib, s)),
            }
            if stop.load(Ordering::SeqCst) {
                return Err(Error::Cancelled);
            }
        }
        let last = p.last_frame != 0;
        frames.push((p, data));
        if last || frames.len() >= 3 {
            break;
        }
    }
    decode_frames(&frames)
}

fn sample(row: &[u8], x: usize, channel: usize, channels: usize, depth: i32) -> u8 {
    match depth {
        1 => {
            let bit = x * channels + channel;
            // In SANE 1-bit data, 1 means black.
            if row.get(bit / 8).is_some_and(|b| b & (0x80 >> (bit % 8)) != 0) { 0 } else { 255 }
        }
        16 => {
            let i = (x * channels + channel) * 2;
            // Native byte order; keep the high byte.
            row.get(i..i + 2).map(|b| (u16::from_ne_bytes([b[0], b[1]]) >> 8) as u8).unwrap_or(0)
        }
        _ => row.get(x * channels + channel).copied().unwrap_or(0),
    }
}

/// Turn raw frames into an 8-bit image.
pub fn decode_frames(frames: &[(Parameters, Vec<u8>)]) -> Result<DynamicImage> {
    let (p, _) = frames.first().ok_or_else(|| Error::Device("the scanner sent no image".into()))?;
    check_params(p)?;
    let w = p.pixels_per_line.max(0) as usize;
    let bpl = p.bytes_per_line.max(1) as usize;
    // Never more rows than were actually received, whatever the driver declared.
    let lines_of = |p: &Parameters, d: &Vec<u8>| {
        let got = d.len() / bpl;
        if p.lines > 0 { (p.lines as usize).min(got) } else { got }
    };
    let h = frames.iter().map(|(p, d)| lines_of(p, d)).min().unwrap_or(0);
    if w == 0 || h == 0 {
        return Err(Error::Device("the scanner sent an empty image".into()));
    }
    if !limits::page_size_ok(w as u64, h as u64) {
        return Err(Error::Device("the scanner described an impossible page".into()));
    }
    let row = |d: &'_ [u8], y: usize| -> Vec<u8> { d.get(y * bpl..(y + 1) * bpl).map(<[u8]>::to_vec).unwrap_or_default() };
    match p.format {
        ffi::FRAME_GRAY => {
            let d = &frames[0].1;
            let mut img = GrayImage::new(w as u32, h as u32);
            for y in 0..h {
                let r = row(d, y);
                for x in 0..w {
                    img.put_pixel(x as u32, y as u32, image::Luma([sample(&r, x, 0, 1, p.depth)]));
                }
            }
            Ok(DynamicImage::ImageLuma8(img))
        }
        ffi::FRAME_RGB => {
            let d = &frames[0].1;
            let mut img = RgbImage::new(w as u32, h as u32);
            for y in 0..h {
                let r = row(d, y);
                for x in 0..w {
                    let px = [0, 1, 2].map(|c| sample(&r, x, c, 3, p.depth));
                    img.put_pixel(x as u32, y as u32, image::Rgb(px));
                }
            }
            Ok(DynamicImage::ImageRgb8(img))
        }
        ffi::FRAME_RED | ffi::FRAME_GREEN | ffi::FRAME_BLUE => {
            let mut img = RgbImage::new(w as u32, h as u32);
            for (fp, d) in frames {
                let c = match fp.format {
                    ffi::FRAME_RED => 0,
                    ffi::FRAME_GREEN => 1,
                    ffi::FRAME_BLUE => 2,
                    _ => continue,
                };
                for y in 0..h {
                    let r = row(d, y);
                    for x in 0..w {
                        img.get_pixel_mut(x as u32, y as u32).0[c] = sample(&r, x, 0, 1, fp.depth);
                    }
                }
            }
            Ok(DynamicImage::ImageRgb8(img))
        }
        f => Err(Error::Unsupported(format!("SANE frame format {f}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(format: i32, depth: i32, w: i32, bpl: i32, lines: i32) -> Parameters {
        Parameters { format, last_frame: 1, bytes_per_line: bpl, pixels_per_line: w, lines, depth }
    }

    #[test]
    fn lineart_bits_with_padding() {
        // 10 px wide → 2 bytes per line; 1 = black.
        let p = params(ffi::FRAME_GRAY, 1, 10, 2, 2);
        let img = decode_frames(&[(p, vec![0b1000_0000, 0b0100_0000, 0, 0])]).unwrap().to_luma8();
        assert_eq!(img.get_pixel(0, 0).0[0], 0);
        assert_eq!(img.get_pixel(1, 0).0[0], 255);
        assert_eq!(img.get_pixel(9, 0).0[0], 0);
        assert_eq!(img.get_pixel(0, 1).0[0], 255);
    }

    #[test]
    fn sixteen_bit_rgb_and_unknown_line_count() {
        let px = |v: u16| v.to_ne_bytes();
        let mut d = Vec::new();
        for _ in 0..3 {
            d.extend(px(0xFF00));
            d.extend(px(0x8000));
            d.extend(px(0x0100));
        }
        let p = params(ffi::FRAME_RGB, 16, 1, 6, -1);
        let img = decode_frames(&[(p, d)]).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (1, 3));
        assert_eq!(img.get_pixel(0, 2).0, [0xFF, 0x80, 0x01]);
    }

    #[test]
    fn three_pass_frames_combine() {
        let f = |fmt, v| (Parameters { last_frame: (fmt == ffi::FRAME_BLUE) as i32, ..params(fmt, 8, 2, 2, 1) }, vec![v, v]);
        let img = decode_frames(&[f(ffi::FRAME_RED, 10), f(ffi::FRAME_GREEN, 20), f(ffi::FRAME_BLUE, 30)]).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(1, 0).0, [10, 20, 30]);
    }
}
