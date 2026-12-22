//! Copying text for the user (`TASK.md` 3.3, ADR-0206): a recording's
//! folder name, an error's details. Through GPUI's clipboard, which the
//! test platform keeps in memory, so tests read back what was copied.
//! What is copied is never logged: it may hold a path.

use gpui::{App, ClipboardItem};

/// Put `text` on the system clipboard, in place of what it held.
pub(crate) fn copy_text(text: impl Into<String>, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn copied_text_replaces_what_the_clipboard_held(cx: &mut TestAppContext) {
        cx.update(|cx| copy_text("first", cx));
        cx.update(|cx| copy_text(String::from("Could not save the replay."), cx));
        let held = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(held.as_deref(), Some("Could not save the replay."));
    }
}
