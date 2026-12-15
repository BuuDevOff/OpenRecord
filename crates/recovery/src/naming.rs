//! File names of a recording's journal, repaired copies and unfinished
//! repair files (ADR-0025).
//!
//! `clip.mp4` is journaled in `clip.mp4.orjournal`. Its repaired copies
//! are `clip.recovered.mp4`, then `clip.recovered-2.mp4` up to
//! `clip.recovered-99.mp4`. A repair writes `<copy>.orpartial` first and
//! renames it when it is complete and checked.

use std::path::{Component, Path};

use crate::journal::JOURNAL_EXTENSION;

/// Tag inserted before the extension of a repaired copy.
pub(crate) const OUTPUT_TAG: &str = "recovered";

/// Extension appended to a repaired copy while it is being written.
pub(crate) const PARTIAL_EXTENSION: &str = "orpartial";

/// Repaired copies per recording: `recovered`, then `recovered-2` to
/// `recovered-99`.
pub(crate) const MAX_OUTPUTS: u32 = 99;

/// `name` split at its last dot: `clip.mp4` gives `("clip", Some("mp4"))`.
/// A leading dot does not start an extension (`.mp4` has none).
fn split_extension(name: &str) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], Some(&name[dot + 1..])),
        _ => (name, None),
    }
}

/// The name of repaired copy `index` (1 to [`MAX_OUTPUTS`]) of the
/// recording `media`.
pub(crate) fn output_name(media: &str, index: u32) -> String {
    let (stem, extension) = split_extension(media);
    let tag = if index <= 1 {
        OUTPUT_TAG.to_owned()
    } else {
        format!("{OUTPUT_TAG}-{index}")
    };
    match extension {
        Some(extension) => format!("{stem}.{tag}.{extension}"),
        None => format!("{stem}.{tag}"),
    }
}

/// The temporary name of a repaired copy while it is written.
pub(crate) fn partial_name(output: &str) -> String {
    format!("{output}.{PARTIAL_EXTENSION}")
}

/// If `name` is a repaired copy, the recording it was made from and its
/// index.
pub(crate) fn output_of(name: &str) -> Option<(String, u32)> {
    let (base, extension) = split_extension(name);
    if let Some(extension) = extension {
        if let Some((stem, index)) = tagged(base) {
            return Some((format!("{stem}.{extension}"), index));
        }
    }
    tagged(name).map(|(stem, index)| (stem.to_owned(), index))
}

/// `stem.recovered` gives `(stem, 1)`, `stem.recovered-N` gives
/// `(stem, N)` for N from 2 to [`MAX_OUTPUTS`] written without leading
/// zeros.
fn tagged(base: &str) -> Option<(&str, u32)> {
    let (stem, tag) = base.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    if tag == OUTPUT_TAG {
        return Some((stem, 1));
    }
    let number = tag.strip_prefix(OUTPUT_TAG)?.strip_prefix('-')?;
    if number.starts_with('0') || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let index: u32 = number.parse().ok()?;
    (2..=MAX_OUTPUTS).contains(&index).then_some((stem, index))
}

/// If `name` is an unfinished repair file, the name of the copy it was
/// becoming.
pub(crate) fn partial_of(name: &str) -> Option<&str> {
    name.strip_suffix(PARTIAL_EXTENSION)?
        .strip_suffix('.')
        .filter(|output| !output.is_empty())
}

/// If `name` is a journal, the name of the recording it journals.
pub(crate) fn media_of_journal(name: &str) -> Option<&str> {
    name.strip_suffix(JOURNAL_EXTENSION)?
        .strip_suffix('.')
        .filter(|media| !media.is_empty())
}

/// Extensions of the files a scan reads without a journal: MP4 and
/// Matroska recordings, WebM, and classic MOV files, for which it says
/// nothing can be recovered.
const MEDIA_EXTENSIONS: [&str; 4] = ["mp4", "mkv", "webm", "mov"];

