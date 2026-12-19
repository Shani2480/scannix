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
}

/// Tokens the UI offers, with what each stands for.
pub const TOKENS: &[(&str, &str)] = &[
    ("{group}", "document name"),
    ("{YYYY-MM-DD}", "date"),
    ("{time}", "time (HH-MM)"),
    ("{index}", "file number"),
    ("{page}", "page number"),
];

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
    match p.page {
        Some(n) if s.contains("{page}") => s = s.replace("{page}", &format!("{n:03}")),
        Some(n) => s = format!("{s}_p{n:03}"),
        None => s = s.replace("{page}", ""),
    }
    sanitize(&s)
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
        NameParts { group: "Tax receipts 2026", index: 3, page, when: Local.with_ymd_and_hms(2026, 3, 9, 14, 5, 0).unwrap() }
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
