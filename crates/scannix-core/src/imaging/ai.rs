//! Opt-in AI photo restore: a crack and scratch detector (from Microsoft's "Bringing Old Photos
//! Back to Life", MIT) and MI-GAN fill (Picsart AI Research, MIT), run with ONNX Runtime on the
//! CPU.
//!
//! The models aren't part of the app. The user downloads them once (about 100 MB) from Scannix's
//! own GitHub release. Each file's SHA-256 is pinned here and checked after the download and
//! again on every load, from the same bytes the runtime then reads. Nothing is sent anywhere:
//! photos never leave the computer, and the runtime's telemetry is switched off.
//!
//! The work runs on a copy at most `FILL_LONG` px on its long side, and results are cached (the
//! detection per picture, the fill per tile), so a brush stroke only redoes the tiles it touches.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use futures_util::StreamExt;
use image::{GrayImage, Luma, RgbImage, imageops};
use ort::session::Session;
use ort::value::Tensor;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result};

/// One model file of the download.
#[derive(Debug, Clone, Copy)]
pub struct ModelFile {
    pub name: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

pub const DETECTOR: ModelFile = ModelFile { name: "scratch_detector.onnx", sha256: "1721280deafd9e8758a4d4abdad61416b14c0ff84cb8b8e45f734e0ed927f0ab", bytes: 75_378_888 };
pub const FILL: ModelFile = ModelFile { name: "migan_pipeline_v2.onnx", sha256: "6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b", bytes: 28_079_181 };
pub const FILES: [ModelFile; 2] = [DETECTOR, FILL];
/// Where the files are published (Scannix's own release; only GitHub hosts are followed).
pub const BASE_URL: &str = "https://github.com/Shani2480/scannix/releases/download/models-v1/";

/// Total download size.
pub fn download_bytes() -> u64 {
    FILES.iter().map(|f| f.bytes).sum()
}

/// The detector looks at a grey copy this size on its short side, as Microsoft's own code does.
const DETECT_SHORT: f32 = 256.0;
/// Fill works on a copy at most this long; the result is scaled back into the holes only.
const FILL_LONG: u32 = 1280;
const TILE: u32 = 512;
const OVERLAP: u32 = 64;
const TILE_CACHE: usize = 96;

struct Models {
    detector: Mutex<Session>,
    fill: Mutex<Session>,
    detections: Mutex<Cache<GrayImage>>,
    tiles: Mutex<Cache<RgbImage>>,
}

struct Cache<T> {
    map: HashMap<u64, T>,
    order: VecDeque<u64>,
    cap: usize,
}

impl<T: Clone> Cache<T> {
    fn new(cap: usize) -> Self {
        Self { map: HashMap::new(), order: VecDeque::new(), cap }
    }
    fn get(&self, k: u64) -> Option<T> {
        self.map.get(&k).cloned()
    }
    fn put(&mut self, k: u64, v: T) {
        if self.map.insert(k, v).is_none() {
            self.order.push_back(k);
        }
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

static LOADED: RwLock<Option<Arc<Models>>> = RwLock::new(None);
static ENV: OnceLock<std::result::Result<ort::environment::Environment, String>> = OnceLock::new();

fn env() -> Result<&'static ort::environment::Environment> {
    ENV.get_or_init(|| ort::init().with_name("scannix").with_telemetry(false).build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| Error::Unsupported(format!("the AI runtime didn't start: {e}")))
}

fn ai_err(e: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("AI restore: {e}"))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The models are on disk (right sizes; the fingerprint is checked when they're loaded).
pub fn installed(dir: &Path) -> bool {
    FILES.iter().all(|f| std::fs::metadata(dir.join(f.name)).is_ok_and(|m| m.len() == f.bytes))
}

/// Read a model file and check its fingerprint; the runtime gets exactly these bytes.
fn read_verified(dir: &Path, f: &ModelFile) -> Result<Vec<u8>> {
    let bytes = std::fs::read(dir.join(f.name))?;
    if bytes.len() as u64 != f.bytes || hex(&Sha256::digest(&bytes)) != f.sha256 {
        return Err(Error::Invalid(format!("{} doesn't match the published model; download it again", f.name)));
    }
    Ok(bytes)
}

fn session(bytes: &[u8]) -> Result<Session> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    Session::builder(env()?)
        .map_err(ai_err)?
        .with_intra_threads(threads)
        .map_err(ai_err)?
        .commit_from_memory(bytes)
        .map_err(ai_err)
}

/// Load the models (blocking: reads ~100 MB and checks them).
pub fn load(dir: &Path) -> Result<()> {
    let detector = session(&read_verified(dir, &DETECTOR)?)?;
    let fill = session(&read_verified(dir, &FILL)?)?;
    let models = Models { detector: Mutex::new(detector), fill: Mutex::new(fill), detections: Mutex::new(Cache::new(16)), tiles: Mutex::new(Cache::new(TILE_CACHE)) };
    *LOADED.write().unwrap() = Some(Arc::new(models));
    Ok(())
}

/// Forget the loaded models (after turning AI restore off or removing the files).
pub fn unload() {
    *LOADED.write().unwrap() = None;
}

pub fn ready() -> bool {
    LOADED.read().unwrap().is_some()
}

fn models() -> Option<Arc<Models>> {
    LOADED.read().unwrap().clone()
}

/// Download both files into `dir` (each checked before it replaces anything), reporting
/// `(done, total)` bytes.
pub async fn download(dir: &Path, progress: impl Fn(u64, u64), cancel: CancellationToken) -> Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30 * 60))
        .redirect(reqwest::redirect::Policy::custom(|a| {
            // github.com sends release files on to its download host; nowhere else.
            let ok = a.url().scheme() == "https" && a.url().host_str().is_some_and(|h| h == "github.com" || h.ends_with(".githubusercontent.com"));
            if ok && a.previous().len() < 5 { a.follow() } else { a.stop() }
        }))
        .build()
        .map_err(|e| Error::Device(e.to_string()))?;
    let total = download_bytes();
    let mut done = 0u64;
    for f in FILES {
        let path = dir.join(f.name);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == f.bytes) && read_verified(dir, &f).is_ok() {
            done += f.bytes;
            progress(done, total);
            continue;
        }
        let part = dir.join(format!("{}.part", f.name));
        let r = client.get(format!("{BASE_URL}{}", f.name)).send().await.map_err(|e| Error::Device(format!("couldn't download the models: {e}")))?;
        if !r.status().is_success() {
            return Err(Error::Device(format!("couldn't download the models (server said {})", r.status())));
        }
        let mut out = tokio::fs::File::create(&part).await?;
        let mut hasher = Sha256::new();
        let mut got = 0u64;
        let mut stream = r.bytes_stream();
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => {
                    drop(out);
                    let _ = tokio::fs::remove_file(&part).await;
                    return Err(Error::Cancelled);
                }
                c = stream.next() => c,
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk.map_err(|e| Error::Device(format!("the download broke off: {e}")))?;
            got += chunk.len() as u64;
            if got > f.bytes {
                break;
            }
            hasher.update(&chunk);
            out.write_all(&chunk).await?;
            progress(done + got, total);
        }
        out.flush().await?;
        drop(out);
        if got != f.bytes || hex(&hasher.finalize()) != f.sha256 {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(Error::Invalid(format!("{} didn't arrive intact; try again", f.name)));
        }
        tokio::fs::rename(&part, &path).await?;
        done += f.bytes;
    }
    Ok(())
}

