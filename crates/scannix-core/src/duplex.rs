//! Manual duplex: scan all fronts, let the user flip the stack, scan all backs, interleave.

/// How the second pass arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterleaveOptions {
    /// Pass 2 comes last-sheet-first (normal when the whole stack is turned over into the feeder).
    pub reverse_even: bool,
}

/// Merge pass 1 (fronts: pages 1, 3, 5, …) and pass 2 (backs: pages 2, 4, 6, …) into reading order.
///
/// If the passes differ in length (a sheet misfed, or the user pulled one), the pairs that line up
/// are interleaved and the leftovers are appended in their own order, so nothing is ever lost.
pub fn interleave<T>(odd: Vec<T>, even: Vec<T>, opts: InterleaveOptions) -> Vec<T> {
    let mut even = even;
    if opts.reverse_even {
        even.reverse();
    }
    let mut out = Vec::with_capacity(odd.len() + even.len());
    let mut odd = odd.into_iter();
    let mut even = even.into_iter();
    loop {
        match (odd.next(), even.next()) {
            (None, None) => break,
            (a, b) => {
                out.extend(a);
                out.extend(b);
            }
        }
    }
    out
}

/// Where a manual duplex job stands. Held by the app between the two passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManualDuplexState<T> {
    /// Nothing scanned yet.
    Ready,
    /// Fronts scanned; waiting for the user to flip the stack.
    AwaitingFlip { odd: Vec<T> },
    /// Done; pages in reading order.
    Done { pages: Vec<T> },
}

impl<T> ManualDuplexState<T> {
    /// Pass 1 finished.
    pub fn fronts_scanned(odd: Vec<T>) -> Self {
        Self::AwaitingFlip { odd }
    }

    /// Pass 2 finished. Returns `None` if called in the wrong state.
    pub fn backs_scanned(self, even: Vec<T>, opts: InterleaveOptions) -> Option<Self> {
        match self {
            Self::AwaitingFlip { odd } => Some(Self::Done { pages: interleave(odd, even, opts) }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REV: InterleaveOptions = InterleaveOptions { reverse_even: true };
    const FWD: InterleaveOptions = InterleaveOptions { reverse_even: false };

    #[test]
    fn reversed_second_pass_interleaves_in_reading_order() {
        // Fronts of 3 sheets, then backs fed last-sheet-first: 6, 4, 2.
        assert_eq!(interleave(vec![1, 3, 5], vec![6, 4, 2], REV), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn forward_second_pass_interleaves_in_reading_order() {
        assert_eq!(interleave(vec![1, 3, 5], vec![2, 4, 6], FWD), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn uneven_passes_keep_every_page() {
        assert_eq!(interleave(vec![1, 3, 5], vec![4, 2], REV), vec![1, 2, 3, 4, 5]);
        assert_eq!(interleave(vec![1], vec![6, 4, 2], REV), vec![1, 2, 4, 6]);
        assert_eq!(interleave(Vec::<i32>::new(), vec![], REV), Vec::<i32>::new());
    }

    #[test]
    fn state_machine_only_interleaves_after_the_flip() {
        let s = ManualDuplexState::fronts_scanned(vec!["1", "3"]);
        let done = s.backs_scanned(vec!["4", "2"], REV).unwrap();
        assert_eq!(done, ManualDuplexState::Done { pages: vec!["1", "2", "3", "4"] });
        assert!(ManualDuplexState::<&str>::Ready.backs_scanned(vec![], REV).is_none());
    }
}
