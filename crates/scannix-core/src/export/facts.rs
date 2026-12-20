//! What a document says about itself, for smart file names: its date, who sent it, and what
//! kind of paper it is. Read from the recognised text, in Dutch and English.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use chrono::{Datelike, Local, NaiveDate};
use regex::Regex;

use crate::model::{ItemKind, PageDocument};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocFacts {
    pub date: Option<NaiveDate>,
    pub sender: Option<String>,
    /// What the sender was recognised by (a web or mail domain, or the letterhead line), so a
    /// correction can be remembered for next time.
    pub sender_key: Option<String>,
    pub kind: &'static str,
}

const MONTHS: [(&str, u32); 24] = [
    ("jan", 1), ("feb", 2), ("mrt", 3), ("mar", 3), ("apr", 4), ("mei", 5), ("may", 5), ("jun", 6),
    ("jul", 7), ("aug", 8), ("sep", 9), ("okt", 10), ("oct", 10), ("nov", 11), ("dec", 12),
    ("januari", 1), ("februari", 2), ("maart", 3), ("april", 4), ("juni", 6), ("juli", 7), ("augustus", 8), ("oktober", 10), ("march", 3),
];

static NUMERIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{1,2})[-./](\d{1,2})[-./](\d{4}|\d{2})\b|\b(\d{4})-(\d{2})-(\d{2})\b").unwrap());
static WRITTEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,2})\s+([a-z]{3,9})\.?\s+(\d{4})\b").unwrap());
static DATE_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)factuurdatum|invoice date|dagtekening|datum|date|verzonden|issued").unwrap());
static BIRTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)geboren|geboorte|birth|\bdob\b|vervaldatum|due date|te betalen voor").unwrap());
static DOMAIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:@|www\.|https?://)([a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:nl|be|com|org|eu|net|de|uk|io))\b").unwrap());

/// Mail and web services that say nothing about who sent the letter.
const GENERIC_DOMAINS: [&str; 8] = ["gmail", "hotmail", "outlook", "live", "yahoo", "icloud", "ziggo", "kpnmail"];

/// Lines that look like a heading but are not a sender.
const NOT_SENDER: [&str; 14] =
    ["factuur", "invoice", "nota", "kassabon", "receipt", "bon", "page", "pagina", "datum", "date", "betreft", "subject", "geachte", "dear"];

/// Dates in a line of text.
fn dates_in(line: &str) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    for c in NUMERIC.captures_iter(line) {
        let d = if let Some(y) = c.get(4) {
            NaiveDate::from_ymd_opt(y.as_str().parse().unwrap_or(0), c[5].parse().unwrap_or(0), c[6].parse().unwrap_or(0))
        } else {
            let mut y: i32 = c[3].parse().unwrap_or(0);
            if y < 100 {
                y += 2000;
            }
            // Day first, as in the Netherlands and most of Europe.
            NaiveDate::from_ymd_opt(y, c[2].parse().unwrap_or(0), c[1].parse().unwrap_or(0))
        };
        out.extend(d);
    }
    for c in WRITTEN.captures_iter(line) {
        let name = c[2].to_lowercase();
        if let Some(&(_, m)) = MONTHS.iter().find(|(n, _)| name == *n || (name.len() >= 3 && name.starts_with(n) && n.len() == 3)) {
            out.extend(NaiveDate::from_ymd_opt(c[3].parse().unwrap_or(0), m, c[1].parse().unwrap_or(0)));
        }
    }
    let today = Local::now().date_naive();
    out.retain(|d| d.year() >= 1950 && *d <= today + chrono::Duration::days(366));
    out
}

/// The document's own date: one next to a word like "Datum" first, then the first date in the
/// text. Birth dates and payment deadlines don't count.
pub fn doc_date(text: &str) -> Option<NaiveDate> {
    let lines: Vec<&str> = text.lines().collect();
    let usable = |i: usize| !BIRTH.is_match(lines[i]);
    for (i, l) in lines.iter().enumerate() {
        if DATE_LABEL.is_match(l) && usable(i) {
            // The date is on the label's line or just below it.
            if let Some(d) = dates_in(l).into_iter().next().or_else(|| lines.get(i + 1).and_then(|n| dates_in(n).into_iter().next())) {
                return Some(d);
            }
        }
    }
    (0..lines.len()).filter(|&i| usable(i)).find_map(|i| dates_in(lines[i]).into_iter().next())
}

