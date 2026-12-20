//! Text recognition and page orientation through the system's Tesseract, when it is installed.
//! Nothing is bundled or downloaded; without Tesseract these features are simply hidden.

use std::process::{Command, Stdio};

use image::DynamicImage;
use serde::Serialize;

use crate::{Error, Result};

/// What the installed Tesseract can do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct OcrSupport {
    /// Text languages installed (e.g. "eng"), excluding the orientation model.
    pub languages: Vec<String>,
    /// The orientation model (`osd`) is installed.
    pub orientation: bool,
}

fn tesseract() -> Command {
    let mut c = Command::new("tesseract");
    c.stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped());
    // Single-threaded per page: the UI may run several, and OpenMP oversubscribes badly.
    c.env("OMP_THREAD_LIMIT", "1");
    c
}

/// `None` when Tesseract isn't installed.
pub fn support() -> Option<OcrSupport> {
    let out = tesseract().arg("--list-langs").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let all: Vec<String> = text.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    Some(OcrSupport { orientation: all.iter().any(|l| l == "osd"), languages: all.into_iter().filter(|l| l != "osd").collect() })
}

/// Write the image where only this process reads it, run Tesseract on it, return stdout.
fn run(img: &DynamicImage, args: &[&str]) -> Result<String> {
    let dir = tempfile::Builder::new().prefix("scannix-ocr").tempdir()?;
    let path = dir.path().join("page.png");
    img.save_with_format(&path, image::ImageFormat::Png)?;
    let out = tesseract().arg(&path).arg("stdout").args(args).output().map_err(|e| Error::Unsupported(format!("text recognition (Tesseract): {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Device(format!("text recognition failed: {}", err.lines().last().unwrap_or("unknown error"))));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Read the text on a page. `langs` like "eng" or "eng+deu".
pub fn recognise(img: &DynamicImage, langs: &str) -> Result<String> {
    let text = run(img, &["-l", langs, "--psm", "3"])?;
    // Tidy: trim trailing spaces, collapse runs of blank lines.
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines().map(str::trim_end) {
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    Ok(out.trim().to_string())
}

/// One recognised word and its box, in pixels of the image it was read from.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    /// Words with the same number are on one line (block, paragraph and line together).
    pub line: u32,
}

/// Words and where they are, for a searchable text layer.
pub fn words(img: &DynamicImage, langs: &str) -> Result<Vec<Word>> {
    Ok(parse_tsv(&run(img, &["-l", langs, "--psm", "3", "tsv"])?))
}

fn parse_tsv(tsv: &str) -> Vec<Word> {
    tsv.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 12 || f[0] != "5" {
                return None;
            }
            let conf: f32 = f[10].parse().ok()?;
            let text = f[11..].join("\t").trim().to_string();
            if conf < 0.0 || text.is_empty() {
                return None;
            }
            let n = |i: usize| f[i].parse::<u32>().ok();
            let line = n(2)?.wrapping_mul(1_000_000).wrapping_add(n(3)?.wrapping_mul(1000)).wrapping_add(n(4)?);
            Some(Word { text, left: n(6)?, top: n(7)?, width: n(8)?, height: n(9)?, line })
        })
        .collect()
}

/// Quarter turns clockwise that would put the text upright, when Tesseract is confident.
pub fn orientation(img: &DynamicImage) -> Result<Option<u8>> {
    let text = run(img, &["--psm", "0"])?;
    let mut rotate = None;
    let mut confidence = 0.0f32;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Rotate:") {
            rotate = v.trim().parse::<u32>().ok();
        } else if let Some(v) = line.strip_prefix("Orientation confidence:") {
            confidence = v.trim().parse().unwrap_or(0.0);
        }
    }
    Ok(rotate.filter(|_| confidence >= 2.0).map(|deg| ((deg / 90) % 4) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_word_boxes_from_tsv() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   4\t1\t1\t1\t1\t0\t10\t20\t300\t30\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t10\t20\t120\t30\t96.5\tInvoice\n\
                   5\t1\t1\t1\t1\t2\t140\t20\t60\t30\t91\t 42 \n";
        let w = parse_tsv(tsv);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0], Word { text: "Invoice".into(), left: 10, top: 20, width: 120, height: 30, line: w[0].line });
        assert_eq!(w[1].text, "42");
    }

    #[test]
    fn support_lists_languages_without_osd() {
        // Only meaningful where Tesseract is installed; elsewhere `support()` is None.
        if let Some(s) = support() {
            assert!(!s.languages.iter().any(|l| l == "osd"));
        }
    }
}
