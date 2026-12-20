//! File names from a template such as `{group}_{YYYY-MM-DD}`.

use chrono::{DateTime, Local};

/// What a template can refer to.
pub struct NameParts<'a> {
    pub group: &'a str,
    /// Counts files in this export, from 1.
    pub index: usize,
    /// Page number within its document, from 1 (per-page files only).
    pub page: Option<usize>,
    pub when: DateTime<Local>,
    /// What the document says about itself, for `{doc-date}`, `{sender}` and `{kind}`.
    pub facts: Option<&'a super::facts::DocFacts>,
}

/// Tokens the UI offers, with what each stands for.
pub const TOKENS: &[(&str, &str)] = &[
    ("{group}", "document name"),
    ("{YYYY-MM-DD}", "date"),
    ("{time}", "time (HH-MM)"),
    ("{index}", "file number"),
    ("{page}", "page number"),
    ("{doc-date}", "date on the document"),
    ("{sender}", "sender"),
    ("{kind}", "invoice, receipt, letter …"),
];

/// The template reads what's written on the pages (they need recognised text).
pub fn uses_facts(template: &str) -> bool {
    ["{doc-date}", "{sender}", "{kind}"].iter().any(|t| template.contains(t))
}

/// Fill in a template and make the result safe as a file name (no extension).
pub fn render(template: &str, p: &NameParts) -> String {
    let date = p.when.format("%Y-%m-%d").to_string();
    let mut s = template
        .replace("{group}", p.group)
        .replace("{YYYY-MM-DD}", &date)
        .replace("{date}", &date)
        .replace("{YYYY}", &p.when.format("%Y").to_string())
        .replace("{MM}", &p.when.format("%m").to_string())
        .replace("{DD}", &p.when.format("%d").to_string())
        .replace("{time}", &p.when.format("%H-%M").to_string())
        .replace("{index}", &format!("{:02}", p.index));
    if uses_facts(&s) {
        let f = p.facts.cloned().unwrap_or_default();
        // Fallbacks: today's date, "Document"; no sender leaves its place out.
        s = s
            .replace("{doc-date}", &f.date.map_or(date.clone(), |d| d.format("%Y-%m-%d").to_string()))
            .replace("{kind}", if f.kind.is_empty() { "Document" } else { f.kind })
            .replace("{sender}", f.sender.as_deref().unwrap_or(""));
        s = tidy_gaps(&s);
    }
    match p.page {
        Some(n) if s.contains("{page}") => s = s.replace("{page}", &format!("{n:03}")),
        Some(n) => s = format!("{s}_p{n:03}"),
        None => s = s.replace("{page}", ""),
    }
    sanitize(&s)
}

/// Collapse separators left behind by an empty part ("2026-03-09__Invoice" → "2026-03-09_Invoice").
fn tidy_gaps(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let sep = matches!(c, '_' | ' ' | '-');
        if sep && out.chars().last().is_some_and(|l| matches!(l, '_' | ' ' | '-')) {
            continue;
        }
        out.push(c);
    }
    out.trim_matches(|c| matches!(c, '_' | ' ' | '-')).to_string()
}

/// Replace characters that aren't allowed in file names on Linux, Windows or macOS.
pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '-' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let mut out: String = trimmed.chars().take(120).collect();
    // Names Windows reserves.
    let upper = out.to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "COM1", "LPT1"].contains(&upper.as_str()) {
        out.push('_');
    }
    if out.is_empty() { "Scan".into() } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn parts(page: Option<usize>) -> NameParts<'static> {
        NameParts { group: "Tax receipts 2026", index: 3, page, when: Local.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap(), facts: None }
    }

    #[test]
    fn fills_in_what_the_document_says() {
        let f = super::super::facts::DocFacts {
            date: chrono::NaiveDate::from_ymd_opt(2026, 11, 14),
            sender: Some("Energie Direct".into()),
            sender_key: None,
            kind: "Invoice",
        };
        let p = NameParts { facts: Some(&f), ..parts(None) };
        assert_eq!(render("{doc-date} {sender} {kind}", &p), "2026-11-14 Energie Direct Invoice");
        // Nothing found: today's date, no sender, "Document".
        let none = super::super::facts::DocFacts::default();
        let p = NameParts { facts: Some(&none), ..parts(None) };
        assert_eq!(render("{doc-date}_{sender}_{kind}", &p), "2026-03-09_Document");
    }

    #[test]
    fn fills_in_tokens() {
        assert_eq!(render("{group}_{YYYY-MM-DD}", &parts(None)), "Tax receipts 2026_2026-03-09");
        assert_eq!(render("{index} {group} {time}", &parts(None)), "03 Tax receipts 2026 14-05");
        assert_eq!(render("{group}-{page}", &parts(Some(7))), "Tax receipts 2026-007");
        // Per-page files always get a page number.
        assert_eq!(render("{group}", &parts(Some(2))), "Tax receipts 2026_p002");
    }

    #[test]
    fn makes_names_safe() {
        assert_eq!(sanitize("a/b\\c:d*e?"), "a-b-c-d-e-");
        assert_eq!(sanitize("  ..  "), "Scan");
        assert_eq!(sanitize("con"), "con_");
        assert_eq!(sanitize(&"x".repeat(300)).len(), 120);
    }
}
