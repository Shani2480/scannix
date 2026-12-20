//! Decides, page by page, which document group an incoming scan joins.

use crate::model::{BlankPolicy, GroupingRule, Side};

/// What to do with one incoming page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Add to the current group.
    Append,
    /// Start a new group, then add the page to it.
    NewGroupThenAppend,
    /// Put the page in the "Skipped blanks" bin (recoverable).
    SkipBlank,
    /// Put the page in the "Possible duplicates" bin (recoverable).
    SkipDuplicate,
}

/// Stateful per batch: feed it pages in scan order.
#[derive(Debug, Clone)]
pub struct GroupingEngine {
    rule: GroupingRule,
    blanks: BlankPolicy,
    /// Kept pages in the current group during this batch.
    in_current: u32,
    /// A separator was seen; the next kept page opens a new group.
    pending_new_group: bool,
    /// Two-sided batch: a separator is a sheet blank on *both* sides, so the blank back of a
    /// one-sided page doesn't split a document.
    duplex: bool,
    /// Duplex only: the front of the current sheet was blank.
    front_blank: bool,
}

impl GroupingEngine {
    /// `current_group_len` is how many pages the target group already holds, so "every N pages"
    /// continues counting across batches instead of restarting.
    pub fn new(rule: GroupingRule, blanks: BlankPolicy, current_group_len: u32, duplex: bool) -> Self {
        Self { rule, blanks, in_current: current_group_len, pending_new_group: false, duplex, front_blank: false }
    }

    /// Place the next page. In duplex batches pages must alternate front, back, front, back…
    pub fn place(&mut self, is_blank: bool, side: Side) -> Placement {
        let separator_rule = matches!(self.rule, GroupingRule::BlankSeparator);
        if is_blank && separator_rule {
            let is_separator = if !self.duplex {
                true
            } else if side == Side::Front {
                // Can't tell yet: hold the front back and decide when its back arrives.
                self.front_blank = true;
                return Placement::SkipBlank;
            } else {
                std::mem::take(&mut self.front_blank)
            };
            if is_separator {
                // A blank before anything was kept in this group doesn't split.
                if self.in_current > 0 {
                    self.pending_new_group = true;
                }
                return Placement::SkipBlank;
            }
        }
        if side == Side::Front {
            self.front_blank = false;
        }
        if is_blank && (self.blanks.skip_blanks || separator_rule) {
            return Placement::SkipBlank;
        }

        let new_group = match self.rule {
            GroupingRule::ActiveGroup => false,
            GroupingRule::EveryNPages { n } => n > 0 && self.in_current >= n,
            GroupingRule::BlankSeparator => std::mem::take(&mut self.pending_new_group),
        };
        if new_group {
            self.in_current = 1;
            Placement::NewGroupThenAppend
        } else {
            self.in_current += 1;
            Placement::Append
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Placement::*;

    fn run(rule: GroupingRule, skip: bool, blanks: &[bool]) -> Vec<Placement> {
        let mut e = GroupingEngine::new(rule, BlankPolicy { skip_blanks: skip, sensitivity: 0.5 }, 0, false);
        blanks.iter().map(|&b| e.place(b, Side::Front)).collect()
    }

    /// Duplex run: pages alternate front/back.
    fn run_duplex(rule: GroupingRule, skip: bool, blanks: &[bool]) -> Vec<Placement> {
        let mut e = GroupingEngine::new(rule, BlankPolicy { skip_blanks: skip, sensitivity: 0.5 }, 0, true);
        let side = |i: usize| if i.is_multiple_of(2) { Side::Front } else { Side::Back };
        blanks.iter().enumerate().map(|(i, &b)| e.place(b, side(i))).collect()
    }

    #[test]
    fn active_group_keeps_everything_together() {
        assert_eq!(run(GroupingRule::ActiveGroup, false, &[false, true, false]), vec![Append, Append, Append]);
    }

    #[test]
    fn skip_blanks_moves_blanks_to_the_bin() {
        assert_eq!(run(GroupingRule::ActiveGroup, true, &[false, true, false]), vec![Append, SkipBlank, Append]);
    }

    #[test]
    fn every_n_pages_splits_after_n_kept_pages() {
        let r = run(GroupingRule::EveryNPages { n: 2 }, true, &[false, false, true, false, false, false]);
        assert_eq!(r, vec![Append, Append, SkipBlank, NewGroupThenAppend, Append, NewGroupThenAppend]);
    }

    #[test]
    fn every_n_pages_continues_counting_in_a_partly_filled_group() {
        let mut e = GroupingEngine::new(GroupingRule::EveryNPages { n: 3 }, BlankPolicy::default(), 2, false);
        assert_eq!(e.place(false, Side::Front), Append);
        assert_eq!(e.place(false, Side::Front), NewGroupThenAppend);
    }

    #[test]
    fn blank_separator_in_simplex_starts_a_new_group() {
        let r = run(GroupingRule::BlankSeparator, false, &[false, false, true, false]);
        assert_eq!(r, vec![Append, Append, SkipBlank, NewGroupThenAppend]);
    }

    #[test]
    fn blank_separator_in_duplex_needs_a_sheet_blank_on_both_sides() {
        // Sheet 1 two-sided, sheet 2 with a blank back (same document), separator sheet, sheet 3.
        let r = run_duplex(
            GroupingRule::BlankSeparator,
            false,
            &[false, false, false, true, true, true, false, false],
        );
        assert_eq!(r, vec![Append, Append, Append, SkipBlank, SkipBlank, SkipBlank, NewGroupThenAppend, Append]);
    }

    #[test]
    fn blank_front_with_content_back_is_not_a_separator() {
        let r = run_duplex(GroupingRule::BlankSeparator, false, &[false, false, true, false]);
        assert_eq!(r, vec![Append, Append, SkipBlank, Append]);
    }

    #[test]
    fn leading_blank_does_not_create_an_empty_group() {
        let r = run(GroupingRule::BlankSeparator, false, &[true, false, false]);
        assert_eq!(r, vec![SkipBlank, Append, Append]);
    }

    #[test]
    fn trailing_separator_does_not_create_an_empty_group() {
        let r = run(GroupingRule::BlankSeparator, false, &[false, true]);
        assert_eq!(r, vec![Append, SkipBlank]);
    }
}
