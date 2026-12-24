//! Whether Open Record wrote a video (ADR-0354), from what its muxers
//! leave in every file: the name of the video handler in MP4 and MOV
//! ([`crate::classic`]), the name of the muxing application in Matroska
//! and WebM. The mark is in the file, so it stays when the file is
//! renamed, moved or copied, and a file without it is not Open Record's
//! whatever its name says.

use std::fs::File;
use std::io::Read;
use std::path::Path;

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
