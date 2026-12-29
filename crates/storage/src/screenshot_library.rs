//! The screenshots of a recordings folder (ADR-0354):
//! [`FsScreenshotLibrary`] lists the PNG files Open Record made there and
//! in its subfolders, and no other picture.
//!
//! A screenshot says who made it right after its header
//! ([`crate::png::made_here`]). Those taken before Open Record wrote that
//! are known by their name, `Screenshot 2026-12-22 14-03-05.png`, which is
//! not how Windows names its own. Only the first bytes of a file are read,
//! nothing is written, and links are not followed. Paths reach the user's
//! screen, never the logs.

use std::cmp::Reverse;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use openrecord_application::ports::recording_library::{
    named_at_a_time, Library, LibraryEntry, LibraryError, LibraryState, RecordingLibrary,
    SCREENSHOT_PREFIX,
};
use tracing::{info, warn};

use crate::png::{made_here, picture_size, HEAD_LEN};

/// Subfolders looked into below the folder, as for recordings.
const MAX_DEPTH: u32 = 3;
/// Folders read at most, as for recordings.
const MAX_FOLDERS: usize = 1_000;

/// Lists screenshots from the disk.
#[derive(Debug, Default, Clone, Copy)]
pub struct FsScreenshotLibrary;

impl RecordingLibrary for FsScreenshotLibrary {
    /// The screenshots of `folder`, newest first. One is written whole
    /// before it has its content, so none is ever in progress.
    fn list(&self, folder: &Path, _in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        let entries = fs::read_dir(folder).map_err(|error| not_listed(folder, &error))?;
        let mut library = Library {
            folder: folder.to_path_buf(),
            ..Library::default()
        };
        let mut waiting = vec![(entries, 0)];
        let mut folders = 1;
        while let Some((entries, depth)) = waiting.pop() {
            for entry in entries.flatten() {
                // A link is neither a file nor a folder here.
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_file() {
                    library.entries.extend(screenshot(&entry));
                } else if kind.is_dir() && depth < MAX_DEPTH && folders < MAX_FOLDERS {
                    folders += 1;
                    match fs::read_dir(entry.path()) {
                        Ok(entries) => waiting.push((entries, depth + 1)),
                        Err(_) => library.unreadable_folders += 1,
                    }
                }
            }
        }
        library.entries.sort_by(|a, b| {
            (Reverse(a.modified), &a.name, &a.path).cmp(&(Reverse(b.modified), &b.name, &b.path))
        });
        info!(
            entries = library.entries.len(),
            unreadable_folders = library.unreadable_folders,
            "screenshots listed"
        );
        Ok(library)
    }
}

/// Why `folder`, which the system refused with `error`, is not listed: as
/// for the recordings. Only a failure nothing on the screen explains is
/// worth a warning, which may become an error report.
fn not_listed(folder: &Path, error: &io::Error) -> LibraryError {
    let gone = matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    );
    let why = match error.kind() {
        io::ErrorKind::PermissionDenied => LibraryError::Denied,
        // A drive or a share that is away has no folder above either.
        _ if gone && folder.ancestors().skip(1).any(is_folder) => LibraryError::Missing,
        _ if gone || !is_folder(folder) => LibraryError::Unreachable,
        _ => {
            warn!(kind = ?error.kind(), "the screenshots could not be listed");
            return LibraryError::Scan(error.to_string());
        }
    };
    info!("the folder of the screenshots is not there to be listed");
    why
}

/// Whether `folder` names a folder that is there.
fn is_folder(folder: &Path) -> bool {
    !folder.as_os_str().is_empty() && folder.is_dir()
}

/// `entry` as a file of the library, when it is a screenshot of Open
/// Record.
fn screenshot(entry: &fs::DirEntry) -> Option<LibraryEntry> {
    let path = entry.path();
    let png = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    if !png {
        return None;
    }
    let mut head = Vec::with_capacity(HEAD_LEN);
    let file = File::open(&path).ok()?;
    let metadata = file.metadata().ok()?;
    file.take(HEAD_LEN as u64).read_to_end(&mut head).ok()?;
    let pixels = picture_size(&head)?;
    let name = entry.file_name().to_string_lossy().into_owned();
    if !made_here(&head) && !named_as_ours(&name) {
        return None;
    }
    Some(LibraryEntry {
        path,
        name,
        container: None,
        bytes: Some(metadata.len()),
        modified: metadata.modified().ok(),
        duration: None,
        video_tracks: 0,
        audio_tracks: 0,
        codecs: Vec::new(),
        state: LibraryState::Complete,
        copy_of: None,
        made_here: true,
        brought: None,
        pixels: Some(pixels),
    })
}

