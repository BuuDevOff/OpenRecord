//! The system's recycle bin (ADR-0228), where the recordings library
//! sends the files the user deletes.
//!
//! On Windows, [`SystemRecycleBin`] hands the files to the shell's
//! `IFileOperation` with undo, in one operation on a thread of its own.
//! Open Record never deletes for good (ADR-0241): a file whose drive has
//! no Recycle Bin, whose bin removes files at once or that is larger than
//! the bin holds is refused before the shell is asked, a progress sink
//! refuses any delete whose flags do not ask for the Recycle Bin (whether
//! the shell clears that flag when it cannot recycle is not verified),
//! and a delete the shell reports without a copy in the bin is answered
//! as one for good, never as a move there. A file another program is
//! still writing (a second Open Record that records it) is refused too:
//! the files of a recording are opened so that others may delete them,
//! and the shell would take them from under their writer.
//!
//! On Linux the files are renamed into the trash of their volume, as the
//! freedesktop.org specification says, and on macOS `NSFileManager` moves
//! them (ADR-0398). The same rules hold: a file whose volume takes no trash
//! stays, one being written is refused, and when one of several cannot go,
//! all stay.

use std::path::PathBuf;

use openrecord_application::ports::recycle_bin::{RecycleBin, RecycleError};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win32;

#[cfg(target_os = "linux")]
use linux::has_a_writer;
#[cfg(target_os = "macos")]
use macos::has_a_writer;

/// The recycle bin of this system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRecycleBin;

/// The system Open Record cannot reach a recycle bin on, if it is this
/// one.
const fn unsupported_system() -> Option<&'static str> {
    if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
        None
    } else {
        Some("this system")
    }
}

/// The files of `files` that are there; links count as there.
fn present(files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|file| file.symlink_metadata().is_ok())
        .cloned()
        .collect()
}

/// `ERROR_SHARING_VIOLATION`: the file is open in a way this open refuses.
#[cfg(windows)]
const SHARING_VIOLATION: i32 = 32;

/// Whether a program has `file` open for writing: opening it while
/// refusing writers fails then. Readers do not count.
#[cfg(windows)]
fn has_a_writer(file: &std::path::Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_DELETE: u32 = 0x4;
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(file)
        .is_err_and(|error| error.raw_os_error() == Some(SHARING_VIOLATION))
}

impl RecycleBin for SystemRecycleBin {
    fn unsupported_on(&self) -> Option<&'static str> {
        unsupported_system()
    }

    fn recycle(&self, files: &[PathBuf]) -> Result<(), RecycleError> {
        if let Some(system) = unsupported_system() {
            return Err(RecycleError::Unsupported { system });
        }
        let files = present(files);
        if files.is_empty() {
            return Err(RecycleError::Gone);
        }
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            if files.iter().any(|file| has_a_writer(file)) {
                tracing::warn!("a file still being written was not moved to the recycle bin");
                return Err(RecycleError::Refused);
            }
            #[cfg(windows)]
            {
                win32::recycle(files)
            }
            #[cfg(target_os = "linux")]
            {
                linux::recycle(&files)
            }
            #[cfg(target_os = "macos")]
            {
                macos::recycle(&files)
            }
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            // `unsupported_system` answered above on every other system.
            Err(RecycleError::Refused)
        }
    }
}

#[cfg(test)]
mod tests {
    //! No test here sends a file to the real recycle bin: the files asked
    //! for do not exist, so the system is never called. The move itself is
    //! tested through the in-memory recycle bin of the application crate
    //! (`InMemoryRecycleBin`), on Linux with a trash of the test's own, and
    //! on macOS with files taken back out of the Trash.

    use super::*;

    fn missing() -> Vec<PathBuf> {
        let folder = std::env::temp_dir().join(format!(
            "openrecord-recycle-test-{}-missing",
            std::process::id()
        ));
        vec![folder.join("clip.mp4"), folder.join("clip.mp4.orjournal")]
    }

    #[test]
    fn files_that_are_not_there_are_skipped_before_the_system_is_asked() {
        assert_eq!(present(&missing()), Vec::<PathBuf>::new());
        let bin = SystemRecycleBin;
        let answer = bin.recycle(&missing());
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert_eq!(bin.unsupported_on(), None);
            assert_eq!(answer, Err(RecycleError::Gone));
        } else {
            let system = bin.unsupported_on().expect("named");
            assert_eq!(answer, Err(RecycleError::Unsupported { system }));
        }
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_file_another_program_writes_is_told_from_one_it_reads() {
        // Not through `recycle`, which would send the file to the bin if
        // the check were gone.
        let folder = std::env::temp_dir().join(format!(
            "openrecord-recycle-test-{}-writer",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("clip.mp4");
        // As a recording's file is made (`create_durable_file`).
        let writer = std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&file)
            .unwrap();
        assert!(has_a_writer(&file));
        drop(writer);
        let reader = std::fs::File::open(&file).unwrap();
        assert!(!has_a_writer(&file));
        drop(reader);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!has_a_writer(&file), "a file that is gone has none");
    }

    #[test]
    fn a_file_that_is_there_is_kept_in_the_list() {
        let folder = std::env::temp_dir().join(format!(
            "openrecord-recycle-test-{}-present",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("clip.mp4");
        std::fs::write(&file, b"x").unwrap();
        let listed = present(&[file.clone(), folder.join("gone.mp4")]);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(listed, [file]);
    }
}
