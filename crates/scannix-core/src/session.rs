//! Non-destructive scan sessions: raw scans on disk, groups and edits as JSON metadata.
//!
//! Layout of one session directory:
//! ```text
//! <root>/<session-id>/session.json   groups, pages, edits (written atomically)
//!                    /raw/<page>.png  untouched scan, lossless
//!                    /view/<page>.jpg canvas preview (long side ≤ 2400 px)
//!                    /thumb/<page>.jpg sidebar thumbnail (long side ≤ 360 px)
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use image::DynamicImage;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::grouping::Placement;
use crate::imaging::edit::apply_edits;
use crate::imaging::fit_within;
use crate::model::{DocumentGroup, GroupId, ItemKind, PageDocument, PageEdits, PageId};
use crate::{Error, Result};

pub const VIEW_MAX_SIDE: u32 = 2400;
pub const THUMB_MAX_SIDE: u32 = 360;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub groups: Vec<DocumentGroup>,
    /// Every page, including skipped blanks; groups and the bin refer to these by id.
    pub pages: Vec<PageDocument>,
    /// The recoverable "Skipped blanks" bin, in the order the pages were skipped.
    pub skipped_blanks: Vec<PageId>,
    /// Pages that look identical to an earlier page of the same scan (fed twice), recoverable.
    #[serde(default)]
    pub skipped_duplicates: Vec<PageId>,
    pub active_group: GroupId,
}

impl Session {
    pub fn new() -> Self {
        let first = DocumentGroup::new("Document 1");
        Self {
            id: Uuid::new_v4(),
            created_at: Utc::now(),
            active_group: first.id,
            groups: vec![first],
            pages: Vec::new(),
            skipped_blanks: Vec::new(),
            skipped_duplicates: Vec::new(),
        }
    }

    pub fn group(&self, id: GroupId) -> Option<&DocumentGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    fn group_mut(&mut self, id: GroupId) -> Result<&mut DocumentGroup> {
        self.groups.iter_mut().find(|g| g.id == id).ok_or(Error::GroupNotFound)
    }

    pub fn page(&self, id: PageId) -> Option<&PageDocument> {
        self.pages.iter().find(|p| p.id == id)
    }

    pub fn active_group_len(&self) -> u32 {
        self.group(self.active_group).map_or(0, |g| g.pages.len() as u32)
    }

    fn next_group_name(&self) -> String {
        let mut n = self.groups.len() + 1;
        while self.groups.iter().any(|g| g.name == format!("Document {n}")) {
            n += 1;
        }
        format!("Document {n}")
    }

    /// Add a freshly scanned page where the grouping engine said. Returns the group it joined
    /// (`None` when it went to the blank bin).
    pub fn add_page(&mut self, page: PageDocument, placement: Placement) -> Option<GroupId> {
        let id = page.id;
        self.pages.push(page);
        match placement {
            Placement::SkipBlank => {
                self.skipped_blanks.push(id);
                None
            }
            Placement::SkipDuplicate => {
                self.skipped_duplicates.push(id);
                None
            }
            Placement::NewGroupThenAppend => {
                let g = self.create_group(None);
                self.groups.iter_mut().find(|x| x.id == g).unwrap().pages.push(id);
                Some(g)
            }
            Placement::Append => {
                if self.group(self.active_group).is_none() {
                    self.create_group(None);
                }
                let active = self.active_group;
                self.group_mut(active).ok()?.pages.push(id);
                Some(active)
            }
        }
    }

    /// New empty group after the active one; it becomes active.
    pub fn create_group(&mut self, name: Option<String>) -> GroupId {
        let g = DocumentGroup::new(name.unwrap_or_else(|| self.next_group_name()));
        let id = g.id;
        let at = self.groups.iter().position(|x| x.id == self.active_group).map_or(self.groups.len(), |i| i + 1);
        self.groups.insert(at, g);
        self.active_group = id;
        id
    }

