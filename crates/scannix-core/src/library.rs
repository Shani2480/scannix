//! The scan library: every file Scannix exports, with what it says about itself (text, kind,
//! sender, date) and a small thumbnail, so it can be found again. Kept in the app's data folder;
//! files that were moved or deleted drop out when the library is next listed.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::Result;

/// The library keeps at most this many files (the oldest leave first).
pub const MAX_ENTRIES: usize = 10_000;
/// Text kept per file, enough to search a long document.
pub const MAX_TEXT: usize = 40_000;
const FILE: &str = "library.json";
const THUMBS: &str = "thumbs";

/// One exported file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
        pub id: Uuid,
        /// Absolute path of the file.
        pub path: String,
        /// The file name, without the folder.
        pub name: String,
        /// The document's name in Scannix when it was exported.
        pub document: String,
        pub pages: u32,
        /// When it was exported (RFC 3339).
        pub exported: String,
        /// Invoice, Receipt, Letter, Photo or Document.
        pub kind: String,
        pub sender: Option<String>,
        /// The date written on the document (YYYY-MM-DD), when one was found.
        pub doc_date: Option<String>,
        /// The recognised text (may be empty); left out of listings, see `snippet`.
        #[serde(default)]
        pub text: String,
        /// A line of the text around the search words, for listings.
        #[serde(default)]
        pub snippet: Option<String>,
}

/// What an export hands to the library for each file it finished.
#[derive(Debug, Clone)]
pub struct NewEntry {
    pub entry: LibraryEntry,
    /// A small JPEG of the first page.
    pub thumb: Vec<u8>,
}

pub struct Library {
    /// None: kept in memory only (demo runs and tests that don't need a folder).
    dir: Option<PathBuf>,
    entries: Mutex<Vec<LibraryEntry>>,
    /// Thumbnails of an in-memory library.
    memory_thumbs: Mutex<std::collections::HashMap<Uuid, Vec<u8>>>,
}

impl Library {
    pub fn open(dir: Option<PathBuf>) -> Self {
        let entries = dir
            .as_ref()
            .and_then(|d| fs::read(d.join(FILE)).ok())
            .and_then(|b| serde_json::from_slice::<Vec<LibraryEntry>>(&b).ok())
            .unwrap_or_default();
        Self { dir, entries: Mutex::new(entries), memory_thumbs: Mutex::default() }
    }

    /// The thumbnail of a file the library knows (a small JPEG).
    pub fn thumb(&self, id: Uuid) -> Option<Vec<u8>> {
        self.get(id)?;
        match self.thumb_path(id) {
            Some(p) => fs::read(p).ok(),
            None => self.memory_thumbs.lock().unwrap().get(&id).cloned(),
        }
    }

