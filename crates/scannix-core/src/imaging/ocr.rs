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
    fn support_lists_languages_without_osd() {
        // Only meaningful where Tesseract is installed; elsewhere `support()` is None.
        if let Some(s) = support() {
            assert!(!s.languages.iter().any(|l| l == "osd"));
        }
    }
}