    pub fn rename_group(&mut self, id: GroupId, name: String) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("a group needs a name".into()));
        }
        self.group_mut(id)?.name = name.to_string();
        Ok(())
    }

    pub fn set_active_group(&mut self, id: GroupId) -> Result<()> {
        self.group_mut(id)?;
        self.active_group = id;
        Ok(())
    }

    /// Remove a group and its pages from the session. Their files are removed on the next
    /// [`SessionStore::collect_garbage`].
    pub fn delete_group(&mut self, id: GroupId) -> Result<()> {
        let idx = self.groups.iter().position(|g| g.id == id).ok_or(Error::GroupNotFound)?;
        let removed = self.groups.remove(idx);
        self.pages.retain(|p| !removed.pages.contains(&p.id));
        if self.groups.is_empty() {
            self.groups.push(DocumentGroup::new("Document 1"));
        }
        if self.active_group == id {
            self.active_group = self.groups[idx.min(self.groups.len() - 1)].id;
        }
        Ok(())
    }

    /// Move a page (from a group or the bin) to `index` in `to` (clamped; `None` = end).
    pub fn move_page(&mut self, page: PageId, to: GroupId, index: Option<usize>) -> Result<()> {
        if self.page(page).is_none() {
            return Err(Error::PageNotFound);
        }
        self.group_mut(to)?;
        self.skipped_blanks.retain(|p| *p != page);
        self.skipped_duplicates.retain(|p| *p != page);
        for g in &mut self.groups {
            g.pages.retain(|p| *p != page);
        }
        let g = self.group_mut(to)?;
        let at = index.unwrap_or(g.pages.len()).min(g.pages.len());
        g.pages.insert(at, page);
        Ok(())
    }

    /// Put a skipped blank or possible duplicate back, at the end of the active group.
    pub fn restore_blank(&mut self, page: PageId) -> Result<()> {
        if !self.skipped_blanks.contains(&page) && !self.skipped_duplicates.contains(&page) {
            return Err(Error::PageNotFound);
        }
        let active = self.active_group;
        self.move_page(page, active, None)
    }

    /// Append a group's pages to the group before it and remove the group. Returns the group
    /// that received the pages, which becomes active.
    pub fn merge_into_previous(&mut self, id: GroupId) -> Result<GroupId> {
        let idx = self.groups.iter().position(|g| g.id == id).ok_or(Error::GroupNotFound)?;
        if idx == 0 {
            return Err(Error::Invalid("the first group has no group before it".into()));
        }
        let moved = self.groups.remove(idx);
        let prev = &mut self.groups[idx - 1];
        prev.pages.extend(moved.pages);
        let prev_id = prev.id;
        self.active_group = prev_id;
        Ok(prev_id)
    }

    /// Turn a page by quarter turns (positive = clockwise). Non-destructive: only the edit
    /// changes; renditions are rebuilt from the raw scan.
    pub fn rotate_page(&mut self, page: PageId, quarter_turns: i8) -> Result<()> {
        let p = self.pages.iter_mut().find(|p| p.id == page).ok_or(Error::PageNotFound)?;
        p.edits.quarter_turns = (p.edits.quarter_turns as i16 + quarter_turns as i16).rem_euclid(4) as u8;
        Ok(())
    }

    pub fn set_edits(&mut self, page: PageId, mut edits: PageEdits) -> Result<()> {
        let p = self.pages.iter_mut().find(|p| p.id == page).ok_or(Error::PageNotFound)?;
        // Black boxes stay on the same paper when the tilt or crop changed (and they didn't).
        if edits.redactions == p.edits.redactions && (edits.crop != p.edits.crop || edits.deskew_deg != p.edits.deskew_deg) {
            let new = edits.clone();
            crate::redact::refit(&mut edits.redactions, &p.edits, &new, p.width_px as f32, p.height_px as f32);
        }
        if edits.restore_strokes == p.edits.restore_strokes && (edits.crop != p.edits.crop || edits.deskew_deg != p.edits.deskew_deg) {
            let new = edits.clone();
            crate::redact::refit_strokes(&mut edits.restore_strokes, &p.edits, &new, p.width_px as f32, p.height_px as f32);
        }
        // Text found under a black box leaves the page's stored text too.
        if let Some(t) = &mut p.ocr_text {
            for r in &edits.redactions {
                if let Some(found) = r.text.as_deref().filter(|f| !f.trim().is_empty()) {
                    *t = t.replace(found, "█████");
                }
            }
        }
        p.edits = edits;
        Ok(())
    }

    pub fn set_ocr_text(&mut self, page: PageId, text: Option<String>) -> Result<()> {
        self.pages.iter_mut().find(|p| p.id == page).ok_or(Error::PageNotFound)?.ocr_text = text;
        Ok(())
    }

    /// Replace a page by the items cut out of it. With `by_kind`, items go to a group per kind
    /// ("Photos", "Receipts" …, reused when one exists); otherwise they take the page's place.
    /// The parent page leaves the session (Undo brings it back).
    pub fn replace_with_split(&mut self, parent: PageId, children: Vec<PageDocument>, by_kind: bool) -> Result<()> {
        if children.is_empty() {
            return Err(Error::Invalid("there is nothing to split".into()));
        }
        let gi = self.groups.iter().position(|g| g.pages.contains(&parent)).ok_or(Error::PageNotFound)?;
        let at = self.groups[gi].pages.iter().position(|p| *p == parent).unwrap();
        self.groups[gi].pages.remove(at);
        self.pages.retain(|p| p.id != parent);
        if by_kind {
            let mut after = gi;
            for child in children {
                let name = match child.kind {
                    ItemKind::Photo => "Photos",
                    ItemKind::Receipt => "Receipts",
                    ItemKind::Card => "Cards",
                    ItemKind::Document => "Documents",
                    ItemKind::Unknown => "Other items",
                };
                let target = match self.groups.iter().position(|g| g.name == name) {
                    Some(i) => i,
                    None => {
                        after += 1;
                        self.groups.insert(after, DocumentGroup::new(name));
                        after
                    }
                };
                self.groups[target].pages.push(child.id);
                self.pages.push(child);
            }
        } else {
            for (i, child) in children.into_iter().enumerate() {
                self.groups[gi].pages.insert(at + i, child.id);
                self.pages.push(child);
            }
        }
        Ok(())
    }

    /// Delete a page outright (from a group or the bin).
    pub fn delete_page(&mut self, page: PageId) -> Result<()> {
        if self.page(page).is_none() {
            return Err(Error::PageNotFound);
        }
        self.pages.retain(|p| p.id != page);
        self.skipped_blanks.retain(|p| *p != page);
        self.skipped_duplicates.retain(|p| *p != page);
        for g in &mut self.groups {
            g.pages.retain(|p| *p != page);
        }
        Ok(())
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// Which rendition of a page to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendition {
    Raw,
    View,
    Thumb,
}