/// Whether a file name ends in `.mp4`, `.mkv`, `.webm` or `.mov`, in any
/// case.
pub(crate) fn is_media(name: &str) -> bool {
    matches!(
        split_extension(name),
        (_, Some(extension)) if MEDIA_EXTENSIONS
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    )
}

/// Whether the media name written in a journal header designates the
/// recording `expected` next to it: a plain file name (no separator, no
/// drive or stream colon, not `.` or `..`) equal to it.
pub(crate) fn names_media(header_media: &str, expected: &str) -> bool {
    let plain = !header_media.contains(['/', '\\', ':'])
        && matches!(
            Path::new(header_media)
                .components()
                .collect::<Vec<_>>()
                .as_slice(),
            [Component::Normal(_)]
        );
    plain && header_media == expected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_named_before_the_extension() {
        assert_eq!(output_name("clip.mp4", 1), "clip.recovered.mp4");
        assert_eq!(output_name("clip.mp4", 2), "clip.recovered-2.mp4");
        assert_eq!(output_name("clip.MP4", 99), "clip.recovered-99.MP4");
        assert_eq!(output_name("my.clip.mp4", 1), "my.clip.recovered.mp4");
        assert_eq!(output_name("clip", 1), "clip.recovered");
        assert_eq!(output_name(".mp4", 3), ".mp4.recovered-3");
        assert_eq!(
            output_name("clip été 日本.mp4", 1),
            "clip été 日本.recovered.mp4"
        );
        assert_eq!(
            partial_name("clip.recovered.mp4"),
            "clip.recovered.mp4.orpartial"
        );
    }

    #[test]
    fn copies_are_recognised_and_traced_back() {
        for media in [
            "clip.mp4",
            "clip.MP4",
            "my.clip.mp4",
            "clip",
            "clip été 日本.mp4",
        ] {
            for index in [1, 2, 10, 99] {
                assert_eq!(
                    output_of(&output_name(media, index)),
                    Some((media.to_owned(), index)),
                    "{media} {index}"
                );
            }
        }
        for name in [
            "clip.mp4",
            "clip.recovered-1.mp4",
            "clip.recovered-02.mp4",
            "clip.recovered-100.mp4",
            "clip.recovered-x.mp4",
            "clip.recovered-.mp4",
            "clip.recoveredx.mp4",
            ".recovered.mp4",
            "recovered",
        ] {
            assert_eq!(output_of(name), None, "{name}");
        }
        assert_eq!(
            partial_of("clip.recovered.mp4.orpartial"),
            Some("clip.recovered.mp4")
        );
        assert_eq!(partial_of(".orpartial"), None);
        assert_eq!(partial_of("clip.mp4"), None);
    }

    #[test]
    fn journals_name_their_recording() {
        assert_eq!(media_of_journal("clip.mp4.orjournal"), Some("clip.mp4"));
        assert_eq!(media_of_journal("été.mp4.orjournal"), Some("été.mp4"));
        assert_eq!(media_of_journal(".orjournal"), None);
        assert_eq!(media_of_journal("clip.mp4"), None);
        for media in ["clip.mp4", "CLIP.Mp4", "clip.mkv", "clip.WebM", "clip.mov"] {
            assert!(is_media(media), "{media}");
        }
        for other in ["clip.mp4.orjournal", ".mp4", "clip.avi", "clip.mka", "clip"] {
            assert!(!is_media(other), "{other}");
        }
    }

    #[test]
    fn a_journal_must_name_its_own_recording_plainly() {
        assert!(names_media("clip.mp4", "clip.mp4"));
        assert!(names_media("clip été.mp4", "clip été.mp4"));
        assert!(!names_media("other.mp4", "clip.mp4"));
        assert!(!names_media("Clip.mp4", "clip.mp4"));
        for bad in [
            "",
            ".",
            "..",
            "../clip.mp4",
            "dir/clip.mp4",
            "dir\\clip.mp4",
            "/clip.mp4",
            "C:clip.mp4",
            "C:\\clip.mp4",
            "clip.mp4:stream",
        ] {
            assert!(!names_media(bad, bad), "{bad}");
        }
    }
}