/// Whether `name` is one [`crate::FsScreenshotWriter`] gives the
/// screenshot service's stem: `Screenshot <date> <time>.png`, or with `-2`
/// and up before the extension.
fn named_as_ours(name: &str) -> bool {
    let Some((counter, _)) =
        named_at_a_time(name, SCREENSHOT_PREFIX).and_then(|after| after.rsplit_once('.'))
    else {
        return false;
    };
    counter.is_empty()
        || counter
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::recording_library::LibraryKind;
    use openrecord_application::ports::screenshot::{BgraImage, ScreenshotWriter};

    use super::*;
    use crate::test_support::TempDir;
    use crate::FsScreenshotWriter;

    fn take(folder: &Path, stem: &str) -> PathBuf {
        let bgra = [0xFF; 3 * 2 * 4];
        let image = BgraImage {
            width: 3,
            height: 2,
            bgra: &bgra,
        };
        FsScreenshotWriter.write(folder, stem, image).unwrap().0
    }

    /// The file at `path` as a build before the mark wrote it.
    fn without_mark(path: &Path) {
        let mut png = fs::read(path).unwrap();
        png.drain(crate::png::MARK_AT..HEAD_LEN);
        fs::write(path, png).unwrap();
    }

    fn names(library: &Library) -> Vec<&str> {
        let mut names: Vec<_> = library
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn a_screenshot_is_listed_with_its_size_under_any_name() {
        let dir = TempDir::new("screenshots-listed");
        let path = take(dir.path(), "Screenshot 2026-12-22 14-03-05");
        fs::rename(&path, dir.path().join("Best moment.PNG")).unwrap();
        let below = dir.path().join("2026");
        fs::create_dir(&below).unwrap();
        take(&below, "Screenshot 2026-12-23 14-03-05");
        let library = FsScreenshotLibrary.list(dir.path(), &[]).unwrap();
        assert_eq!(
            names(&library),
            ["Best moment.PNG", "Screenshot 2026-12-23 14-03-05.png"]
        );
        for entry in &library.entries {
            assert_eq!(entry.pixels, Some((3, 2)));
            assert_eq!(entry.kind(), LibraryKind::Screenshot);
            assert!(entry.made_here && entry.bytes.is_some() && entry.modified.is_some());
        }
    }

    #[test]
    fn one_taken_before_the_mark_is_known_by_its_name_alone() {
        let dir = TempDir::new("screenshots-older");
        for stem in [
            "Screenshot 2026-12-22 14-03-05",
            "Screenshot 2026-12-22 14-03-05-2",
            // As Windows names its own.
            "Screenshot 2026-12-22 140305",
            "Screenshot 2026-12-22 14-03-05 edited",
            "holiday",
        ] {
            without_mark(&take(dir.path(), stem));
        }
        let library = FsScreenshotLibrary.list(dir.path(), &[]).unwrap();
        assert_eq!(
            names(&library),
            [
                "Screenshot 2026-12-22 14-03-05-2.png",
                "Screenshot 2026-12-22 14-03-05.png"
            ]
        );
    }

    #[test]
    fn a_file_that_is_no_picture_is_left_out() {
        let dir = TempDir::new("screenshots-damaged");
        let named = |name: &str| dir.path().join(name);
        fs::write(named("Screenshot 2026-12-22 14-03-05.png"), b"").unwrap();
        fs::write(
            named("Screenshot 2026-12-22 14-03-06.png"),
            b"not a picture",
        )
        .unwrap();
        fs::write(named("Screenshot 2026-12-22 14-03-07.jpg"), b"jpeg").unwrap();
        fs::create_dir(named("Screenshot 2026-12-22 14-03-08.png")).unwrap();
        let listed = FsScreenshotLibrary.list(dir.path(), &[]).unwrap();
        assert_eq!(listed.entries, []);
    }

    #[test]
    fn a_folder_not_made_yet_is_told_apart_from_a_place_out_of_reach() {
        let dir = TempDir::new("screenshots-no-folder");
        let refused = |folder: &Path| FsScreenshotLibrary.list(folder, &[]).unwrap_err();
        // As before the first recording: nothing is wrong.
        assert_eq!(refused(&dir.path().join("gone")), LibraryError::Missing);
        assert_eq!(refused(Path::new("gone/below")), LibraryError::Unreachable);
    }
}