fn title_case(s: &str) -> String {
    s.split(['-', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Who sent it: a remembered name for its domain or letterhead first, then the organisation's
/// own web or mail domain, then the first heading-like line at the top of the page.
pub fn sender(text: &str, learned: &BTreeMap<String, String>) -> (Option<String>, Option<String>) {
    let head: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(12).collect();
    for c in DOMAIN.captures_iter(text) {
        let domain = c[1].to_lowercase();
        let name = domain.split('.').rev().nth(1).unwrap_or(&domain).to_string();
        if GENERIC_DOMAINS.contains(&name.as_str()) {
            continue;
        }
        if let Some(n) = learned.get(&domain) {
            return (Some(n.clone()), Some(domain));
        }
        return (Some(title_case(&name)), Some(domain));
    }
    for l in head {
        let letters = l.chars().filter(|c| c.is_alphabetic()).count();
        let lower = l.to_lowercase();
        if letters < 3 || letters * 10 < l.chars().count() * 7 || l.chars().count() > 40 {
            continue;
        }
        if NOT_SENDER.iter().any(|w| lower.starts_with(w)) {
            continue;
        }
        let key = lower.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some(n) = learned.get(&key) {
            return (Some(n.clone()), Some(key));
        }
        let name = if l.chars().all(|c| !c.is_lowercase()) { title_case(&lower) } else { l.to_string() };
        return (Some(name), Some(key));
    }
    (None, None)
}

/// Invoice, receipt, letter, photo or document.
pub fn kind(text: &str, item: ItemKind) -> &'static str {
    let t = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    match item {
        ItemKind::Photo => "Photo",
        ItemKind::Receipt => "Receipt",
        _ if has(&["factuur", "invoice", "nota nr", "factuurnummer"]) => "Invoice",
        _ if has(&["kassabon", "receipt", "pinbetaling", "bonnummer"]) => "Receipt",
        _ if has(&["geachte", "dear ", "met vriendelijke groet", "kind regards", "yours sincerely"]) => "Letter",
        _ => "Document",
    }
}

/// Facts for a file: its first page's text decides the sender, all its text the date.
pub fn of(pages: &[PageDocument], learned: &BTreeMap<String, String>) -> DocFacts {
    let first = pages.iter().find_map(|p| p.ocr_text.as_deref()).unwrap_or("");
    let all: String = pages.iter().filter_map(|p| p.ocr_text.as_deref()).collect::<Vec<_>>().join("\n");
    let (sender, sender_key) = sender(first, learned);
    DocFacts {
        date: doc_date(first).or_else(|| doc_date(&all)),
        sender,
        sender_key,
        kind: kind(first, pages.first().map_or(ItemKind::Unknown, |p| p.kind)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BILL: &str = "Energie Direct B.V.\nPostbus 123, 1000 AB Amsterdam\nwww.energiedirect.nl\n\nDhr. J. Jansen\nGeboortedatum 12-03-1984\n\nFactuurdatum: 14 november 2026\nFactuurnummer 2026-0042\nTe betalen voor 28-11-2026\n\nGeachte heer Jansen,";
    const LETTER: &str = "GEMEENTE UTRECHT\nPostbus 16200\n\nBetreft: uw aanvraag\nDatum\n3 februari 2026\n\nGeachte mevrouw,\nMet vriendelijke groet";

    #[test]
    fn reads_date_sender_and_kind_of_an_invoice() {
        let none = BTreeMap::new();
        assert_eq!(doc_date(BILL), NaiveDate::from_ymd_opt(2026, 11, 14));
        assert_eq!(sender(BILL, &none).0.as_deref(), Some("Energiedirect"));
        assert_eq!(kind(BILL, ItemKind::Document), "Invoice");
    }

    #[test]
    fn reads_a_letter_with_the_date_below_its_label() {
        let none = BTreeMap::new();
        assert_eq!(doc_date(LETTER), NaiveDate::from_ymd_opt(2026, 2, 3));
        assert_eq!(sender(LETTER, &none).0.as_deref(), Some("Gemeente Utrecht"));
        assert_eq!(kind(LETTER, ItemKind::Document), "Letter");
    }

    #[test]
    fn a_correction_is_remembered() {
        let mut learned = BTreeMap::new();
        learned.insert("energiedirect.nl".to_string(), "Energie Direct".to_string());
        let (name, key) = sender(BILL, &learned);
        assert_eq!(name.as_deref(), Some("Energie Direct"));
        assert_eq!(key.as_deref(), Some("energiedirect.nl"));
    }

    #[test]
    fn nothing_found_gives_nothing() {
        let none = BTreeMap::new();
        assert_eq!(doc_date("no dates here"), None);
        assert_eq!(sender("", &none), (None, None));
        assert_eq!(kind("", ItemKind::Photo), "Photo");
    }
}
