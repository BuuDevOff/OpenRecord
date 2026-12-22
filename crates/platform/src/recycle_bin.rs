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
//! as one for good, never as a move there. The macOS Trash and the Linux trash are not reached
//! yet: there the port refuses by naming the system and nothing is
//! removed.

use std::path::PathBuf;

use openrecord_application::ports::recycle_bin::{RecycleBin, RecycleError};

#[cfg(windows)]
mod win32;

/// The recycle bin of this system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemRecycleBin;

/// The system Open Record cannot reach a recycle bin on, if it is this
/// one.
const fn unsupported_system() -> Option<&'static str> {
    if cfg!(windows) {
        None
    } else if cfg!(target_os = "macos") {
        Some("macOS")
    } else if cfg!(target_os = "linux") {
        Some("Linux")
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
        #[cfg(windows)]
        {
            win32::recycle(files)
        }
        #[cfg(not(windows))]
        {
            // `unsupported_system` answered above on every other system.
            Err(RecycleError::Refused)
        }
    }
}

#[cfg(test)]
mod tests {
    //! No test sends a file to the real recycle bin: the files asked for
    //! here do not exist, so the shell is never called. The move itself
    //! is tested through the in-memory recycle bin of the application
    //! crate (`InMemoryRecycleBin`).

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
        if cfg!(windows) {
            assert_eq!(bin.unsupported_on(), None);
            assert_eq!(answer, Err(RecycleError::Gone));
        } else {
            let system = bin.unsupported_on().expect("named");
            assert_eq!(answer, Err(RecycleError::Unsupported { system }));
        }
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