/// Delete the downloaded models.
pub fn remove(dir: &Path) -> Result<()> {
    unload();
    for f in FILES {
        for p in [dir.join(f.name), dir.join(format!("{}.part", f.name))] {
            if p.exists() {
                std::fs::remove_file(p)?;
            }
        }
    }
    Ok(())
}

/// The models' folder under the app's data folder.
pub fn dir_in(app_data: &Path) -> PathBuf {
    app_data.join("models")
}

fn key(parts: &[&[u8]], extra: u64) -> u64 {
    let mut h = DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    extra.hash(&mut h);
    h.finish()
}

/// Cracks and scratches (255) at `img`'s size, for `strength` 0 … 1; `None` without the models.
pub fn detect(img: &RgbImage, strength: f32) -> Option<GrayImage> {
    let m = models()?;
    let (w, h) = img.dimensions();
    let k = DETECT_SHORT / w.min(h) as f32;
    let (sw, sh) = (((w as f32 * k / 16.0).round() as u32 * 16).max(16), ((h as f32 * k / 16.0).round() as u32 * 16).max(16));
    let gray = imageops::resize(&image::DynamicImage::ImageRgb8(img.clone()).to_luma8(), sw, sh, imageops::FilterType::CatmullRom);
    let ck = key(&[gray.as_raw()], 0);
    let cached = m.detections.lock().unwrap().get(ck);
    let prob = match cached {
        Some(p) => p,
        None => {
            let input: Vec<f32> = gray.as_raw().iter().map(|&v| v as f32 / 127.5 - 1.0).collect();
            let tensor = Tensor::from_array(([1usize, 1, sh as usize, sw as usize], input)).ok()?;
            let mut s = m.detector.lock().unwrap();
            let out = s.run(ort::inputs!["gray" => tensor]).ok()?;
            let (_, p) = out["scratch"].try_extract_tensor::<f32>().ok()?;
            let p = GrayImage::from_raw(sw, sh, p.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect())?;
            m.detections.lock().unwrap().put(ck, p.clone());
            p
        }
    };
    // Microsoft's cut-off is 0.4; "How closely to look" moves it.
    let cut = ((0.6 - 0.3 * strength.clamp(0.0, 1.0)) * 255.0) as u8;
    let up = imageops::resize(&prob, w, h, imageops::FilterType::Triangle);
    let margin = (w.min(h) as f32 * 0.015) as u32;
    let mask = GrayImage::from_fn(w, h, |x, y| {
        let edge = x < margin || y < margin || x + margin >= w || y + margin >= h;
        Luma([if !edge && up.get_pixel(x, y).0[0] >= cut { 255 } else { 0 }])
    });
    let mask = drop_straight_edges(mask);
    // The map is coarse (worked out at DETECT_SHORT): grow by about half its pixel, plus one.
    let grow = ((w.min(h) as f32 / DETECT_SHORT * 0.6).round() as u8 + 1).clamp(1, 12);
    Some(imageproc::morphology::dilate(&mask, imageproc::distance_transform::Norm::LInf, grow))
}