    pub fn thumb_path(&self, id: Uuid) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(THUMBS).join(format!("{id}.jpg")))
    }

    fn save(&self, entries: &[LibraryEntry]) -> Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        fs::write(&tmp, serde_json::to_vec(entries).map_err(|e| crate::error::Error::Invalid(e.to_string()))?)?;
        fs::rename(tmp, dir.join(FILE))?;
        Ok(())
    }

    fn forget_thumbs(&self, gone: &[LibraryEntry]) {
        let mut memory = self.memory_thumbs.lock().unwrap();
        for e in gone {
            memory.remove(&e.id);
            if let Some(p) = self.thumb_path(e.id) {
                let _ = fs::remove_file(p);
            }
        }
    }

    /// Record files an export wrote. A file written again at the same path replaces its entry.
    pub fn add(&self, new: Vec<NewEntry>) -> Result<()> {
        if new.is_empty() {
            return Ok(());
        }
        let mut entries = self.entries.lock().unwrap();
        let mut gone = Vec::new();
        for n in new {
            if let Some(i) = entries.iter().position(|e| e.path == n.entry.path) {
                gone.push(entries.remove(i));
            }
            if let (Some(p), false) = (self.thumb_path(n.entry.id), n.thumb.is_empty()) {
                if let Some(parent) = p.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(p, &n.thumb)?;
            } else if self.dir.is_none() {
                self.memory_thumbs.lock().unwrap().insert(n.entry.id, n.thumb.clone());
            }
            let mut e = n.entry;
            if e.text.len() > MAX_TEXT {
                let mut cut = MAX_TEXT;
                while !e.text.is_char_boundary(cut) {
                    cut -= 1;
                }
                e.text.truncate(cut);
            }
            entries.push(e);
        }
        if entries.len() > MAX_ENTRIES {
            let extra = entries.len() - MAX_ENTRIES;
            gone.extend(entries.drain(..extra));
        }
        self.forget_thumbs(&gone);
        self.save(&entries)
    }

    /// Files matching every word of `query` (in name, document, sender, kind and text) and the
    /// kind filter, newest first. Files no longer on disk leave the library here.
    pub fn list(&self, query: &str, kind: Option<&str>) -> Result<Vec<LibraryEntry>> {
        let mut entries = self.entries.lock().unwrap();
        let (kept, gone): (Vec<_>, Vec<_>) = entries.drain(..).partition(|e| Path::new(&e.path).is_file());
        *entries = kept;
        if !gone.is_empty() {
            self.forget_thumbs(&gone);
            self.save(&entries)?;
        }
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut out: Vec<LibraryEntry> = entries
            .iter()
            .filter(|e| kind.is_none_or(|k| e.kind.eq_ignore_ascii_case(k)))
            .filter_map(|e| {
                let hay = format!("{} {} {} {} {} {}", e.name, e.document, e.sender.as_deref().unwrap_or(""), e.kind, e.doc_date.as_deref().unwrap_or(""), e.text).to_lowercase();
                if !words.iter().all(|w| hay.contains(w)) {
                    return None;
                }
                Some(LibraryEntry { snippet: snippet(&e.text, &words), text: String::new(), ..e.clone() })
            })
            .collect();
        out.reverse();
        Ok(out)
    }

    pub fn get(&self, id: Uuid) -> Option<LibraryEntry> {
        self.entries.lock().unwrap().iter().find(|e| e.id == id).cloned()
    }

    /// Take a file out of the library (the file itself stays).
    pub fn forget(&self, id: Uuid) -> Result<()> {
        let mut entries = self.entries.lock().unwrap();
        let gone: Vec<_> = entries.iter().filter(|e| e.id == id).cloned().collect();
        entries.retain(|e| e.id != id);
        self.forget_thumbs(&gone);
        self.save(&entries)
    }

    pub fn len(&self) -> usize {
        self.entries.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// About 140 characters of `text` around the first search word, on one line.
fn snippet(text: &str, words: &[String]) -> Option<String> {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return None;
    }
    let lower = flat.to_lowercase();
    // Lower-casing can change byte lengths; only trust a hit at the same offset in both.
    let at = words.iter().filter_map(|w| lower.find(w.as_str())).min().filter(|&i| flat.is_char_boundary(i)).unwrap_or(0);
    let mut start = at.saturating_sub(50);
    while !flat.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + 140).min(flat.len());
    while !flat.is_char_boundary(end) {
        end += 1;
    }
    Some(format!("{}{}{}", if start > 0 { "…" } else { "" }, &flat[start..end], if end < flat.len() { "…" } else { "" }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &Path, kind: &str, text: &str) -> NewEntry {
        NewEntry {
            entry: LibraryEntry {
                id: Uuid::new_v4(),
                path: path.to_string_lossy().into(),
                name: path.file_name().unwrap().to_string_lossy().into(),
                document: "Document 1".into(),
                pages: 1,
                exported: "2026-12-20T10:00:00+01:00".into(),
                kind: kind.into(),
                sender: Some("Energie Direct".into()),
                doc_date: Some("2026-11-14".into()),
                text: text.into(),
                snippet: None,
            },
            thumb: vec![1, 2, 3],
        }
    }

    #[test]
    fn records_searches_and_drops_missing_files() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("bill.pdf");
        let b = tmp.path().join("receipt.pdf");
        fs::write(&a, b"x").unwrap();
        fs::write(&b, b"x").unwrap();
        let lib = Library::open(Some(tmp.path().join("lib")));
        lib.add(vec![entry(&a, "Invoice", "Factuur voor stroom en gas, totaal 84,20"), entry(&b, "Receipt", "Kassabon koffie")]).unwrap();

        // Kept across a restart, newest first.
        let lib = Library::open(Some(tmp.path().join("lib")));
        let all = lib.list("", None).unwrap();
        assert_eq!(all.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["receipt.pdf", "bill.pdf"]);
        assert!(all.iter().all(|e| e.text.is_empty()), "listings leave the text out");

        // Every word must match, in any field; snippets show the text around it.
        let hits = lib.list("stroom energie", None).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.as_deref().unwrap().contains("stroom"));
        assert_eq!(lib.list("", Some("receipt")).unwrap().len(), 1);
        assert!(lib.list("nothing-like-this", None).unwrap().is_empty());

        // Exporting to the same path again replaces the entry.
        lib.add(vec![entry(&a, "Invoice", "Factuur, tweede versie")]).unwrap();
        assert_eq!(lib.list("", None).unwrap().len(), 2);

        // A deleted file leaves the library, with its thumbnail.
        let gone = lib.list("", Some("receipt")).unwrap()[0].id;
        fs::remove_file(&b).unwrap();
        assert_eq!(lib.list("", None).unwrap().len(), 1);
        assert!(!lib.thumb_path(gone).unwrap().exists());

        // Forgetting keeps the file.
        let id = lib.list("", None).unwrap()[0].id;
        lib.forget(id).unwrap();
        assert!(lib.is_empty() && a.exists());
    }

    #[test]
    fn snippets_cut_on_character_boundaries() {
        let text = "é".repeat(200) + " gezocht woord " + &"ü".repeat(200);
        let s = snippet(&text, &["gezocht".into()]).unwrap();
        assert!(s.contains("gezocht") && s.starts_with('…') && s.ends_with('…'));
    }
}
