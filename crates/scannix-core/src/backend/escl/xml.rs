//! eSCL XML: a tiny element tree on top of quick-xml (namespace prefixes dropped), parsers for
//! `ScannerCapabilities` and `ScannerStatus`, and the `ScanSettings` request writer.
//!
//! Lengths in eSCL are in 1/300 inch.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::model::{ColorMode, InputSource, ScanArea, ScannerCapabilities, ScannerStatus, SourceCapabilities};
use crate::{Error, Result, limits};

pub const UNITS_PER_INCH: f32 = 300.0;

pub fn units_to_mm(u: f32) -> f32 {
    u / UNITS_PER_INCH * 25.4
}

pub fn mm_to_units(mm: f32) -> u32 {
    (mm / 25.4 * UNITS_PER_INCH).round().max(0.0) as u32
}

/// An XML element with its local name (prefix removed), text and children.
#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub text: String,
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// Follow a path of child names.
    pub fn path(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |n, p| n.child(p))
    }

    pub fn text_of(&self, path: &[&str]) -> Option<&str> {
        self.path(path).map(|n| n.text.trim()).filter(|t| !t.is_empty())
    }

    pub fn num_of(&self, path: &[&str]) -> Option<f32> {
        self.text_of(path)?.parse().ok()
    }

    /// Every descendant with this name, depth first.
    pub fn descendants<'a>(&'a self, name: &'a str, out: &mut Vec<&'a Node>) {
        for c in &self.children {
            if c.name == name {
                out.push(c);
            }
            c.descendants(name, out);
        }
    }
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or_default().to_string()
}

