//! The only Windows call of the display languages. This module may use
//! `unsafe`; each block states why it is sound (ADR-0118, same policy as
//! ADR-0015).
//!
//! Source: `GetUserPreferredUILanguages`,
//! <https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getuserpreferreduilanguages>.
//! Declared here rather than through the `windows` crate, whose
//! `Win32_Globalization` feature would rebuild that crate for every
//! dependent for one function.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

/// `MUI_LANGUAGE_NAME` from `winnls.h`: answer with language names
/// (`fr-FR`) rather than identifiers.
const MUI_LANGUAGE_NAME: u32 = 0x8;

/// The most UTF-16 units the answer may take: about a hundred languages.
/// A longer answer is not read.
const MAX_UNITS: u32 = 4096;

#[link(name = "kernel32")]
extern "system" {
    fn GetUserPreferredUILanguages(
        flags: u32,
        count: *mut u32,
        buffer: *mut u16,
        units: *mut u32,
    ) -> i32;
}

/// The user's preferred UI languages, most preferred first; empty when
/// Windows cannot say.
pub(super) fn preferred_ui_languages() -> Vec<String> {
    let mut count = 0_u32;
    let mut units = 0_u32;
    // SAFETY: a null buffer with `units` 0 asks only for the size; both
    // out pointers are to locals that outlive the call.
    let sized = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            std::ptr::null_mut(),
            &raw mut units,
        )
    };
    if sized == 0 || units == 0 || units > MAX_UNITS {
        return Vec::new();
    }
    let mut buffer = vec![0_u16; units as usize];
    // SAFETY: `buffer` holds `units` initialized UTF-16 units, as the call
    // is told; it writes at most that many, and the out pointers are to
    // locals that outlive the call.
    let read = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            buffer.as_mut_ptr(),
            &raw mut units,
        )
    };
    if read == 0 {
        return Vec::new();
    }
    buffer.truncate(units as usize);
    split_names(&buffer)
}

/// The names of a double-null-terminated list of UTF-16 strings.
fn split_names(list: &[u16]) -> Vec<String> {
    list.split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .filter_map(|name| String::from_utf16(name).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn a_double_null_terminated_list_is_split_into_names() {
        assert_eq!(
            split_names(&utf16("fr-FR\0en-US\0\0")),
            vec!["fr-FR", "en-US"]
        );
        let none: Vec<String> = Vec::new();
        assert_eq!(split_names(&utf16("\0\0")), none);
        assert_eq!(split_names(&[]), none);
        // A name that is not UTF-16 is dropped, not the list.
        let mut broken = utf16("fr-FR\0");
        broken.extend([0xD800, 0, 0]);
        assert_eq!(split_names(&broken), vec!["fr-FR"]);
    }

    #[test]
    fn windows_answers_with_at_least_one_language_name() {
        let languages = preferred_ui_languages();
        assert_ne!(languages, Vec::<String>::new());
        for name in &languages {
            // A language name: letters, digits and hyphens.
            assert!(
                name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "{name}"
            );
        }
    }
}
