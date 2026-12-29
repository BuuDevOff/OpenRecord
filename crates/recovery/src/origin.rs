//! Whether Open Record wrote a video (ADR-0354), from what its muxers
//! leave in every file: the name of the video handler in MP4 and MOV
//! ([`crate::classic`]), the name of the muxing application in Matroska
//! and WebM. The mark is in the file, so it stays when the file is
//! renamed, moved or copied, and a file without it is not Open Record's
//! whatever its name says.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

use openrecord_application::ports::recording_library::BroughtClip;
use openrecord_application::services::recordings_folder::MediaKind;

use crate::classic::read_classic;

/// `MuxingApp` and its value, as Open Record's Matroska writer puts them
/// in the segment information, at the start of the file.
const MATROSKA_MARK: &[u8] = b"\x4D\x80\x8BOpen Record";
/// Bytes read at the start of a Matroska file: its header, its seek head
/// and its segment information are far smaller.
const MATROSKA_HEAD: u64 = 4_096;

/// Whether Open Record's muxers wrote the video at `path`. `false` for a
/// file that cannot be read.
pub(crate) fn made_here(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("mp4" | "mov") => read_classic(path).is_some_and(|movie| movie.ours),
        Some("mkv" | "webm") => {
            let mut head = Vec::new();
            File::open(path)
                .and_then(|file| file.take(MATROSKA_HEAD).read_to_end(&mut head))
                .is_ok()
                && names_open_record(&head)
        }
        _ => false,
    }
}

/// Where the video of another program at `path` was put among the clips of
/// the recordings folder `library` (ADR-0428); `None` when it is not among
/// them.
pub(crate) fn brought_to(library: &Path, path: &Path) -> Option<BroughtClip> {
    let mut parts = path.strip_prefix(library).ok()?.components();
    let Component::Normal(first) = parts.next()? else {
        return None;
    };
    if !first.eq_ignore_ascii_case(MediaKind::Replay.folder_name()) {
        return None;
    }
    let game = parts.next()?;
    // The last part is the file itself.
    let below = parts.next().is_some();
    Some(BroughtClip {
        game: below.then(|| game.as_os_str().to_string_lossy().into_owned()),
    })
}

/// Whether the first bytes of a Matroska file name Open Record.
fn names_open_record(head: &[u8]) -> bool {
    head.windows(MATROSKA_MARK.len())
        .any(|bytes| bytes == MATROSKA_MARK)
}

#[cfg(test)]
mod tests {
    //! Files of the app's own writers are read in `tests/library_origin.rs`.

    use super::*;

    #[test]
    fn a_video_is_among_the_clips_by_its_folder_alone() {
        let library = Path::new("videos");
        let game = |path: &str| brought_to(library, &library.join(path)).map(|clip| clip.game);
        assert_eq!(game("Replay/a.mp4"), Some(None));
        assert_eq!(game("replay/Hades/a.mp4"), Some(Some("Hades".to_owned())));
        assert_eq!(
            game("Replay/Hades/2026/a.mp4"),
            Some(Some("Hades".to_owned()))
        );
        for elsewhere in ["a.mp4", "Record/a.mp4", "Mine/Replay/a.mp4", "Replay"] {
            assert_eq!(game(elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn a_matroska_file_is_told_by_its_muxer_and_not_by_its_title() {
        assert!(names_open_record(
            b"....\x4D\x80\x8BOpen Record\x57\x41\x8B"
        ));
        assert!(!names_open_record(b"....\x4D\x80\x8BLavf61.1.10"));
        assert!(!names_open_record(b"\x7B\xA9\x8BOpen Record"));
        assert!(!names_open_record(b""));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_nobody_s() {
        assert!(!made_here(Path::new("nowhere/clip.mp4")));
        assert!(!made_here(Path::new("nowhere/clip.mkv")));
        assert!(!made_here(Path::new("nowhere/clip.avi")));
        assert!(!made_here(Path::new("clip")));
    }
}