/// Parse a document into its root element.
pub fn parse(xml: &str) -> Result<Node> {
    let too_big = || Error::Device("the scanner sent an oversized or too deeply nested answer".into());
    if xml.len() > limits::MAX_XML_BYTES {
        return Err(too_big());
    }
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut nodes = 0usize;
    loop {
        let ev = reader.read_event().map_err(|e| Error::Device(format!("bad XML from scanner: {e}")))?;
        if matches!(ev, Event::Start(_) | Event::Empty(_)) {
            nodes += 1;
            if nodes > limits::MAX_XML_NODES {
                return Err(too_big());
            }
        }
        match ev {
            Event::Start(e) => {
                if stack.len() > limits::MAX_XML_DEPTH {
                    return Err(too_big());
                }
                stack.push(Node { name: local(e.name().as_ref()), ..Default::default() })
            }
            Event::Empty(e) => {
                let n = Node { name: local(e.name().as_ref()), ..Default::default() };
                stack.last_mut().unwrap().children.push(n);
            }
            Event::Text(t) => stack.last_mut().unwrap().text.push_str(&t.xml10_content()),
            Event::CData(t) => stack.last_mut().unwrap().text.push_str(&t),
            Event::GeneralRef(r) => {
                // Entities such as &amp; arrive separately in quick-xml 0.38+.
                let name = r.to_string();
                let txt = match name.as_str() {
                    "amp" => "&".to_string(),
                    "lt" => "<".to_string(),
                    "gt" => ">".to_string(),
                    "quot" => "\"".to_string(),
                    "apos" => "'".to_string(),
                    n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32).map(String::from).unwrap_or_default(),
                    n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32).map(String::from).unwrap_or_default(),
                    _ => String::new(),
                };
                stack.last_mut().unwrap().text.push_str(&txt);
            }
            Event::End(_) => {
                let n = stack.pop().unwrap();
                match stack.last_mut() {
                    Some(parent) => parent.children.push(n),
                    None => return Err(Error::Device("unbalanced XML from scanner".into())),
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    stack
        .pop()
        .and_then(|root| root.children.into_iter().next())
        .ok_or_else(|| Error::Device("empty XML from scanner".into()))
}

// ── Capabilities ────────────────────────────────────────────────────────────

/// Capabilities as eSCL describes them, plus the details needed to build requests.
#[derive(Debug, Clone, PartialEq)]
pub struct EsclCaps {
    pub version: String,
    pub make_and_model: Option<String>,
    pub uuid: Option<String>,
    pub sources: Vec<EsclSource>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EsclSource {
    pub source: InputSource,
    pub max_width: f32,
    pub max_height: f32,
    pub resolutions: Vec<u32>,
    /// eSCL colour mode names, e.g. `RGB24`.
    pub color_modes: Vec<String>,
    /// MIME types, e.g. `image/jpeg`.
    pub formats: Vec<String>,
}

const STANDARD_DPI: [u32; 8] = [75, 100, 150, 200, 300, 400, 600, 1200];

fn parse_input_caps(caps: &Node, source: InputSource) -> EsclSource {
    let mut resolutions = Vec::new();
    let mut color_modes = Vec::new();
    let mut formats = Vec::new();
    let mut profiles = Vec::new();
    caps.descendants("SettingProfile", &mut profiles);
    for p in profiles {
        let mut modes = Vec::new();
        p.descendants("ColorMode", &mut modes);
        color_modes.extend(modes.iter().map(|m| m.text.trim().to_string()));
        let mut f = Vec::new();
        p.descendants("DocumentFormatExt", &mut f);
        p.descendants("DocumentFormat", &mut f);
        formats.extend(f.iter().map(|m| m.text.trim().to_string()));
        let mut discrete = Vec::new();
        p.descendants("DiscreteResolution", &mut discrete);
        for d in discrete {
            if let Some(x) = d.num_of(&["XResolution"]) {
                resolutions.push(x as u32);
            }
        }
        let mut ranges = Vec::new();
        p.descendants("XResolutionRange", &mut ranges);
        for r in ranges {
            let (lo, hi) = (r.num_of(&["Min"]).unwrap_or(75.0) as u32, r.num_of(&["Max"]).unwrap_or(600.0) as u32);
            resolutions.extend(STANDARD_DPI.iter().copied().filter(|d| (lo..=hi).contains(d)));
        }
    }
    resolutions.sort_unstable();
    resolutions.dedup();
    color_modes.sort();
    color_modes.dedup();
    formats.sort();
    formats.dedup();
    EsclSource {
        source,
        max_width: caps.num_of(&["MaxWidth"]).unwrap_or(2550.0),
        max_height: caps.num_of(&["MaxHeight"]).unwrap_or(3508.0),
        resolutions,
        color_modes,
        formats,
    }
}

pub fn parse_capabilities(xml: &str) -> Result<EsclCaps> {
    let root = parse(xml)?;
    if root.name != "ScannerCapabilities" {
        return Err(Error::Device(format!("expected ScannerCapabilities, got {}", root.name)));
    }
    let mut sources = Vec::new();
    if let Some(p) = root.path(&["Platen", "PlatenInputCaps"]) {
        sources.push(parse_input_caps(p, InputSource::Flatbed));
    }
    if let Some(adf) = root.child("Adf") {
        let simplex = adf.child("AdfSimplexInputCaps").map(|c| parse_input_caps(c, InputSource::Adf));
        let duplex_caps = adf.child("AdfDuplexInputCaps").map(|c| parse_input_caps(c, InputSource::AdfDuplex));
        let mut opts = Vec::new();
        adf.descendants("AdfOption", &mut opts);
        let duplex_flag = opts.iter().any(|o| o.text.trim() == "Duplex");
        if let Some(s) = &simplex {
            sources.push(s.clone());
        }
        match (duplex_caps, &simplex) {
            (Some(d), _) => sources.push(d),
            (None, Some(s)) if duplex_flag => sources.push(EsclSource { source: InputSource::AdfDuplex, ..s.clone() }),
            _ => {}
        }
    }
    Ok(EsclCaps {
        version: root.text_of(&["Version"]).unwrap_or("2.0").to_string(),
        make_and_model: root.text_of(&["MakeAndModel"]).map(str::to_string),
        uuid: root.text_of(&["UUID"]).map(|u| u.trim_start_matches("urn:uuid:").to_lowercase()),
        sources,
    })
}

/// eSCL colour mode name for ours, picking the best the source offers.
pub fn escl_color_mode(src: &EsclSource, mode: ColorMode) -> Option<&'static str> {
    let wanted: &[&'static str] = match mode {
        ColorMode::Color => &["RGB24", "RGB48"],
        ColorMode::Grayscale => &["Grayscale8", "Grayscale16"],
        ColorMode::BlackWhite => &["BlackAndWhite1", "Grayscale8"],
    };
    wanted.iter().copied().find(|w| src.color_modes.iter().any(|m| m == w))
}

fn our_color_modes(src: &EsclSource) -> Vec<ColorMode> {
    [ColorMode::Color, ColorMode::Grayscale, ColorMode::BlackWhite]
        .into_iter()
        .filter(|m| escl_color_mode(src, *m).is_some())
        .collect()
}

impl EsclCaps {
    pub fn source(&self, s: InputSource) -> Option<&EsclSource> {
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
                    color_modes: our_color_modes(s),
                    max_width_mm: units_to_mm(s.max_width),
                    max_height_mm: units_to_mm(s.max_height),
                })
                .collect(),
        }
    }
}

/// Lossless when the scanner offers it, else JPEG.
pub fn pick_format(src: &EsclSource) -> &'static str {
    if src.formats.iter().any(|f| f == "image/png") {
        "image/png"
    } else {
        "image/jpeg"
    }
}

// ── Status ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EsclStatus {
    pub state: String,
    pub adf_state: Option<String>,
}

