//! The languages of macOS's Language & Region settings, in their order, as
//! BCP 47 tags (ADR-0398).

use objc2_foundation::NSLocale;

/// The preferred languages, most preferred first.
pub(super) fn preferred_languages() -> Vec<String> {
    NSLocale::preferredLanguages()
        .iter()
        .map(|tag| tag.to_string())
        .filter(|tag| !tag.trim().is_empty())
        .collect()
}
