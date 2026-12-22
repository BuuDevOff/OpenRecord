//! Saves that end with the user's last change.
//!
//! A control saves on the background executor as soon as it changes, and
//! nothing orders two tasks there: of two quick changes the older could
//! be written last, and come back at the next start. Each control keeps a
//! [`SaveOrder`]; its saves run one at a time, and one a newer change
//! already replaced is not made.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, Default)]
struct Shared {
    /// The number of the newest change.
    newest: AtomicU64,
    /// Held while a save runs.
    running: Mutex<()>,
}

/// The saves of one control.
#[derive(Debug, Default)]
pub(crate) struct SaveOrder(Arc<Shared>);

impl SaveOrder {
    /// The save of a change made now, the newest from here on. Call it on
    /// the UI thread, as the user makes the change.
    pub(crate) fn begin(&self) -> OrderedSave {
        OrderedSave {
            shared: Arc::clone(&self.0),
            number: self.0.newest.fetch_add(1, Ordering::SeqCst) + 1,
        }
    }
}

/// The save of one change.
#[derive(Debug, Clone)]
pub(crate) struct OrderedSave {
    shared: Arc<Shared>,
    number: u64,
}

impl OrderedSave {
    /// Whether no newer change was made: only the newest one's answer is
    /// shown.
    pub(crate) fn is_newest(&self) -> bool {
        self.shared.newest.load(Ordering::SeqCst) == self.number
    }

    /// Run `save` once the save in progress ends, or not at all (`None`)
    /// when a newer change was made. Blocks: call it off the UI thread.
    pub(crate) fn run<T>(&self, save: impl FnOnce() -> T) -> Option<T> {
        // The lock guards no data a panic could leave half changed.
        let _running = self
            .shared
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.is_newest().then(save)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_change_is_the_one_kept_whatever_runs_first() {
        for older_first in [true, false] {
            let saves = SaveOrder::default();
            let mut kept = 0;
            let older = saves.begin();
            let newer = saves.begin();
            let runs = if older_first {
                [(&older, 1), (&newer, 2)]
            } else {
                [(&newer, 2), (&older, 1)]
            };
            for (save, value) in runs {
                let _ = save.run(|| kept = value);
            }
            assert_eq!(kept, 2, "older first: {older_first}");
            assert!(newer.is_newest());
            assert!(!older.is_newest());
        }
    }

    #[test]
    fn a_change_made_during_a_save_is_saved_after_it() {
        let order = SaveOrder::default();
        let first = order.begin();
        let mut second = None;
        assert_eq!(first.run(|| second = Some(order.begin())), Some(()));
        assert!(!first.is_newest());
        assert_eq!(second.expect("made").run(|| 2), Some(2));
    }
}
