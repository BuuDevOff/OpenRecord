//! The machine's PATH, which gains the installation folder so that `or`
//! runs from any terminal (ADR-0448), and loses it with the program.
//!
//! Only the text is worked on here. Everything else in it, `%NAMES%` that
//! Windows replaces included, stays as it is and where it is.

/// The longest PATH that is written: what an environment variable holds.
const LONGEST: usize = 32_766;

/// Whether `entry` of a PATH is the folder `dir`: quotes, a last `\` and
/// the case aside.
fn is(entry: &str, dir: &str) -> bool {
    let plain = |text: &str| {
        text.trim()
            .trim_matches('"')
            .trim_end_matches('\\')
            .to_lowercase()
    };
    plain(entry) == plain(dir)
}

/// `list` with `dir` after everything else. `None` when it is there already,
/// or when it would not fit.
#[must_use]
pub fn with(list: &str, dir: &str) -> Option<String> {
    if list.split(';').any(|entry| is(entry, dir)) {
        return None;
    }
    let between = if list.is_empty() || list.ends_with(';') {
        ""
    } else {
        ";"
    };
    let longer = format!("{list}{between}{dir}");
    (longer.encode_utf16().count() <= LONGEST).then_some(longer)
}

/// `list` without `dir`. `None` when it is not there.
#[must_use]
pub fn without(list: &str, dir: &str) -> Option<String> {
    let kept: Vec<&str> = list.split(';').filter(|entry| !is(entry, dir)).collect();
    let shorter = kept.join(";");
    (shorter != list).then_some(shorter)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = "C:\\Program Files\\Open Record";
    const LIST: &str = "%SystemRoot%\\system32;C:\\Tools;;\"C:\\With space\"";

    #[test]
    fn added_once_then_removed_the_rest_as_it_was() {
        let longer = with(LIST, DIR).unwrap();
        assert_eq!(longer, format!("{LIST};{DIR}"));
        assert_eq!(with(&longer, DIR), None, "an update adds nothing");
        assert_eq!(without(&longer, DIR).as_deref(), Some(LIST));
        assert_eq!(without(LIST, DIR), None);
        // Another program was added after it.
        let after = format!("{longer};C:\\Later");
        assert_eq!(without(&after, DIR), Some(format!("{LIST};C:\\Later")));
    }

    #[test]
    fn the_same_folder_written_another_way_is_known() {
        for entry in [
            "c:\\program files\\open record\\",
            "\"C:\\Program Files\\Open Record\"",
        ] {
            let list = format!("C:\\Tools;{entry}");
            assert_eq!(with(&list, DIR), None);
            assert_eq!(without(&list, DIR).as_deref(), Some("C:\\Tools"));
        }
        // A folder in it or beside it is another.
        let list = format!("{DIR}\\bin;{DIR} 2");
        assert_eq!(without(&list, DIR), None);
    }

    #[test]
    fn an_empty_end_adds_no_empty_entry_and_a_full_list_is_left_alone() {
        assert_eq!(with("C:\\A;", DIR), Some(format!("C:\\A;{DIR}")));
        assert_eq!(with("", DIR).as_deref(), Some(DIR));
        assert_eq!(with(&"a".repeat(LONGEST), DIR), None);
    }
}