pub fn parse_status(xml: &str) -> Result<EsclStatus> {
    let root = parse(xml)?;
    Ok(EsclStatus {
        state: root.text_of(&["State"]).unwrap_or("Unknown").to_string(),
        adf_state: root.text_of(&["AdfState"]).map(str::to_string),
    })
}

impl EsclStatus {
    pub fn to_model(&self) -> ScannerStatus {
        let adf = self.adf_state.as_deref().unwrap_or("");
        if adf.contains("Jam") || adf.contains("Mispick") {
            return ScannerStatus::PaperJam;
        }
        if adf.contains("HatchOpen") {
            return ScannerStatus::CoverOpen;
        }
        match self.state.as_str() {
            "Idle" => ScannerStatus::Idle,
            "Processing" | "Testing" => ScannerStatus::Processing,
            "Down" => ScannerStatus::Offline,
            _ => ScannerStatus::Unknown,
        }
    }
}

// ── ScanSettings request ────────────────────────────────────────────────────

pub struct SettingsRequest<'a> {
    pub version: &'a str,
    pub source: InputSource,
    pub dpi: u32,
    pub color_mode: &'a str,
    pub format: &'a str,
    /// Region in mm; `None` = the whole area of the source.
    pub area: Option<ScanArea>,
    pub max_width: f32,
    pub max_height: f32,
}

fn version_at_least(v: &str, major: u32, minor: u32) -> bool {
    let mut it = v.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (a, b) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
    (a, b) >= (major, minor)
}

