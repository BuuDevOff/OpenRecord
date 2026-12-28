//! The keys of a shortcut as the user reads them (ADR-0294): `Ctrl+Shift+Z`
//! in English, `Ctrl+Maj+Z` in French, as Windows and keyboards name them.
//! The `aria-keyshortcuts` values keep the names of the web standard in
//! every language.

use super::{current, text, Key, Language};

/// `keys` (GPUI syntax, such as `"ctrl-shift-z"`) as the user reads it,
/// in the language of the moment.
pub(crate) fn shortcut_label(keys: &str) -> String {
    shortcut_label_in(keys, current())
}

/// `keys` (GPUI syntax) as the user reads it in `language`.
pub(crate) fn shortcut_label_in(keys: &str, language: Language) -> String {
    let mac = cfg!(target_os = "macos");
    keys.split('-')
        .map(|part| {
            let key = match part {
                "ctrl" => Key::KeyNameCtrl,
                "cmd" => Key::KeyNameCmd,
                "shift" => Key::KeyNameShift,
                "alt" if mac => Key::KeyNameOption,
                "alt" => Key::KeyNameAlt,
                "escape" => Key::KeyNameEsc,
                "enter" if mac => Key::KeyNameReturn,
                "enter" => Key::KeyNameEnter,
                "backspace" if mac => Key::KeyNameDelete,
                "backspace" => Key::KeyNameBackspace,
                "delete" if mac => Key::KeyNameForwardDelete,
                "delete" => Key::KeyNameDel,
                "up" => Key::KeyNameUp,
                "down" => Key::KeyNameDown,
                "left" => Key::KeyNameLeft,
                "right" => Key::KeyNameRight,
                "menu" => Key::KeyNameMenu,
                other => return other.to_uppercase(),
            };
            text(key, language).to_owned()
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_as_a_keyboard_of_the_language_does() {
        let french = |keys| shortcut_label_in(keys, Language::French);
        assert_eq!(french("ctrl-shift-z"), "Ctrl+Maj+Z");
        assert_eq!(french("escape"), "Échap");
        assert_eq!(french("shift-f10"), "Maj+F10");
        assert_eq!(french("ctrl-left"), "Ctrl+Gauche");
        assert_eq!(
            shortcut_label_in("ctrl-shift-z", Language::English),
            "Ctrl+Shift+Z"
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(french("delete"), "Suppr");
            assert_eq!(french("enter"), "Entrée");
        }
    }
}
