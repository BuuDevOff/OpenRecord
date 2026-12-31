//! Where each plugin source is shown (ADR-0468): what lets a plugin keep the
//! picture of a source while the user changes its settings.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{Inputs, State};
use crate::ports::plugin_pictures::PluginPlace;

/// A number no other inputs of the app have.
pub(super) fn new_view() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
}

impl Inputs {
    /// Say which copy of the collection the sources are read from: 0 for the
    /// one the user edits.
    pub(crate) fn follow_copy(&mut self, copy: u32) {
        if self.copy != copy {
            self.copy = copy;
            self.place_plugins();
        }
    }

    /// Tell every plugin source where it is.
    pub(super) fn place_plugins(&mut self) {
        for (source, input) in &mut self.entries {
            if let State::Plugin(feed) = &mut input.state {
                feed.place(PluginPlace {
                    view: self.view,
                    collection: self.reconciled,
                    source: *source,
                    copy: self.copy,
                });
            }
        }
    }
}
