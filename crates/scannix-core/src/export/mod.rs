//! Export: pages with their edits applied at full resolution, written as PDF, TIFF, PNG, JPEG or
//! WebP, named from a template. Blocking: run it on a blocking thread.

pub mod facts;
pub mod pdf;
pub mod template;

use std::collections::HashSet;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use chrono::Local;
use image::DynamicImage;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::imaging::{edit::apply_edits, ocr};
use crate::model::{ColorMode, ExportFormat, ExportMode, ExportOptions, GroupId, PageDocument, PaperSize};
use crate::session::{Rendition, Session, SessionStore};
use crate::{Error, Result};
use template::{NameParts, render};

/// What to export and where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    /// Documents to export, in session order; empty = all with pages.
    pub groups: Vec<GroupId>,
    pub options: ExportOptions,
    /// Destination folder (absolute).
    pub folder: String,
    /// Tesseract language for a PDF text layer.
    pub ocr_language: Option<String>,
    /// Sender names the user corrected, by what they were recognised by (smart names).
    #[serde(default)]
    pub senders: std::collections::BTreeMap<String, String>,
}

/// Progress of an export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", tag = "event")]
pub enum ExportEvent {
    Started { files: u32, pages: u32 },
    PageDone { done: u32 },
    FileWritten { path: String },
}

/// The files written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ExportSummary {
    pub files: Vec<String>,
    pub pages: u32,
    pub folder: String,
    /// The export was stopped; `files` holds what was finished.
    pub cancelled: bool,
}

/// One output file and the pages that go in it.
#[derive(Debug, Clone)]
pub struct PlannedFile {
    pub stem: String,
    pub pages: Vec<PageDocument>,
    /// (document name, index of its first page in `pages`), for bookmarks.
    pub sections: Vec<(String, usize)>,
    /// What the pages say about themselves (only when the template asks for it).
    pub facts: Option<facts::DocFacts>,
}

fn extension(f: ExportFormat) -> &'static str {
    match f {
        ExportFormat::Pdf => "pdf",
        ExportFormat::Png => "png",
        ExportFormat::Jpeg => "jpg",
        ExportFormat::Webp => "webp",
        ExportFormat::Tiff => "tif",
    }
}

/// Holds several pages in one file.
fn multi_page(f: ExportFormat) -> bool {
    matches!(f, ExportFormat::Pdf | ExportFormat::Tiff)
}

/// Decide which files to write. Image formats always write one file per page.
pub fn plan(session: &Session, groups: &[GroupId], o: &ExportOptions, senders: &std::collections::BTreeMap<String, String>) -> Vec<PlannedFile> {
    let when = Local::now();
    let chosen: Vec<_> = session
        .groups
        .iter()
        .filter(|g| (groups.is_empty() || groups.contains(&g.id)) && !g.pages.is_empty())
        .map(|g| (g.name.clone(), g.pages.iter().filter_map(|id| session.page(*id).cloned()).collect::<Vec<_>>()))
        .collect();
    let mode = if multi_page(o.format) { o.mode } else { ExportMode::PerPage };
    let mut files = Vec::new();
    let smart = template::uses_facts(&o.filename_template);
    let facts_of = |pages: &[PageDocument]| smart.then(|| facts::of(pages, senders));
    let name = |group: &str, index: usize, page: Option<usize>, f: &Option<facts::DocFacts>| {
        render(&o.filename_template, &NameParts { group, index, page, when, facts: f.as_ref() })
    };
    match mode {
        ExportMode::Merged => {
            let mut all = PlannedFile { stem: String::new(), pages: Vec::new(), sections: Vec::new(), facts: None };
            for (g, pages) in &chosen {
                all.sections.push((g.clone(), all.pages.len()));
                all.pages.extend(pages.iter().cloned());
            }
            let group = if chosen.len() == 1 { chosen[0].0.as_str() } else { "Scans" };
            all.facts = facts_of(&all.pages);
            all.stem = name(group, 1, None, &all.facts);
            if !all.pages.is_empty() {
                files.push(all);
            }
        }
        ExportMode::PerGroup => {
            for (g, pages) in &chosen {
                let f = facts_of(pages);
                let stem = name(g, files.len() + 1, None, &f);
                files.push(PlannedFile { stem, pages: pages.clone(), sections: vec![(g.clone(), 0)], facts: f });
            }
        }
        ExportMode::PerPage => {
            for (g, pages) in &chosen {
                for (i, p) in pages.iter().enumerate() {
                    let f = facts_of(std::slice::from_ref(p));
                    let stem = name(g, files.len() + 1, Some(i + 1), &f);
                    files.push(PlannedFile { stem, pages: vec![p.clone()], sections: vec![(g.clone(), 0)], facts: f });
                }
            }
        }
    }
    files
}