/// Long, perfectly horizontal or vertical lines are the borders of a print or of a picture on it,
/// not cracks (straight scratches are left to the classic finder).
fn drop_straight_edges(mask: GrayImage) -> GrayImage {
    use imageproc::region_labelling::{Connectivity, connected_components};
    let (w, h) = mask.dimensions();
    let labels = connected_components(&mask, Connectivity::Eight, Luma([0u8]));
    let n = labels.pixels().map(|p| p.0[0]).max().unwrap_or(0) as usize;
    let mut boxes = vec![(u32::MAX, u32::MAX, 0u32, 0u32); n + 1];
    for (x, y, p) in labels.enumerate_pixels() {
        let b = &mut boxes[p.0[0] as usize];
        *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    }
    let short = w.min(h) as f32;
    let drop: Vec<bool> = boxes
        .iter()
        .map(|&(x0, y0, x1, y1)| {
            if x0 > x1 {
                return false;
            }
            let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
            bw.max(bh) >= short * 0.04 && bw.min(bh) <= (short * 0.02).max(4.0)
        })
        .collect();
    GrayImage::from_fn(w, h, |x, y| {
        let l = labels.get_pixel(x, y).0[0] as usize;
        Luma([if l > 0 && !drop[l] { mask.get_pixel(x, y).0[0] } else { 0 }])
    })
}

