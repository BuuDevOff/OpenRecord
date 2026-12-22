//! Which texts were asked for in English, for the tests that hold a page
//! drawn in French to asking for none (ADR-0294).

use std::cell::RefCell;

use super::{Key, Language};

thread_local! {
    /// The keys asked for in English on this thread since [`start`];
    /// `None` until then.
    static ENGLISH: RefCell<Option<Vec<Key>>> = const { RefCell::new(None) };
}

/// Note that `key` was asked for in `language`.
pub(super) fn note(key: Key, language: Language) {
    if language != Language::English {
        return;
    }
    ENGLISH.with_borrow_mut(|asked| {
        if let Some(asked) = asked.as_mut().filter(|asked| !asked.contains(&key)) {
            asked.push(key);
        }
    });
}

/// Start noting on this thread, forgetting what was noted before.
pub(crate) fn start() {
    ENGLISH.with_borrow_mut(|asked| *asked = Some(Vec::new()));
}

/// The keys asked for in English on this thread since [`start`], and stop
/// noting.
pub(crate) fn english() -> Vec<Key> {
    ENGLISH.with_borrow_mut(Option::take).unwrap_or_default()
}
