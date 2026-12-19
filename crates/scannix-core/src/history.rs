//! Undo / redo for session edits: whole-session snapshots (the session is small metadata; the
//! images it points to stay on disk until the session is garbage-collected at the next start).

use serde::Serialize;

use crate::session::Session;

/// Labels of the steps Undo and Redo would take, for buttons and menus.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct HistoryState {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Debug, Clone)]
struct Entry {
    label: String,
    session: Session,
}

#[derive(Debug)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(100)
    }
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// Remember `before` as the state an edit called `label` started from. Clears Redo.
    pub fn record(&mut self, label: impl Into<String>, before: Session) {
        self.redo.clear();
        self.undo.push(Entry { label: label.into(), session: before });
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
    }

    /// Step back: returns the label undone and the session to restore.
    pub fn undo(&mut self, current: &Session) -> Option<(String, Session)> {
        let e = self.undo.pop()?;
        self.redo.push(Entry { label: e.label.clone(), session: current.clone() });
        Some((e.label, e.session))
    }

    /// Step forward again after an undo.
    pub fn redo(&mut self, current: &Session) -> Option<(String, Session)> {
        let e = self.redo.pop()?;
        self.undo.push(Entry { label: e.label.clone(), session: current.clone() });
        Some((e.label, e.session))
    }

    /// Drop the newest step (an edit that turned out to change nothing).
    pub fn forget_last(&mut self) {
        self.undo.pop();
    }

    pub fn state(&self) -> HistoryState {
        HistoryState {
            undo: self.undo.last().map(|e| e.label.clone()),
            redo: self.redo.last().map(|e| e.label.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(n: &str) -> Session {
        let mut s = Session::new();
        s.groups[0].name = n.into();
        s
    }

    #[test]
    fn undo_redo_walks_both_ways_and_new_edits_clear_redo() {
        let mut h = History::new(10);
        let (a, b, c) = (named("a"), named("b"), named("c"));
        h.record("Rename", a.clone());
        h.record("Rename again", b.clone());
        assert_eq!(h.state().undo.as_deref(), Some("Rename again"));

        let (label, back) = h.undo(&c).unwrap();
        assert_eq!((label.as_str(), &back), ("Rename again", &b));
        assert_eq!(h.state().redo.as_deref(), Some("Rename again"));
        let (_, fwd) = h.redo(&back).unwrap();
        assert_eq!(fwd, c);

        h.undo(&c).unwrap();
        h.record("Delete page", b.clone());
        assert_eq!(h.state().redo, None);
    }

    #[test]
    fn history_is_capped() {
        let mut h = History::new(2);
        for n in ["1", "2", "3"] {
            h.record(n, named(n));
        }
        let cur = named("now");
        assert_eq!(h.undo(&cur).unwrap().0, "3");
        assert_eq!(h.undo(&cur).unwrap().0, "2");
        assert!(h.undo(&cur).is_none());
    }
}
