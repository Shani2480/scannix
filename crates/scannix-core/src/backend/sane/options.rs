//! SANE options ↔ our capabilities and settings. Drivers name things differently ("ADF Duplex",
//! "Automatic Document Feeder", "Lineart", "Gray"…), so strings are classified loosely.
//!
//! Every function here expects the caller to hold `Lib::lock`.

use std::ffi::c_void;

use super::ffi::{self, RawOption};
use super::{OpenHandle, status_error};
use crate::model::{ColorMode, InputSource, ScanArea, ScannerCapabilities, SourceCapabilities};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    None,
    Range { min: i32, max: i32, quant: i32 },
    Words(Vec<i32>),
    Strings(Vec<String>),
}

/// More options or list entries than any real driver has: anything larger is treated as broken.
const MAX_OPTIONS: i32 = 4096;
const MAX_WORDS: usize = 4096;
/// Longest text option we accept (SANE strings are short names such as "Flatbed").
const MAX_STRING: i32 = 4096;
const WORD: i32 = std::mem::size_of::<i32>() as i32;

/// Whether a descriptor fits the buffers used for it: numbers are exactly one SANE word, text is
/// a bounded string. Arrays and other kinds are skipped.
fn descriptor_ok(kind: i32, size: i32) -> bool {
    match kind {
        ffi::TYPE_BOOL | ffi::TYPE_INT | ffi::TYPE_FIXED => size == WORD,
        ffi::TYPE_STRING => size > 0 && size <= MAX_STRING,
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct Desc {
    pub index: i32,
    pub kind: i32,
    pub unit: i32,
    pub size: i32,
    pub cap: i32,
    pub constraint: Constraint,
}

impl Desc {
    fn is_number(&self) -> bool {
        matches!(self.kind, ffi::TYPE_BOOL | ffi::TYPE_INT | ffi::TYPE_FIXED) && self.size == WORD
    }

    pub fn settable(&self) -> bool {
        self.cap & ffi::CAP_SOFT_SELECT != 0 && self.cap & ffi::CAP_INACTIVE == 0
    }

    fn decode_num(&self, w: i32) -> f64 {
        if self.kind == ffi::TYPE_FIXED { ffi::fixed_to_f(w) } else { w as f64 }
    }

    fn encode_num(&self, v: f64) -> i32 {
        if self.kind == ffi::TYPE_FIXED { ffi::f_to_fixed(v) } else { v.round() as i32 }
    }

    /// Numeric range or list as plain numbers.
    pub fn numbers(&self) -> Vec<f64> {
        match &self.constraint {
            Constraint::Words(w) => w.iter().map(|w| self.decode_num(*w)).collect(),
            Constraint::Range { min, max, .. } => vec![self.decode_num(*min), self.decode_num(*max)],
            _ => Vec::new(),
        }
    }

    pub fn max(&self) -> Option<f64> {
        self.numbers().into_iter().reduce(f64::max)
    }
}

/// Options of one open handle.
pub struct OptionSet<'a> {
    h: &'a OpenHandle,
}

impl<'a> OptionSet<'a> {
    pub(crate) fn new(h: &'a OpenHandle) -> Self {
        Self { h }
    }

    fn raw_desc(&self, i: i32) -> Option<&RawOption> {
        // SAFETY: SANE returns null for out-of-range indices; the pointer stays valid until the
        // options are reloaded, and we copy everything out immediately.
        unsafe { (self.h.lib.get_option_descriptor)(self.h.raw, i).as_ref() }
    }

    fn count(&self) -> i32 {
        if self.raw_desc(0).is_none_or(|d| !descriptor_ok(d.kind, d.size) || d.kind == ffi::TYPE_STRING) {
            return 0;
        }
        let mut n: i32 = 0;
        // SAFETY: option 0 is always the option count (an INT).
        let s = unsafe { (self.h.lib.control_option)(self.h.raw, 0, ffi::ACTION_GET, &mut n as *mut i32 as *mut c_void, std::ptr::null_mut()) };
        if s == ffi::STATUS_GOOD { n } else { 0 }
    }

    pub fn find(&self, name: &str) -> Option<Desc> {
        (1..self.count().min(MAX_OPTIONS)).find_map(|i| {
            let d = self.raw_desc(i)?;
            if ffi::cstr(d.name) != name {
                return None;
            }
            // Descriptors come from the driver (for the `net` backend: from another computer). Only
            // accept shapes our fixed-size buffers handle: one word for numbers, a bounded string.
            if !descriptor_ok(d.kind, d.size) {
                return None;
            }
            // SAFETY: the constraint pointer's type is given by constraint_type.
            let constraint = unsafe {
                match d.constraint_type {
                    ffi::CONSTRAINT_RANGE if !d.constraint.is_null() => {
                        let r = &*(d.constraint as *const ffi::RawRange);
                        Constraint::Range { min: r.min, max: r.max, quant: r.quant }
                    }
                    ffi::CONSTRAINT_WORD_LIST if !d.constraint.is_null() => {
                        let p = d.constraint as *const i32;
                        match usize::try_from(*p) {
                            Ok(n) if n <= MAX_WORDS => Constraint::Words((1..=n).map(|k| *p.add(k)).collect()),
                            _ => Constraint::None,
                        }
                    }
                    ffi::CONSTRAINT_STRING_LIST if !d.constraint.is_null() => {
                        let p = d.constraint as *const *const std::ffi::c_char;
                        let mut v = Vec::new();
                        let mut k = 0;
                        while k < MAX_WORDS && !(*p.add(k)).is_null() {
                            v.push(ffi::cstr(*p.add(k)));
                            k += 1;
                        }
                        Constraint::Strings(v)
                    }
                    _ => Constraint::None,
                }
            };
            Some(Desc { index: i, kind: d.kind, unit: d.unit, size: d.size, cap: d.cap, constraint })
        })
    }

    /// Sensors: options set by the scanner itself (its buttons), not by software. Read-only
    /// booleans and small integers, by name.
    pub fn sensors(&self) -> Vec<(String, Desc)> {
        let mut out = Vec::new();
        for i in 1..self.count().min(MAX_OPTIONS) {
            let Some(d) = self.raw_desc(i) else { continue };
            let sensor = d.cap & ffi::CAP_HARD_SELECT != 0 && d.cap & ffi::CAP_SOFT_SELECT == 0 && d.cap & ffi::CAP_INACTIVE == 0;
            if !sensor || !matches!(d.kind, ffi::TYPE_BOOL | ffi::TYPE_INT) || d.size != WORD {
                continue;
            }
            let name = ffi::cstr(d.name);
            if name.is_empty() || name.len() > 64 {
                continue;
            }
            if let Some(desc) = self.find(&name) {
                out.push((name, desc));
            }
            if out.len() >= 32 {
                break;
            }
        }
        out
    }

    pub fn get_num(&self, d: &Desc) -> Result<f64> {
        if !d.is_number() {
            return Err(Error::Unsupported("option is not a single number".into()));
        }
        let mut w: i32 = 0;
        // SAFETY: single-word numeric option; w is large enough.
        let s = unsafe { (self.h.lib.control_option)(self.h.raw, d.index, ffi::ACTION_GET, &mut w as *mut i32 as *mut c_void, std::ptr::null_mut()) };
        if s != ffi::STATUS_GOOD {
            return Err(status_error(&self.h.lib, s));
        }
        Ok(d.decode_num(w))
    }

    pub fn get_string(&self, d: &Desc) -> Result<String> {
        if d.kind != ffi::TYPE_STRING {
            return Err(Error::Unsupported("option is not text".into()));
        }
        let mut buf = vec![0u8; d.size.max(1) as usize + 1];
        // SAFETY: buffer of the option's declared size.
        let s = unsafe { (self.h.lib.control_option)(self.h.raw, d.index, ffi::ACTION_GET, buf.as_mut_ptr() as *mut c_void, std::ptr::null_mut()) };
        if s != ffi::STATUS_GOOD {
            return Err(status_error(&self.h.lib, s));
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
    }

    pub fn set_num(&self, d: &Desc, v: f64) -> Result<()> {
        if !d.settable() {
            return Ok(());
        }
        if !d.is_number() {
            return Err(Error::Unsupported("option is not a single number".into()));
        }
        let mut w = d.encode_num(v);
        // SAFETY: single-word numeric option.
        let s = unsafe { (self.h.lib.control_option)(self.h.raw, d.index, ffi::ACTION_SET, &mut w as *mut i32 as *mut c_void, std::ptr::null_mut()) };
        if s != ffi::STATUS_GOOD {
            return Err(status_error(&self.h.lib, s));
        }
        Ok(())
    }

    pub fn set_string(&self, d: &Desc, v: &str) -> Result<()> {
        if !d.settable() {
            return Ok(());
        }
        if d.kind != ffi::TYPE_STRING {
            return Err(Error::Unsupported("option is not text".into()));
        }
        let mut buf = vec![0u8; (d.size.max(1) as usize).max(v.len() + 1)];
        buf[..v.len()].copy_from_slice(v.as_bytes());
        // SAFETY: NUL-terminated buffer at least the option's size.
        let s = unsafe { (self.h.lib.control_option)(self.h.raw, d.index, ffi::ACTION_SET, buf.as_mut_ptr() as *mut c_void, std::ptr::null_mut()) };
        if s != ffi::STATUS_GOOD {
            return Err(status_error(&self.h.lib, s));
        }
        Ok(())
    }
}

// ── Classification (pure, unit-tested) ──────────────────────────────────────

pub fn classify_source(s: &str) -> Option<InputSource> {
    let l = s.to_lowercase();
    if l.contains("duplex") {
        Some(InputSource::AdfDuplex)
    } else if l.contains("adf") || l.contains("feeder") || l.contains("automatic document") {
        Some(InputSource::Adf)
    } else if l.contains("flatbed") || l.contains("platen") || l == "normal" || l == "document table" {
        Some(InputSource::Flatbed)
    } else {
        None // transparency units, film holders…
    }
}

pub fn classify_mode(s: &str) -> Option<ColorMode> {
    let l = s.to_lowercase();
    if l.contains("color") || l.contains("colour") || l == "rgb" {
        Some(ColorMode::Color)
    } else if l.contains("gray") || l.contains("grey") {
        Some(ColorMode::Grayscale)
    } else if l.contains("lineart") || l.contains("binary") || l.contains("halftone") || l.contains("black") || l == "mono" {
        Some(ColorMode::BlackWhite)
    } else {
        None
    }
}

const STANDARD_DPI: [u32; 8] = [75, 100, 150, 200, 300, 400, 600, 1200];

pub fn resolutions_from(d: &Desc) -> Vec<u32> {
    let mut v: Vec<u32> = match &d.constraint {
        Constraint::Words(_) => d.numbers().into_iter().map(|n| n.round() as u32).filter(|n| *n >= 50).collect(),
        Constraint::Range { .. } => {
            let n = d.numbers();
            let (lo, hi) = (n[0], n[1]);
            STANDARD_DPI.iter().copied().filter(|x| (lo..=hi).contains(&(*x as f64))).collect()
        }
        _ => Vec::new(),
    };
    v.sort_unstable();
    v.dedup();
    v
}

pub fn nearest(list: &[u32], want: u32) -> u32 {
    list.iter().copied().min_by_key(|r| r.abs_diff(want)).unwrap_or(want)
}

// ── Capabilities ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct SaneSource {
    pub source: InputSource,
    /// The driver's own name for it; `None` when the driver has no source option.
    pub sane_name: Option<String>,
    pub resolutions: Vec<u32>,
    pub modes: Vec<(ColorMode, String)>,
    pub max_width_mm: f32,
    pub max_height_mm: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaneCaps {
    pub sources: Vec<SaneSource>,
}

impl SaneCaps {
    pub fn source(&self, s: InputSource) -> Option<&SaneSource> {
        self.sources.iter().find(|x| x.source == s)
    }

    pub fn to_model(&self) -> ScannerCapabilities {
        ScannerCapabilities {
            sources: self
                .sources
                .iter()
                .map(|s| SourceCapabilities {
                    source: s.source,
                    resolutions: s.resolutions.clone(),
                    color_modes: s.modes.iter().map(|m| m.0).collect(),
                    max_width_mm: s.max_width_mm,
                    max_height_mm: s.max_height_mm,
                })
                .collect(),
        }
    }
}

fn read_current(set: &OptionSet, source: InputSource, sane_name: Option<String>) -> SaneSource {
    let mut modes: Vec<(ColorMode, String)> = Vec::new();
    if let Some(Constraint::Strings(list)) = set.find("mode").map(|d| d.constraint) {
        for m in list {
            if let Some(c) = classify_mode(&m)
                && !modes.iter().any(|x| x.0 == c)
            {
                modes.push((c, m));
            }
        }
    }
    modes.sort_by_key(|m| m.0 as u8);
    let resolutions = set.find("resolution").map(|d| resolutions_from(&d)).filter(|v| !v.is_empty()).unwrap_or_else(|| vec![300]);
    let mm = |name: &str, default: f32| {
        set.find(name).filter(|d| d.unit == ffi::UNIT_MM).and_then(|d| d.max()).map(|v| v as f32).unwrap_or(default)
    };
    SaneSource {
        source,
        sane_name,
        resolutions,
        modes,
        max_width_mm: mm("br-x", 215.9),
        max_height_mm: mm("br-y", 297.0),
    }
}

/// Visit each usable source (switching the driver to it), then restore the original one.
pub fn read_caps(set: &OptionSet) -> Result<SaneCaps> {
    let Some(src_opt) = set.find("source") else {
        return Ok(SaneCaps { sources: vec![read_current(set, InputSource::Flatbed, None)] });
    };
    let Constraint::Strings(names) = &src_opt.constraint else {
        return Ok(SaneCaps { sources: vec![read_current(set, InputSource::Flatbed, None)] });
    };
    let original = set.get_string(&src_opt).ok();
    let mut sources: Vec<SaneSource> = Vec::new();
    for name in names {
        let Some(kind) = classify_source(name) else { continue };
        if sources.iter().any(|s| s.source == kind) {
            continue;
        }
        // Always the descriptor as the driver describes it now (options can reload after a set).
        let Some(d) = set.find("source") else { break };
        if set.set_string(&d, name).is_err() {
            continue;
        }
        sources.push(read_current(set, kind, Some(name.clone())));
    }
    if let (Some(o), Some(d)) = (original, set.find("source")) {
        let _ = set.set_string(&d, &o);
    }
    if sources.is_empty() {
        sources.push(read_current(set, InputSource::Flatbed, None));
    }
    sources.sort_by_key(|s| s.source as u8);
    Ok(SaneCaps { sources })
}

/// Configure the driver for a scan. Returns the resolution it will actually use.
pub fn apply(set: &OptionSet, src: &SaneSource, mode: ColorMode, dpi: u32, area: Option<ScanArea>) -> Result<u32> {
    if let (Some(name), Some(d)) = (&src.sane_name, set.find("source")) {
        set.set_string(&d, name)?;
    }
    if let Some(d) = set.find("mode") {
        let m = src
            .modes
            .iter()
            .find(|m| m.0 == mode)
            .or_else(|| src.modes.iter().find(|m| m.0 == ColorMode::Grayscale && mode == ColorMode::BlackWhite))
            .ok_or_else(|| Error::Unsupported(format!("{mode:?}")))?;
        set.set_string(&d, &m.1)?;
    }
    let mut used = nearest(&src.resolutions, dpi);
    if let Some(d) = set.find("resolution") {
        set.set_num(&d, used as f64)?;
        used = set.get_num(&d).map(|v| v.round() as u32).unwrap_or(used);
    }
    let (x, y, w, h) = match area {
        Some(a) => (a.x_mm, a.y_mm, a.width_mm, a.height_mm),
        None => (0.0, 0.0, src.max_width_mm, src.max_height_mm),
    };
    // Top-left first, so the bottom-right is never set before a stale top-left beyond it.
    for (name, v) in [("tl-x", x), ("tl-y", y), ("br-x", x + w), ("br-y", y + h)] {
        if let Some(d) = set.find(name).filter(|d| d.unit == ffi::UNIT_MM) {
            let max = d.max().unwrap_or(v as f64);
            set.set_num(&d, (v as f64).clamp(0.0, max))?;
        }
    }
    Ok(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_driver_strings() {
        assert_eq!(classify_source("Flatbed"), Some(InputSource::Flatbed));
        assert_eq!(classify_source("ADF Duplex"), Some(InputSource::AdfDuplex));
        assert_eq!(classify_source("Duplex"), Some(InputSource::AdfDuplex));
        assert_eq!(classify_source("Automatic Document Feeder"), Some(InputSource::Adf));
        assert_eq!(classify_source("ADF Front"), Some(InputSource::Adf));
        assert_eq!(classify_source("Transparency Adapter"), None);
        assert_eq!(classify_mode("Color"), Some(ColorMode::Color));
        assert_eq!(classify_mode("Gray"), Some(ColorMode::Grayscale));
        assert_eq!(classify_mode("Lineart"), Some(ColorMode::BlackWhite));
        assert_eq!(classify_mode("Halftone"), Some(ColorMode::BlackWhite));
        assert_eq!(classify_mode("Infrared"), None);
    }

    fn desc(kind: i32, constraint: Constraint) -> Desc {
        Desc { index: 1, kind, unit: 4, size: 4, cap: 5, constraint }
    }

    #[test]
    fn resolutions_from_lists_and_ranges() {
        let words = desc(ffi::TYPE_INT, Constraint::Words(vec![600, 75, 300, 150, 1200]));
        assert_eq!(resolutions_from(&words), vec![75, 150, 300, 600, 1200]);
        let fixed = desc(ffi::TYPE_FIXED, Constraint::Range { min: ffi::f_to_fixed(1.0), max: ffi::f_to_fixed(1200.0), quant: 0 });
        assert_eq!(resolutions_from(&fixed), STANDARD_DPI.to_vec());
        let narrow = desc(ffi::TYPE_INT, Constraint::Range { min: 150, max: 600, quant: 1 });
        assert_eq!(resolutions_from(&narrow), vec![150, 200, 300, 400, 600]);
        assert_eq!(nearest(&[75, 150, 300, 600], 240), 300);
        assert_eq!(nearest(&[75, 150, 300, 600], 200), 150);
    }
}