pub fn scan_settings_xml(r: &SettingsRequest) -> String {
    let (x, y, w, h) = match r.area {
        Some(a) => (mm_to_units(a.x_mm), mm_to_units(a.y_mm), mm_to_units(a.width_mm), mm_to_units(a.height_mm)),
        None => (0, 0, r.max_width.round() as u32, r.max_height.round() as u32),
    };
    let w = w.min(r.max_width.round() as u32);
    let h = h.min(r.max_height.round() as u32);
    let input = if r.source == InputSource::Flatbed { "Platen" } else { "Feeder" };
    let format = if version_at_least(r.version, 2, 1) {
        format!("<scan:DocumentFormatExt>{}</scan:DocumentFormatExt>", r.format)
    } else {
        format!("<pwg:DocumentFormat>{}</pwg:DocumentFormat>", r.format)
    };
    let duplex = if r.source == InputSource::AdfDuplex { "\n  <scan:Duplex>true</scan:Duplex>" } else { "" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<scan:ScanSettings xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm">
  <pwg:Version>{version}</pwg:Version>
  <pwg:ScanRegions>
    <pwg:ScanRegion>
      <pwg:ContentRegionUnits>escl:ThreeHundredthsOfInches</pwg:ContentRegionUnits>
      <pwg:XOffset>{x}</pwg:XOffset>
      <pwg:YOffset>{y}</pwg:YOffset>
      <pwg:Width>{w}</pwg:Width>
      <pwg:Height>{h}</pwg:Height>
    </pwg:ScanRegion>
  </pwg:ScanRegions>
  {format}
  <pwg:InputSource>{input}</pwg:InputSource>
  <scan:ColorMode>{mode}</scan:ColorMode>
  <scan:XResolution>{dpi}</scan:XResolution>
  <scan:YResolution>{dpi}</scan:YResolution>{duplex}
</scan:ScanSettings>
"#,
        version = r.version,
        mode = r.color_mode,
        dpi = r.dpi,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like a real multifunction device's answer (made-up model and identifiers).
    pub const CAPS_MFP: &str = include_str!("fixtures/caps_mfp.xml");
    /// A small flatbed-only scanner that describes resolutions as a range (made up).
    pub const CAPS_FLATBED_RANGE: &str = include_str!("fixtures/caps_flatbed_range.xml");

    #[test]
    fn parses_a_multifunction_device() {
        let c = parse_capabilities(CAPS_MFP).unwrap();
        assert_eq!(c.version, "2.63");
        assert_eq!(c.make_and_model.as_deref(), Some("Example Imaging MF-4200"));
        assert_eq!(c.uuid.as_deref(), Some("4509a320-00a0-008f-00b6-002507510eca"));
        let kinds: Vec<_> = c.sources.iter().map(|s| s.source).collect();
        assert_eq!(kinds, vec![InputSource::Flatbed, InputSource::Adf, InputSource::AdfDuplex]);
        let platen = c.source(InputSource::Flatbed).unwrap();
        assert_eq!(platen.resolutions, vec![75, 100, 150, 200, 300, 600, 1200]);
        assert_eq!(platen.color_modes, vec!["BlackAndWhite1", "Grayscale8", "RGB24"]);
        assert!(platen.formats.contains(&"image/jpeg".to_string()));
        assert_eq!(pick_format(platen), "image/jpeg");
        // 2550 × 3508 units = 215.9 × 297.0 mm.
        let m = c.to_model();
        assert!((m.sources[0].max_width_mm - 215.9).abs() < 0.1);
        assert!((m.sources[0].max_height_mm - 297.0).abs() < 0.1);
        assert_eq!(m.sources[0].color_modes, vec![ColorMode::Color, ColorMode::Grayscale, ColorMode::BlackWhite]);
        // The feeder has a longer maximum (legal paper).
        assert!(m.sources[1].max_height_mm > 350.0);
    }

    #[test]
    fn duplex_from_adf_option_reuses_simplex_caps() {
        let c = parse_capabilities(CAPS_FLATBED_RANGE).unwrap();
        let kinds: Vec<_> = c.sources.iter().map(|s| s.source).collect();
        assert_eq!(kinds, vec![InputSource::Flatbed, InputSource::Adf, InputSource::AdfDuplex]);
        // Resolution range 100–600 becomes the standard steps inside it.
        assert_eq!(c.sources[0].resolutions, vec![100, 150, 200, 300, 400, 600]);
        assert_eq!(pick_format(&c.sources[0]), "image/png");
        assert_eq!(c.make_and_model.as_deref(), Some("Example & Sons Flat-1"));
        // No colour: only grey and B&W.
        assert_eq!(c.to_model().sources[0].color_modes, vec![ColorMode::Grayscale, ColorMode::BlackWhite]);
    }

    #[test]
    fn rejects_other_documents() {
        assert!(parse_capabilities("<html><body>Login</body></html>").is_err());
        assert!(parse_capabilities("not xml at all <").is_err());
    }

    #[test]
    fn status_maps_to_our_states() {
        let s = |state: &str, adf: Option<&str>| {
            let adf = adf.map(|a| format!("<scan:AdfState>{a}</scan:AdfState>")).unwrap_or_default();
            parse_status(&format!(
                r#"<?xml version="1.0"?><scan:ScannerStatus xmlns:scan="x" xmlns:pwg="y"><pwg:Version>2.6</pwg:Version><pwg:State>{state}</pwg:State>{adf}</scan:ScannerStatus>"#
            ))
            .unwrap()
            .to_model()
        };
        assert_eq!(s("Idle", None), ScannerStatus::Idle);
        assert_eq!(s("Idle", Some("ScannerAdfEmpty")), ScannerStatus::Idle);
        assert_eq!(s("Processing", Some("ScannerAdfProcessing")), ScannerStatus::Processing);
        assert_eq!(s("Stopped", Some("ScannerAdfJam")), ScannerStatus::PaperJam);
        assert_eq!(s("Stopped", Some("ScannerAdfHatchOpen")), ScannerStatus::CoverOpen);
        assert_eq!(s("Down", None), ScannerStatus::Offline);
    }

    #[test]
    fn settings_xml_round_trips_through_the_parser() {
        let xml = scan_settings_xml(&SettingsRequest {
            version: "2.63",
            source: InputSource::AdfDuplex,
            dpi: 300,
            color_mode: "RGB24",
            format: "image/jpeg",
            area: Some(ScanArea { x_mm: 10.0, y_mm: 20.0, width_mm: 100.0, height_mm: 150.0 }),
            max_width: 2550.0,
            max_height: 4200.0,
        });
        let n = parse(&xml).unwrap();
        assert_eq!(n.name, "ScanSettings");
        assert_eq!(n.text_of(&["InputSource"]), Some("Feeder"));
        assert_eq!(n.text_of(&["Duplex"]), Some("true"));
        assert_eq!(n.text_of(&["DocumentFormatExt"]), Some("image/jpeg"));
        assert_eq!(n.text_of(&["ColorMode"]), Some("RGB24"));
        let region = n.path(&["ScanRegions", "ScanRegion"]).unwrap();
        assert_eq!(region.num_of(&["XOffset"]), Some(118.0));
        assert_eq!(region.num_of(&["Width"]), Some(1181.0));
        assert_eq!(region.num_of(&["Height"]), Some(1772.0));
    }

    #[test]
    fn old_devices_get_document_format_and_no_duplex_flag() {
        let xml = scan_settings_xml(&SettingsRequest {
            version: "2.0",
            source: InputSource::Flatbed,
            dpi: 150,
            color_mode: "Grayscale8",
            format: "image/jpeg",
            area: None,
            max_width: 2550.0,
            max_height: 3508.0,
        });
        let n = parse(&xml).unwrap();
        assert_eq!(n.text_of(&["DocumentFormat"]), Some("image/jpeg"));
        assert!(n.child("DocumentFormatExt").is_none());
        assert!(n.child("Duplex").is_none());
        assert_eq!(n.text_of(&["InputSource"]), Some("Platen"));
        assert_eq!(n.num_of(&["ScanRegions", "ScanRegion", "Height"]), Some(3508.0));
    }
}