/// The page as shown, at most `VIEW_MAX_SIDE` on its long side. Turning and tone are cheap at view
/// size; straightening and cropping start from the full scan so a crop stays sharp.
pub fn render_view(raw: &DynamicImage, edits: &PageEdits) -> DynamicImage {
    if edits.crop.is_some() || edits.deskew_deg.abs() > 0.01 {
        // Only as many pixels as the cropped view needs: rotating the full scan is slow.
        let share = edits.crop.map_or(1.0, |c| c.width.max(c.height).clamp(0.05, 1.0));
        let base = fit_within(raw, (VIEW_MAX_SIDE as f32 / share).ceil() as u32);
        fit_within(&apply_edits(&base, edits), VIEW_MAX_SIDE)
    } else {
        apply_edits(&fit_within(raw, VIEW_MAX_SIDE), edits)
    }
}

/// Sessions on disk under one root (normally `~/.cache/scannix/sessions`).
#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dir(&self, session: Uuid) -> PathBuf {
        self.root.join(session.to_string())
    }

    pub fn page_path(&self, session: Uuid, page: PageId, r: Rendition) -> PathBuf {
        let d = self.dir(session);
        match r {
            Rendition::Raw => d.join("raw").join(format!("{page}.png")),
            Rendition::View => d.join("view").join(format!("{page}.jpg")),
            Rendition::Thumb => d.join("thumb").join(format!("{page}.jpg")),
        }
    }

    /// The most recently saved session, or a new one if there is none (or it can't be read).
    pub fn open_latest_or_new(&self) -> Result<Session> {
        let mut best: Option<(SystemTime, PathBuf)> = None;
        if let Ok(entries) = fs::read_dir(&self.root) {
            for e in entries.flatten() {
                let f = e.path().join("session.json");
                if let Ok(m) = fs::metadata(&f).and_then(|m| m.modified())
                    && best.as_ref().is_none_or(|(t, _)| m > *t)
                {
                    best = Some((m, f));
                }
            }
        }
        if let Some((_, f)) = best {
            match fs::read(&f).map_err(Error::from).and_then(|b| Ok(serde_json::from_slice::<Session>(&b)?)) {
                Ok(s) => return Ok(s),
                Err(e) => tracing::warn!("could not reopen {}: {e}", f.display()),
            }
        }
        let s = Session::new();
        self.save(&s)?;
        Ok(s)
    }

    /// Write `session.json` atomically (temp file + rename), so a crash never leaves it half-written.
    pub fn save(&self, session: &Session) -> Result<()> {
        let dir = self.dir(session.id);
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("session.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(session)?)?;
        fs::rename(tmp, dir.join("session.json"))?;
        Ok(())
    }

    /// Store the raw scan untouched, plus view and thumbnail renditions turned by
    /// `quarter_turns` (clockwise). Blocking: call from a blocking thread.
    pub fn write_page_images(&self, session: Uuid, page: PageId, img: &DynamicImage, edits: &PageEdits) -> Result<()> {
        let raw = self.page_path(session, page, Rendition::Raw);
        fs::create_dir_all(raw.parent().unwrap())?;
        img.save_with_format(&raw, image::ImageFormat::Png)?;
        self.write_renditions(session, page, img, edits)
    }

    /// (Re)build the view and thumbnail of a page from its raw image.
    pub fn write_renditions(&self, session: Uuid, page: PageId, raw: &DynamicImage, edits: &PageEdits) -> Result<()> {
        let view = render_view(raw, edits);
        for (r, img) in [(Rendition::View, view.clone()), (Rendition::Thumb, fit_within(&view, THUMB_MAX_SIDE))] {
            let p = self.page_path(session, page, r);
            fs::create_dir_all(p.parent().unwrap())?;
            img.to_rgb8().save_with_format(&p, image::ImageFormat::Jpeg)?;
        }
        Ok(())
    }

    /// A view-sized image built on demand: the page with `edits` applied (used for the
    /// before/after comparison and while choosing a crop). Blocking.
    pub fn render_on_demand(&self, session: Uuid, page: PageId, edits: &PageEdits) -> Result<DynamicImage> {
        let raw = image::open(self.page_path(session, page, Rendition::Raw))?;
        Ok(render_view(&raw, edits))
    }

    /// What dust & scratch removal fixes on a page, as seen (view size, turned): orange where a
    /// spot is filled, clear elsewhere (a PNG with alpha).
    pub fn restore_mask_png(&self, session: Uuid, page: PageId, edits: &PageEdits) -> Result<Vec<u8>> {
        let raw = image::open(self.page_path(session, page, Rendition::Raw))?;
        let geometry = PageEdits { deskew_deg: edits.deskew_deg, crop: edits.crop, ..Default::default() };
        let img = render_view(&raw, &geometry).to_rgb8();
        let mask = crate::imaging::restore::find_mask(&img, edits.restore, &edits.restore_strokes, edits.restore_ai);
        let rgba = image::RgbaImage::from_fn(mask.width(), mask.height(), |x, y| {
            image::Rgba(if mask.get_pixel(x, y).0[0] > 0 { [255, 98, 0, 190] } else { [0, 0, 0, 0] })
        });
        let shown = match edits.quarter_turns % 4 {
            1 => image::imageops::rotate90(&rgba),
            2 => image::imageops::rotate180(&rgba),
            3 => image::imageops::rotate270(&rgba),
            _ => rgba,
        };
        let mut out = std::io::Cursor::new(Vec::new());
        shown.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }

    /// Rebuild the renditions of pages whose edits differ between `before` and `after`
    /// (after a rotate, undo or redo). Blocking: call from a blocking thread.
    pub fn sync_renditions(&self, before: &Session, after: &Session) -> Result<()> {
        for p in &after.pages {
            let changed = before.page(p.id).is_some_and(|old| old.edits != p.edits);
            if changed {
                let raw = image::open(self.page_path(after.id, p.id, Rendition::Raw))?;
                self.write_renditions(after.id, p.id, &raw, &p.edits)?;
            }
        }
        Ok(())
    }

    /// Delete image files of pages no longer in the session.
    pub fn collect_garbage(&self, session: &Session) -> Result<()> {
        for sub in ["raw", "view", "thumb"] {
            let Ok(entries) = fs::read_dir(self.dir(session.id).join(sub)) else { continue };
            for e in entries.flatten() {
                let keep = e
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| Uuid::parse_str(s).ok())
                    .is_some_and(|id| session.page(id).is_some());
                if !keep {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        Ok(())
    }

    /// Remove sessions not touched for `days` days, except `keep`. Returns how many were removed.
    pub fn prune_older_than(&self, days: u32, keep: Uuid) -> Result<usize> {
        let limit = Duration::from_secs(days as u64 * 86_400);
        let now = SystemTime::now();
        let mut removed = 0;
        let Ok(entries) = fs::read_dir(&self.root) else { return Ok(0) };
        for e in entries.flatten() {
            let path = e.path();
            if path.file_name().and_then(|n| n.to_str()) == Some(&keep.to_string()) {
                continue;
            }
            let modified = fs::metadata(path.join("session.json")).and_then(|m| m.modified());
            if let Ok(m) = modified
                && now.duration_since(m).unwrap_or_default() > limit
            {
                fs::remove_dir_all(&path)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn page() -> PageDocument {
        PageDocument {
            id: Uuid::new_v4(),
            width_px: 10,
            height_px: 10,
            dpi: 100,
            color_mode: ColorMode::Color,
            side: Side::Front,
            scanned_at: Utc::now(),
            origin: PageOrigin::Scan { scanner_id: "mock:test".into() },
            edits: PageEdits::default(),
            blank: None,
            kind: ItemKind::Document,
            ocr_text: None,
            duplicate_of: None,
        }
    }

    #[test]
    fn placements_build_groups_and_the_bin() {
        let mut s = Session::new();
        let (a, b, c) = (page(), page(), page());
        let (ida, idb, idc) = (a.id, b.id, c.id);
        let g1 = s.add_page(a, Placement::Append).unwrap();
        assert_eq!(s.add_page(b, Placement::SkipBlank), None);
        let g2 = s.add_page(c, Placement::NewGroupThenAppend).unwrap();
        assert_ne!(g1, g2);
        assert_eq!(s.groups.len(), 2);
        assert_eq!(s.groups[1].name, "Document 2");
        assert_eq!(s.group(g1).unwrap().pages, vec![ida]);
        assert_eq!(s.group(g2).unwrap().pages, vec![idc]);
        assert_eq!(s.skipped_blanks, vec![idb]);
        assert_eq!(s.active_group, g2);

        s.restore_blank(idb).unwrap();
        assert!(s.skipped_blanks.is_empty());
        assert_eq!(s.group(g2).unwrap().pages, vec![idc, idb]);
    }

    #[test]
    fn move_page_between_groups_and_reorder() {
        let mut s = Session::new();
        let g1 = s.active_group;
        let ids: Vec<_> = (0..3).map(|_| {
            let p = page();
            let id = p.id;
            s.add_page(p, Placement::Append);
            id
        }).collect();
        let g2 = s.create_group(Some("Receipts".into()));
        s.move_page(ids[2], g2, None).unwrap();
        s.move_page(ids[1], g1, Some(0)).unwrap();
        assert_eq!(s.group(g1).unwrap().pages, vec![ids[1], ids[0]]);
        assert_eq!(s.group(g2).unwrap().pages, vec![ids[2]]);
    }

    #[test]
    fn deleting_the_last_group_leaves_an_empty_one() {
        let mut s = Session::new();
        let p = page();
        s.add_page(p, Placement::Append);
        s.delete_group(s.active_group).unwrap();
        assert_eq!(s.groups.len(), 1);
        assert!(s.pages.is_empty());
        assert_eq!(s.active_group, s.groups[0].id);
    }

    #[test]
    fn merge_into_previous_appends_pages() {
        let mut s = Session::new();
        let g1 = s.active_group;
        let a = page();
        let ida = a.id;
        s.add_page(a, Placement::Append);
        let g2 = s.create_group(None);
        let b = page();
        let idb = b.id;
        s.add_page(b, Placement::Append);
        assert!(s.merge_into_previous(g1).is_err());
        assert_eq!(s.merge_into_previous(g2).unwrap(), g1);
        assert_eq!(s.groups.len(), 1);
        assert_eq!(s.group(g1).unwrap().pages, vec![ida, idb]);
        assert_eq!(s.active_group, g1);
    }

    #[test]
    fn rotation_wraps_and_rebuilds_renditions() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path());
        let mut s = Session::new();
        let p = page();
        let pid = p.id;
        store.write_page_images(s.id, pid, &DynamicImage::new_rgb8(40, 30), &PageEdits::default()).unwrap();
        s.add_page(p, Placement::Append);
        let before = s.clone();
        s.rotate_page(pid, -1).unwrap();
        assert_eq!(s.page(pid).unwrap().edits.quarter_turns, 3);
        s.rotate_page(pid, 2).unwrap();
        assert_eq!(s.page(pid).unwrap().edits.quarter_turns, 1);
        store.sync_renditions(&before, &s).unwrap();
        let view = image::open(store.page_path(s.id, pid, Rendition::View)).unwrap();
        assert_eq!((view.width(), view.height()), (30, 40));
    }

    #[test]
    fn split_replaces_the_page_in_place_or_by_kind() {
        let mut s = Session::new();
        let (a, b) = (page(), page());
        let (ida, idb) = (a.id, b.id);
        s.add_page(a, Placement::Append);
        s.add_page(b, Placement::Append);
        let kids = |kinds: &[ItemKind]| kinds.iter().map(|k| PageDocument { kind: *k, ..page() }).collect::<Vec<_>>();
        let c = kids(&[ItemKind::Photo, ItemKind::Receipt]);
        let ids: Vec<_> = c.iter().map(|p| p.id).collect();
        s.replace_with_split(ida, c, false).unwrap();
        assert_eq!(s.groups[0].pages, vec![ids[0], ids[1], idb]);
        assert!(s.page(ida).is_none());

        s.replace_with_split(idb, kids(&[ItemKind::Photo, ItemKind::Photo, ItemKind::Receipt]), true).unwrap();
        let names: Vec<_> = s.groups.iter().map(|g| (g.name.as_str(), g.pages.len())).collect();
        assert_eq!(names, vec![("Document 1", 2), ("Photos", 2), ("Receipts", 1)]);
    }

    #[test]
    fn store_round_trips_and_reopens_latest() {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path());
        let mut s = store.open_latest_or_new().unwrap();
        let p = page();
        let pid = p.id;
        store.write_page_images(s.id, pid, &DynamicImage::new_rgb8(40, 30), &PageEdits { quarter_turns: 1, ..Default::default() }).unwrap();
        s.add_page(p, Placement::Append);
        store.save(&s).unwrap();
        let again = store.open_latest_or_new().unwrap();
        assert_eq!(again, s);
        assert!(store.page_path(s.id, pid, Rendition::Thumb).exists());

        s.delete_page(pid).unwrap();
        store.collect_garbage(&s).unwrap();
        assert!(!store.page_path(s.id, pid, Rendition::Raw).exists());
    }
}
