//! Whether what is typed is the user's own business. Everything is until
//! the system said otherwise, and again whenever it cannot tell.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::input_watch::InputSink;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reasons {
    /// A password field has the focus, or what has it is not known.
    focus: bool,
    /// Another desktop is shown: the one that asks for a password or for
    /// the rights of an administrator.
    desktop: bool,
    /// The session is locked.
    locked: bool,
    /// How often the focus moved.
    moves: u64,
    /// What the sink knows.
    told: Option<bool>,
}

/// Gathers the reasons, from several threads, and tells the sink.
pub(super) struct Privacy {
    reasons: Mutex<Reasons>,
    sink: Arc<dyn InputSink>,
}

impl Privacy {
    pub(super) fn new(sink: Arc<dyn InputSink>) -> Self {
        Self {
            reasons: Mutex::new(Reasons {
                focus: true,
                desktop: true,
                locked: false,
                moves: 0,
                told: None,
            }),
            sink,
        }
    }

    fn change(&self, change: impl FnOnce(&mut Reasons)) {
        let mut reasons = self.reasons.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut reasons);
        let private = reasons.focus || reasons.desktop || reasons.locked;
        if reasons.told != Some(private) {
            reasons.told = Some(private);
            // Under the lock: two threads never tell it in the wrong order.
            self.sink.private(private);
        }
    }

    /// The focus moved to something that is a password field, is not, or
    /// that could not say.
    pub(super) fn focus_moved(&self, password: Option<bool>) {
        self.change(|reasons| {
            reasons.moves += 1;
            reasons.focus = password.unwrap_or(true);
        });
    }

    /// How often the focus moved, to give to [`Self::focus_is`].
    pub(super) fn moves(&self) -> u64 {
        let reasons = self.reasons.lock().unwrap_or_else(PoisonError::into_inner);
        reasons.moves
    }

    /// What had the focus after `moves` moves is a password field or is
    /// not. An answer that comes after the next move says nothing.
    pub(super) fn focus_is(&self, password: bool, moves: u64) {
        self.change(|reasons| {
            if reasons.moves == moves {
                reasons.focus = password;
            }
        });
    }

    /// Another desktop than the user's is shown, or no more.
    pub(super) fn other_desktop(&self, other: bool) {
        self.change(|reasons| reasons.desktop = other);
    }

    /// The session is locked, or no more.
    pub(super) fn locked(&self, locked: bool) {
        self.change(|reasons| reasons.locked = locked);
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::input_watch::InputEvent;

    use super::*;

    #[derive(Default)]
    struct Told(Mutex<Vec<bool>>);

    impl InputSink for Told {
        fn event(&self, _: InputEvent) {}

        fn private(&self, private: bool) {
            self.0.lock().unwrap().push(private);
        }
    }

    fn open() -> (Arc<Told>, Privacy) {
        let told = Arc::new(Told::default());
        let privacy = Privacy::new(Arc::clone(&told) as Arc<dyn InputSink>);
        (told, privacy)
    }

    #[test]
    fn it_is_private_until_both_the_focus_and_the_desktop_are_known() {
        let (told, privacy) = open();
        privacy.other_desktop(false);
        privacy.focus_is(false, 0);
        privacy.focus_moved(Some(false));
        assert_eq!(*told.0.lock().unwrap(), [true, false]);
    }

    #[test]
    fn any_reason_is_enough() {
        let (told, privacy) = open();
        privacy.other_desktop(false);
        privacy.focus_moved(Some(false));
        privacy.focus_moved(Some(true));
        privacy.locked(true);
        privacy.focus_moved(Some(false));
        privacy.locked(false);
        privacy.focus_moved(None);
        assert_eq!(*told.0.lock().unwrap(), [true, false, true, false, true]);
    }

    #[test]
    fn a_late_answer_about_the_focus_says_nothing() {
        let (told, privacy) = open();
        privacy.other_desktop(false);
        let moves = privacy.moves();
        privacy.focus_moved(Some(true));
        privacy.focus_is(false, moves);
        assert_eq!(*told.0.lock().unwrap(), [true]);
        privacy.focus_is(false, privacy.moves());
        assert_eq!(*told.0.lock().unwrap(), [true, false]);
    }
}