/// A new file that this export created. It is removed again if the export stops before the
/// file is finished, so a cancelled export leaves no empty or half-written files behind.
struct NewFile {
    path: PathBuf,
    file: Option<fs::File>,
    finished: bool,
}

impl NewFile {
    fn take(&mut self) -> fs::File {
        self.file.take().expect("each export file is written once")
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        if !self.finished {
            self.file = None;
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Create `name.ext`, or `name (2).ext` … when that exists already. The file is created
/// atomically (`create_new`): an existing file, or a link someone placed there, is never opened.
fn unique_path(folder: &Path, stem: &str, ext: &str, taken: &mut HashSet<PathBuf>) -> Result<NewFile> {
    for n in 1..10_000 {
        let file = if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") };
        let path = folder.join(file);
        if taken.contains(&path) {
            continue;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => {
                taken.insert(path.clone());
                return Ok(NewFile { path, file: Some(f), finished: false });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Invalid(format!("too many files named {stem} in this folder")))
}

fn is_gray(p: &PageDocument) -> bool {
    p.color_mode != ColorMode::Color
}

/// Page size in points for the PDF.
fn page_size_pt(img: &DynamicImage, p: &PageDocument, paper: PaperSize) -> (f32, f32) {
    let pt = |mm: f32| mm / 25.4 * 72.0;
    match paper.size_mm() {
        // Turn the paper to match the page.
        Some((w, h)) => {
            let landscape = img.width() > img.height();
            if landscape == (w > h) { (pt(w), pt(h)) } else { (pt(h), pt(w)) }
        }
        None => {
            let dpi = p.dpi.max(1) as f32;
            (img.width() as f32 / dpi * 72.0, img.height() as f32 / dpi * 72.0)
        }
    }
}

/// Write the files; `emit` hears about progress. Stops between pages when `cancel` fires.
/// Each finished file is recorded in `library` when one is given.
pub fn run(
    store: &SessionStore,
    session: &Session,
    req: &ExportRequest,
    cancel: &CancellationToken,
    emit: &dyn Fn(ExportEvent),
    library: Option<&crate::library::Library>,
) -> Result<ExportSummary> {
    let o = &req.options;
    let folder = PathBuf::from(&req.folder);
    if !folder.is_absolute() {
        return Err(Error::Invalid("choose a folder to export to".into()));
    }
    fs::create_dir_all(&folder)?;
    // Smart names read what's written on the pages: read pages that have no text yet.
    let read;
    let session = match (&req.ocr_language, template::uses_facts(&o.filename_template)) {
        (Some(l), true) if session.pages.iter().any(|p| p.ocr_text.is_none()) => {
            let mut s = session.clone();
            let chosen: Vec<_> = s.groups.iter().filter(|g| req.groups.is_empty() || req.groups.contains(&g.id)).flat_map(|g| g.pages.clone()).collect();
            for p in s.pages.iter_mut().filter(|p| p.ocr_text.is_none() && chosen.contains(&p.id)) {
                if cancel.is_cancelled() {
                    break;
                }
                let raw = image::open(store.page_path(session.id, p.id, Rendition::Raw))?;
                p.ocr_text = ocr::recognise(&apply_edits(&raw, &p.edits), l).ok();
            }
            read = s;
            &read
        }
        _ => session,
    };
    let files = plan(session, &req.groups, o, &req.senders);
    if files.is_empty() {
        return Err(Error::Invalid("there are no pages to export".into()));
    }
    let total: usize = files.iter().map(|f| f.pages.len()).sum();
    emit(ExportEvent::Started { files: files.len() as u32, pages: total as u32 });
    let text_layer = o.format == ExportFormat::Pdf && o.pdf.ocr_text_layer;
    let lang = req.ocr_language.clone().filter(|l| l.split('+').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')));
    let producer = format!("Scannix {}", env!("CARGO_PKG_VERSION"));

    let mut taken = HashSet::new();
    let mut written = Vec::new();
    let mut done = 0u32;
    let summary = |written: Vec<String>, done: u32, cancelled: bool| ExportSummary { files: written, pages: done, folder: req.folder.clone(), cancelled };

    for file in &files {
        let mut out = unique_path(&folder, &file.stem, extension(o.format), &mut taken)?;
        let path = out.path.clone();
        let mut pdf_pages = Vec::new();
        let mut tiff_pages: Vec<(DynamicImage, u32, bool)> = Vec::new();
        // For the library: a thumbnail of the first page and the text read for a PDF text layer.
        let mut thumb = Vec::new();
        let mut layer_text: Vec<String> = Vec::new();
        for p in &file.pages {
            if cancel.is_cancelled() {
                return Ok(summary(written, done, true));
            }
            let raw = image::open(store.page_path(session.id, p.id, Rendition::Raw))?;
            let img = apply_edits(&raw, &p.edits);
            if library.is_some() && thumb.is_empty() {
                let mut out = std::io::Cursor::new(Vec::new());
                let small = img.thumbnail(320, 320).to_rgb8();
                if small.write_with_encoder(JpegEncoder::new_with_quality(&mut out, 80)).is_ok() {
                    thumb = out.into_inner();
                }
            }
            match o.format {
                ExportFormat::Pdf => {
                    // "Black and white" (fax) turns every page into 1-bit ink on paper.
                    let compression = o.pdf.compression;
                    let words = match (&lang, text_layer) {
                        // Belt and braces: a word under a black box never reaches the text layer.
                        (Some(l), true) => crate::redact::uncovered(
                            ocr::words(&img, l).unwrap_or_default(),
                            &p.edits.redactions,
                            img.width() as f32,
                            img.height() as f32,
                            p.edits.quarter_turns,
                        ),
                        _ => Vec::new(),
                    };
                    if p.ocr_text.is_none() && !words.is_empty() {
                        layer_text.push(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
                    }
                    pdf_pages.push(pdf::PdfPage {
                        size_pt: page_size_pt(&img, p, o.pdf.page_size),
                        image: pdf::encode(&img, is_gray(p), compression, o.pdf.jpeg_quality)?,
                        words,
                    });
                }
                ExportFormat::Tiff => tiff_pages.push((img, p.dpi, is_gray(p))),
                ExportFormat::Png => {
                    let mut w = BufWriter::new(out.take());
                    img.to_rgb8().write_to(&mut w, image::ImageFormat::Png)?;
                    w.flush()?;
                }
                ExportFormat::Jpeg => {
                    let w = BufWriter::new(out.take());
                    let enc = JpegEncoder::new_with_quality(w, o.quality.clamp(1, 100));
                    if is_gray(p) { img.to_luma8().write_with_encoder(enc)? } else { img.to_rgb8().write_with_encoder(enc)? }
                }
                ExportFormat::Webp => {
                    let w = BufWriter::new(out.take());
                    img.to_rgba8().write_with_encoder(WebPEncoder::new_lossless(w))?;
                }
            }
            done += 1;
            emit(ExportEvent::PageDone { done });
        }
        match o.format {
            ExportFormat::Pdf => {
                let title = if file.sections.len() == 1 { file.sections[0].0.clone() } else { "Scans".into() };
                let outline = if o.pdf.bookmarks_per_group && file.sections.len() > 1 { file.sections.clone() } else { Vec::new() };
                out.take().write_all(&pdf::write(&pdf_pages, &outline, &title, &producer))?;
            }
            ExportFormat::Tiff => write_tiff(out.take(), &tiff_pages)?,
            _ => {}
        }
        out.finished = true;
        let shown = path.to_string_lossy().into_owned();
        emit(ExportEvent::FileWritten { path: shown.clone() });
        if let Some(lib) = library {
            let f = file.facts.clone().unwrap_or_else(|| facts::of(&file.pages, &req.senders));
            let mut text: Vec<String> = file.pages.iter().filter_map(|p| p.ocr_text.clone()).collect();
            text.extend(layer_text);
            let entry = crate::library::LibraryEntry {
                id: uuid::Uuid::new_v4(),
                name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                path: shown.clone(),
                document: file.sections.first().map(|s| s.0.clone()).unwrap_or_default(),
                pages: file.pages.len() as u32,
                exported: Local::now().to_rfc3339(),
                kind: f.kind.to_string(),
                sender: f.sender,
                doc_date: f.date.map(|d| d.format("%Y-%m-%d").to_string()),
                text: text.join("\n"),
                snippet: None,
            };
            if let Err(e) = lib.add(vec![crate::library::NewEntry { entry, thumb }]) {
                tracing::warn!("couldn't record the export in the library: {e}");
            }
        }
        written.push(shown);
    }
    Ok(summary(written, done, false))
}

/// A multi-page TIFF, Deflate-compressed, with each page's resolution.
fn write_tiff(file: fs::File, pages: &[(DynamicImage, u32, bool)]) -> Result<()> {
    use tiff::encoder::{Compression, DeflateLevel, Rational, TiffEncoder, colortype};
    use tiff::tags::ResolutionUnit;
    let terr = |e: tiff::TiffError| Error::Invalid(format!("couldn't write the TIFF file: {e}"));
    let mut enc = TiffEncoder::new(BufWriter::new(file)).map_err(terr)?.with_compression(Compression::Deflate(DeflateLevel::Balanced));
    for (img, dpi, gray) in pages {
        let res = Rational { n: *dpi, d: 1 };
        if *gray {
            let g = img.to_luma8();
            let mut im = enc.new_image::<colortype::Gray8>(g.width(), g.height()).map_err(terr)?;
            im.resolution(ResolutionUnit::Inch, res);
            im.write_data(g.as_raw()).map_err(terr)?;
        } else {
            let c = img.to_rgb8();
            let mut im = enc.new_image::<colortype::RGB8>(c.width(), c.height()).map_err(terr)?;
            im.resolution(ResolutionUnit::Inch, res);
            im.write_data(c.as_raw()).map_err(terr)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PageEdits, PageOrigin, PdfCompression, Side};
    use crate::grouping::Placement;
    use chrono::Utc;
    use image::{Rgb, RgbImage};
    use uuid::Uuid;

    fn page(store: &SessionStore, s: &Session, gray: bool) -> PageDocument {
        let id = Uuid::new_v4();
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(80, 110, |x, y| if (y / 10) % 2 == 0 && x > 10 && x < 70 { Rgb([30, 30, 40]) } else { Rgb([240, 240, 236]) }));
        store.write_page_images(s.id, id, &img, &PageEdits::default()).unwrap();
        PageDocument {
            id,
            width_px: 80,
            height_px: 110,
            dpi: 100,
            color_mode: if gray { ColorMode::Grayscale } else { ColorMode::Color },
            side: Side::Front,
            scanned_at: Utc::now(),
            origin: PageOrigin::Scan { scanner_id: "mock".into() },
            edits: PageEdits { quarter_turns: 1, ..Default::default() },
            blank: None,
            kind: crate::model::ItemKind::Document,
            ocr_text: None,
            duplicate_of: None,
        }
    }

    fn fixture() -> (tempfile::TempDir, SessionStore, Session) {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path().join("sessions"));
        let mut s = Session::new();
        for gray in [false, true, false] {
            let p = page(&store, &s, gray);
            s.add_page(p, Placement::Append);
        }
        let g = s.create_group(Some("Letters".into()));
        let p = page(&store, &s, true);
        let pid = p.id;
        s.add_page(p, Placement::Append);
        s.move_page(pid, g, None).unwrap();
        (tmp, store, s)
    }

    fn export(format: ExportFormat, mode: ExportMode, compression: PdfCompression) -> (tempfile::TempDir, ExportSummary) {
        let (tmp, store, s) = fixture();
        let mut options = ExportOptions { format, mode, filename_template: "{group}".into(), ..Default::default() };
        options.pdf.compression = compression;
        let out = tmp.path().join("out");
        let req = ExportRequest { groups: vec![], options, folder: out.to_string_lossy().into(), ocr_language: None, senders: Default::default() };
        let events = std::sync::Mutex::new(Vec::new());
        let lib = crate::library::Library::open(Some(tmp.path().join("library")));
        let sum = run(&store, &s, &req, &CancellationToken::new(), &|e| events.lock().unwrap().push(e), Some(&lib)).unwrap();
        let ev = events.into_inner().unwrap();
        // Every file written is in the library, with a thumbnail.
        let listed = lib.list("", None).unwrap();
        assert_eq!(listed.len(), sum.files.len());
        assert!(listed.iter().all(|e| sum.files.contains(&e.path) && lib.thumb_path(e.id).unwrap().is_file()));
        assert_eq!(ev.first(), Some(&ExportEvent::Started { files: sum.files.len() as u32, pages: 4 }));
        assert_eq!(sum.pages, 4);
        (tmp, sum)
    }

    fn names(sum: &ExportSummary) -> Vec<String> {
        sum.files.iter().map(|f| Path::new(f).file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn pdf_per_document_and_merged() {
        let (_t, sum) = export(ExportFormat::Pdf, ExportMode::PerGroup, PdfCompression::Jpeg);
        assert_eq!(names(&sum), vec!["Document 1.pdf", "Letters.pdf"]);
        let (_t, sum) = export(ExportFormat::Pdf, ExportMode::Merged, PdfCompression::Ccitt);
        assert_eq!(names(&sum), vec!["Scans.pdf"]);
        let bytes = fs::read(&sum.files[0]).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 4") && text.contains("Letters") && text.contains("CCITTFaxDecode"));
    }

    #[test]
    fn images_get_a_file_per_page_with_edits_applied() {
        let (_t, sum) = export(ExportFormat::Png, ExportMode::Merged, PdfCompression::Jpeg);
        assert_eq!(names(&sum), vec!["Document 1_p001.png", "Document 1_p002.png", "Document 1_p003.png", "Letters_p001.png"]);
        // The page was turned a quarter: 80×110 becomes 110×80.
        let img = image::open(&sum.files[0]).unwrap();
        assert_eq!((img.width(), img.height()), (110, 80));
        for f in [ExportFormat::Jpeg, ExportFormat::Webp] {
            let (_t, sum) = export(f, ExportMode::PerGroup, PdfCompression::Jpeg);
            assert_eq!(sum.files.len(), 4);
            assert!(image::open(&sum.files[3]).is_ok());
        }
    }

    #[test]
    fn multi_page_tiff() {
        let (_t, sum) = export(ExportFormat::Tiff, ExportMode::PerGroup, PdfCompression::Jpeg);
        assert_eq!(names(&sum), vec!["Document 1.tif", "Letters.tif"]);
        let mut dec = tiff::decoder::Decoder::new(std::io::BufReader::new(fs::File::open(&sum.files[0]).unwrap())).unwrap();
        let mut n = 1;
        while dec.more_images() {
            dec.next_image().unwrap();
            n += 1;
        }
        assert_eq!(n, 3);
    }

    #[test]
    fn never_overwrites_existing_files() {
        let (tmp, store, s) = fixture();
        let out = tmp.path().join("out");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("Letters.pdf"), b"mine").unwrap();
        let options = ExportOptions { filename_template: "{group}".into(), ..Default::default() };
        let req = ExportRequest { groups: vec![s.groups[1].id], options, folder: out.to_string_lossy().into(), ocr_language: None, senders: Default::default() };
        let sum = run(&store, &s, &req, &CancellationToken::new(), &|_| {}, None).unwrap();
        assert_eq!(names(&sum), vec!["Letters (2).pdf"]);
        assert_eq!(fs::read(out.join("Letters.pdf")).unwrap(), b"mine");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_folder_is_not_followed() {
        let (tmp, store, s) = fixture();
        let out = tmp.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let victim = tmp.path().join("victim.txt");
        fs::write(&victim, b"keep me").unwrap();
        std::os::unix::fs::symlink(&victim, out.join("Letters.pdf")).unwrap();
        let options = ExportOptions { filename_template: "{group}".into(), ..Default::default() };
        let req = ExportRequest { groups: vec![s.groups[1].id], options, folder: out.to_string_lossy().into(), ocr_language: None, senders: Default::default() };
        let sum = run(&store, &s, &req, &CancellationToken::new(), &|_| {}, None).unwrap();
        assert_eq!(names(&sum), vec!["Letters (2).pdf"]);
        assert_eq!(fs::read(&victim).unwrap(), b"keep me");
    }

    #[test]
    fn stops_when_cancelled() {
        let (tmp, store, s) = fixture();
        let req = ExportRequest { groups: vec![], options: ExportOptions::default(), folder: tmp.path().join("o").to_string_lossy().into(), ocr_language: None, senders: Default::default() };
        let cancel = CancellationToken::new();
        cancel.cancel();
        let sum = run(&store, &s, &req, &cancel, &|_| {}, None).unwrap();
        assert!(sum.cancelled && sum.files.is_empty());
    }
}
