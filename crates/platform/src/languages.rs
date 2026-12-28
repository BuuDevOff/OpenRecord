//! The display languages the user asked the system for (ADR-0118).
//!
//! On Windows, [`SystemDisplayLanguages`] reads the user's preferred UI
//! languages (`GetUserPreferredUILanguages`), as BCP 47 tags. On macOS it
//! reads the list of Language & Region (`NSLocale.preferredLanguages`):
//! an app started from the Finder has no locale in its environment. On
//! Linux, and on macOS should that list be empty, it reads the locale
//! environment as gettext does: `LANGUAGE`, then the first of `LC_ALL`,
//! `LC_MESSAGES` and `LANG`.

use openrecord_application::ports::system_languages::SystemLanguages;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win32;

/// The display languages the system prefers.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemDisplayLanguages;

impl SystemLanguages for SystemDisplayLanguages {
    fn preferred(&self) -> Vec<String> {
        #[cfg(windows)]
        {
            win32::preferred_ui_languages()
        }
        #[cfg(target_os = "macos")]
        {
            let listed = macos::preferred_languages();
            if !listed.is_empty() {
                return listed;
            }
        }
        #[cfg(not(windows))]
        {
            from_environment(|name| std::env::var(name).ok())
        }
    }
}

/// The languages a gettext-style locale environment names, most
/// preferred first, reading each variable through `get`. `LANGUAGE` is a
/// colon-separated list, honoured unless the locale is `C` or `POSIX`
/// (which also name no language themselves).
#[cfg_attr(windows, allow(dead_code))]
fn from_environment(get: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name: &str| get(name).filter(|value| !value.trim().is_empty());
    let locale = set("LC_ALL")
        .or_else(|| set("LC_MESSAGES"))
        .or_else(|| set("LANG"));
    let plain = locale
        .as_deref()
        .is_some_and(|locale| matches!(locale.trim(), "C" | "POSIX") || locale.starts_with("C."));
    if plain {
        return Vec::new();
    }
    let mut languages: Vec<String> = set("LANGUAGE").map_or_else(Vec::new, |list| {
        list.split(':')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    });
    languages.extend(locale.map(|locale| locale.trim().to_owned()));
    languages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn the_environment_is_read_as_gettext_reads_it() {
        assert_eq!(
            from_environment(env(&[("LANG", "fr_FR.UTF-8")])),
            vec!["fr_FR.UTF-8"]
        );
        // LC_ALL wins over LC_MESSAGES, which wins over LANG.
        assert_eq!(
            from_environment(env(&[
                ("LANG", "en_US.UTF-8"),
                ("LC_MESSAGES", "de_DE.UTF-8"),
                ("LC_ALL", "fr_CA.UTF-8"),
            ])),
            vec!["fr_CA.UTF-8"]
        );
        assert_eq!(
            from_environment(env(&[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "fr_BE")])),
            vec!["fr_BE"]
        );
        // LANGUAGE lists preferences before the locale.
        assert_eq!(
            from_environment(env(&[("LANGUAGE", "de:fr::en"), ("LANG", "en_US.UTF-8")])),
            vec!["de", "fr", "en", "en_US.UTF-8"]
        );
        // Empty variables are not set.
        assert_eq!(
            from_environment(env(&[("LC_ALL", " "), ("LANG", "fr_FR")])),
            vec!["fr_FR"]
        );
    }

    #[test]
    fn a_plain_c_locale_or_nothing_names_no_language() {
        let none: Vec<String> = Vec::new();
        assert_eq!(from_environment(env(&[])), none);
        for plain in ["C", "POSIX", "C.UTF-8"] {
            assert_eq!(
                from_environment(env(&[("LANGUAGE", "fr"), ("LC_ALL", plain)])),
                none,
                "{plain}"
            );
        }
    }

    #[test]
    fn the_system_names_its_languages_without_failing() {
        // Whatever this machine prefers, every answer is a tag, never an
        // empty or padded one. Which languages it names is not checked.
        for tag in SystemDisplayLanguages.preferred() {
            assert_ne!(tag, "");
            assert_eq!(tag.trim(), tag);
            assert!(!tag.contains('\0'));
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_lists_at_least_one_language() {
        assert_ne!(macos::preferred_languages(), Vec::<String>::new());
    }
}