/// Fill the holes (mask > 0) with MI-GAN; `false` without the models (or on a runtime error).
pub fn fill(img: &mut RgbImage, mask: &GrayImage) -> bool {
    let Some(m) = models() else { return false };
    let (w, h) = img.dimensions();
    let k = (FILL_LONG as f32 / w.max(h) as f32).min(1.0);
    let (ww, wh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    let mut work = if k < 1.0 { imageops::resize(img, ww, wh, imageops::FilterType::Triangle) } else { img.clone() };
    // A hole at work size wherever any of its pixels was a hole.
    let wmask = if k < 1.0 {
        let s = imageops::resize(mask, ww, wh, imageops::FilterType::Triangle);
        let m = GrayImage::from_fn(ww, wh, |x, y| Luma([if s.get_pixel(x, y).0[0] > 8 { 255 } else { 0 }]));
        // Resizing smears a bright scratch into the pixels around it: take those too.
        imageproc::morphology::dilate(&m, imageproc::distance_transform::Norm::LInf, 2)
    } else {
        mask.clone()
    };
    // MI-GAN blends the rim of each hole with what was there: give it a smooth fill to blend
    // with, not the bright scratch itself.
    super::restore::fill(&mut work, &wmask);
    let base = work.clone();
    let starts = |len: u32| -> Vec<u32> {
        if len <= TILE {
            return vec![0];
        }
        let mut v: Vec<u32> = (0..).map(|i| i * (TILE - OVERLAP)).take_while(|s| s + TILE < len).collect();
        v.push(len - TILE);
        v
    };
    for ty in starts(wh) {
        for tx in starts(ww) {
            let (tw, th) = (TILE.min(ww - tx), TILE.min(wh - ty));
            let tmask = imageops::crop_imm(&wmask, tx, ty, tw, th).to_image();
            if !tmask.pixels().any(|p| p.0[0] > 0) {
                continue;
            }
            let tile = imageops::crop_imm(&work, tx, ty, tw, th).to_image();
            let ck = key(&[tile.as_raw(), tmask.as_raw()], 1);
            let cached = m.tiles.lock().unwrap().get(ck);
            let filled = match cached {
                Some(t) => t,
                None => match run_fill(&m, &tile, &tmask) {
                    Some(t) => {
                        m.tiles.lock().unwrap().put(ck, t.clone());
                        t
                    }
                    None => return false,
                },
            };
            for (x, y, p) in tmask.enumerate_pixels() {
                if p.0[0] > 0 {
                    work.put_pixel(tx + x, ty + y, *filled.get_pixel(x, y));
                }
            }
        }
    }
    match_base(&mut work, &base, &wmask);
    let back = if k < 1.0 { imageops::resize(&work, w, h, imageops::FilterType::CatmullRom) } else { work };
    for (x, y, p) in mask.enumerate_pixels() {
        if p.0[0] > 0 {
            img.put_pixel(x, y, *back.get_pixel(x, y));
        }
    }
    true
}

/// Keep MI-GAN's detail but take each hole's base colour from the smooth fill: subtract the
/// local average (over hole pixels only) of how far MI-GAN strayed from it. Thin holes then
/// show no seam of a slightly different shade.
fn match_base(out: &mut RgbImage, base: &RgbImage, mask: &GrayImage) {
    const R: i64 = 6;
    let (w, h) = (out.width() as i64, out.height() as i64);
    let stride = (w + 1) as usize;
    // Integral images of the hole count and of the difference per channel.
    let mut cnt = vec![0f64; stride * (h as usize + 1)];
    let mut sum = vec![[0f64; 3]; stride * (h as usize + 1)];
    for y in 0..h {
        let (mut rc, mut rs) = (0f64, [0f64; 3]);
        for x in 0..w {
            if mask.get_pixel(x as u32, y as u32).0[0] > 0 {
                rc += 1.0;
                let (o, b) = (out.get_pixel(x as u32, y as u32).0, base.get_pixel(x as u32, y as u32).0);
                for c in 0..3 {
                    rs[c] += o[c] as f64 - b[c] as f64;
                }
            }
            let i = (y as usize + 1) * stride + x as usize + 1;
            let up = y as usize * stride + x as usize + 1;
            cnt[i] = cnt[up] + rc;
            for c in 0..3 {
                sum[i][c] = sum[up][c] + rs[c];
            }
        }
    }
    let at = |x: i64, y: i64| y as usize * stride + x as usize;
    for y in 0..h {
        for x in 0..w {
            if mask.get_pixel(x as u32, y as u32).0[0] == 0 {
                continue;
            }
            let (x0, y0, x1, y1) = ((x - R).max(0), (y - R).max(0), (x + R + 1).min(w), (y + R + 1).min(h));
            let n = cnt[at(x1, y1)] - cnt[at(x0, y1)] - cnt[at(x1, y0)] + cnt[at(x0, y0)];
            if n <= 0.0 {
                continue;
            }
            let p = out.get_pixel_mut(x as u32, y as u32);
            let (a, b, c, d) = (sum[at(x1, y1)], sum[at(x0, y1)], sum[at(x1, y0)], sum[at(x0, y0)]);
            for (ch, v) in p.0.iter_mut().enumerate() {
                let s = a[ch] - b[ch] - c[ch] + d[ch];
                *v = (*v as f64 - s / n).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn run_fill(m: &Models, tile: &RgbImage, mask: &GrayImage) -> Option<RgbImage> {
    let (w, h) = tile.dimensions();
    let n = (w * h) as usize;
    let mut planar = vec![0u8; n * 3];
    for (i, p) in tile.pixels().enumerate() {
        for c in 0..3 {
            planar[c * n + i] = p.0[c];
        }
    }
    // MI-GAN: 255 = keep, 0 = fill.
    let known: Vec<u8> = mask.as_raw().iter().map(|&v| if v > 0 { 0 } else { 255 }).collect();
    let image = Tensor::from_array(([1usize, 3, h as usize, w as usize], planar)).ok()?;
    let mask = Tensor::from_array(([1usize, 1, h as usize, w as usize], known)).ok()?;
    let mut s = m.fill.lock().unwrap();
    let out = s.run(ort::inputs!["image" => image, "mask" => mask]).ok()?;
    let (shape, data) = out["result"].try_extract_tensor::<u8>().ok()?;
    if shape.len() != 4 || shape[2] as u32 != h || shape[3] as u32 != w {
        return None;
    }
    Some(RgbImage::from_fn(w, h, |x, y| {
        let i = (y * w + x) as usize;
        image::Rgb([data[i], data[n + i], data[2 * n + i]])
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the models in `SCANNIX_AI_MODELS` (a folder), a scratch is found and filled.
    #[test]
    fn restores_a_scratch_with_the_models() {
        let Some(dir) = std::env::var_os("SCANNIX_AI_MODELS") else { return };
        load(Path::new(&dir)).unwrap();
        let clean = RgbImage::from_fn(640, 480, |x, y| image::Rgb([(80 + x / 8) as u8, (100 + y / 8) as u8, 150]));
        let mut img = clean.clone();
        for t in 0..400u32 {
            for d in 0..3 {
                img.put_pixel(100 + t, 80 + t * 3 / 4 + d, image::Rgb([245, 245, 240]));
            }
        }
        let mask = detect(&img, 0.5).expect("detects");
        assert!(mask.get_pixel(300, 231).0[0] > 0, "the scratch is found");
        assert!(fill(&mut img, &mask));
        let p = img.get_pixel(300, 231).0;
        let q = clean.get_pixel(300, 231).0;
        assert!((0..3).all(|c| (p[c] as i32 - q[c] as i32).abs() < 30), "{p:?} vs {q:?}");
        unload();
    }

    #[test]
    fn missing_or_wrong_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!installed(dir.path()));
        std::fs::write(dir.path().join(DETECTOR.name), b"not a model").unwrap();
        assert!(read_verified(dir.path(), &DETECTOR).is_err());
    }
}

#[cfg(test)]
mod download_tests {
    /// `SCANNIX_AI_DOWNLOAD_TEST=<folder>`: download the published models for real and check them.
    #[tokio::test]
    async fn downloads_the_published_models() {
        let Some(dir) = std::env::var_os("SCANNIX_AI_DOWNLOAD_TEST") else { return };
        let dir = std::path::PathBuf::from(dir);
        let last = std::sync::atomic::AtomicU64::new(0);
        super::download(&dir, |d, _| last.store(d, std::sync::atomic::Ordering::Relaxed), Default::default()).await.unwrap();
        assert_eq!(last.load(std::sync::atomic::Ordering::Relaxed), super::download_bytes());
        assert!(super::installed(&dir));
        super::load(&dir).unwrap();
        super::unload();
    }
}

#[cfg(test)]
mod debug_tests {
    /// `SCANNIX_AI_MODELS=<dir> SCANNIX_AI_DEBUG=<photo>:<out dir>`: write the masks and results.
    #[test]
    fn debug_dump() {
        let (Some(m), Some(d)) = (std::env::var_os("SCANNIX_AI_MODELS"), std::env::var("SCANNIX_AI_DEBUG").ok()) else { return };
        let (img, out) = d.split_once(':').unwrap();
        super::load(std::path::Path::new(&m)).unwrap();
        let img = image::open(img).unwrap().to_rgb8();
        let out = std::path::Path::new(out);
        let classic = crate::imaging::restore::find_mask(&img, 0.5, &[], false);
        classic.save(out.join("mask-classic.png")).unwrap();
        super::detect(&img, 0.5).unwrap().save(out.join("mask-ai.png")).unwrap();
        let both = crate::imaging::restore::find_mask(&img, 0.5, &[], true);
        both.save(out.join("mask-both.png")).unwrap();
        let mut a = img.clone();
        crate::imaging::restore::fill(&mut a, &both);
        a.save(out.join("fill-classic.png")).unwrap();
        let mut b = img.clone();
        crate::imaging::restore::restore(&mut b, 0.5, &[], true);
        b.save(out.join("fill-ai.png")).unwrap();
    }
}
