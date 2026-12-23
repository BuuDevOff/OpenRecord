//! A shortcut held down acts once.
//!
//! The system repeats a key that is kept down, and GPUI runs a binding for
//! every repeat without saying that it is one. A command that toggles
//! (Record, studio mode, a drawer) would then switch back and forth:
//! recordings start and stop in less time than the keys are held.
//!
//! [`HeldShortcut`] lets the first press through and holds the repeats
//! back until a key is released. Some releases never come (macOS sends
//! none for a key pressed with Command, and a window that loses the focus
//! gets none), so a shortcut that has not come for [`REPEAT_LIMIT`]
//! counts as released too.

use std::any::TypeId;
use std::time::{Duration, Instant};

use gpui::Action;

/// Longer than any repeat takes to come: the first after a press comes
/// within a second at the slowest setting of Windows.
const REPEAT_LIMIT: Duration = Duration::from_millis(1_200);

/// The shortcut kept down, if any, and when it last came.
#[derive(Debug, Default)]
pub(super) struct HeldShortcut(Option<(TypeId, Instant)>);

impl HeldShortcut {
    /// Whether `A`, which came at `now`, is a new press: not the repeat of
    /// one still held.
    pub(super) fn is_new<A: Action>(&mut self, now: Instant) -> bool {
        let shortcut = TypeId::of::<A>();
        let repeats = self.0.is_some_and(|(held, last)| {
            held == shortcut && now.saturating_duration_since(last) < REPEAT_LIMIT
        });
        self.0 = Some((shortcut, now));
        !repeats
    }

    /// A key went up.
    pub(super) fn release(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::production::actions::{ToggleChat, ToggleRecord};

    #[test]
    fn repeats_are_held_back_until_a_release_or_a_pause() {
        let mut held = HeldShortcut::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(held.is_new::<ToggleRecord>(at(0)));
        // The slowest first repeat, then the others, however long.
        assert!(!held.is_new::<ToggleRecord>(at(1_000)));
        for ms in (1_030..10_000).step_by(30) {
            assert!(!held.is_new::<ToggleRecord>(at(ms)));
        }
        held.release();
        assert!(held.is_new::<ToggleRecord>(at(10_010)));
        // Another shortcut is another press.
        assert!(held.is_new::<ToggleChat>(at(10_020)));
        assert!(held.is_new::<ToggleRecord>(at(10_030)));
        // Its release never came.
        assert!(held.is_new::<ToggleRecord>(at(12_000)));
    }
}
