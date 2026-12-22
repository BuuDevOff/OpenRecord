//! The preferences read as Open Record starts (ADR-0249): the language
//! the user chose for the interface (ADR-0118), and what the startup
//! recovery is told (ADR-0025, `TASK.md` 8.6 and 11.7).
//!
//! The interface language is kept as a primary BCP 47 language subtag,
//! such as `fr`, and the absence of one means System: follow the
//! computer's display languages. The application does not know which
//! languages the interface has, so a valid tag of a language this build
//! does not speak is kept as it is; the interface reads it as System.

/// The longest language tag the preferences keep, in letters.
pub const MAX_LANGUAGE_TAG: usize = 8;

/// Whether `tag` may be kept as the interface language: a primary
/// BCP 47 language subtag, 2 to [`MAX_LANGUAGE_TAG`] lowercase ASCII
/// letters, such as `en` or `fr`.
#[must_use]
pub fn is_valid_language_tag(tag: &str) -> bool {
    (2..=MAX_LANGUAGE_TAG).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_lowercase())
}

/// What the startup recovery is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecoveryPreferences {
    /// Whether the recordings folder is scanned for unfinished recordings
    /// as Open Record starts. When off, nothing is scanned until the user
    /// asks, from Settings > Recovery or the report.
    pub scan_at_start: bool,
}

impl RecoveryPreferences {
    /// What holds until the user changes it: a scan at every start.
    pub const DEFAULT: Self = Self {
        scan_at_start: true,
    };
}

impl Default for RecoveryPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_tag_is_a_short_lowercase_primary_subtag() {
        for tag in ["en", "fr", "de", "fil", "abcdefgh"] {
            assert!(is_valid_language_tag(tag), "{tag}");
        }
        for tag in [
            "",
            "e",
            "FR",
            "fr-FR",
            "fr_FR",
            " fr",
            "fr ",
            "abcdefghi",
            "f1",
            "é",
        ] {
            assert!(!is_valid_language_tag(tag), "{tag:?}");
        }
    }

    #[test]
    fn the_startup_scan_is_on_until_the_user_turns_it_off() {
        assert!(RecoveryPreferences::default().scan_at_start);
        assert_eq!(RecoveryPreferences::default(), RecoveryPreferences::DEFAULT);
    }
}
