//! A recording library and a recycle bin held in memory, for tests.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::ports::recording_library::{Library, LibraryEntry, LibraryError, RecordingLibrary};
use crate::ports::recycle_bin::{RecycleBin, RecycleError};

/// Lists the entries the test set, for whichever folder it is asked
/// about, and remembers what it was asked.
#[derive(Debug)]
pub struct InMemoryRecordingLibrary {
    answer: Mutex<Result<Vec<LibraryEntry>, LibraryError>>,
    asked: Mutex<Vec<(PathBuf, Vec<PathBuf>)>>,
}

impl InMemoryRecordingLibrary {
    /// A library that lists `entries` until [`InMemoryRecordingLibrary::set`].
    #[must_use]
    pub fn new(entries: Vec<LibraryEntry>) -> Self {
        Self {
            answer: Mutex::new(Ok(entries)),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// Answer `answer` from now on.
    pub fn set(&self, answer: Result<Vec<LibraryEntry>, LibraryError>) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    /// Every list asked for, oldest first: the folder and the files said
    /// to be in progress.
    #[must_use]
    pub fn asked(&self) -> Vec<(PathBuf, Vec<PathBuf>)> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl RecordingLibrary for InMemoryRecordingLibrary {
    fn list(&self, folder: &Path, in_progress: &[PathBuf]) -> Result<Library, LibraryError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((folder.to_path_buf(), in_progress.to_vec()));
        let entries = self
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        Ok(Library {
            folder: folder.to_path_buf(),
            entries,
            unreadable_folders: 0,
        })
    }
}

/// Takes every file it is given as there, answers what the test set and
/// remembers each operation. Touches no file.
#[derive(Debug)]
pub struct InMemoryRecycleBin {
    unsupported_on: Option<&'static str>,
    answer: Mutex<Result<(), RecycleError>>,
    recycled: Mutex<Vec<Vec<PathBuf>>>,
}

impl InMemoryRecycleBin {
    /// A recycle bin that takes everything until
    /// [`InMemoryRecycleBin::set`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            unsupported_on: None,
            answer: Mutex::new(Ok(())),
            recycled: Mutex::new(Vec::new()),
        }
    }

    /// No recycle bin on `system`: every call is refused by name.
    #[must_use]
    pub fn unsupported(system: &'static str) -> Self {
        Self {
            unsupported_on: Some(system),
            ..Self::new()
        }
    }

    /// Answer `answer` from now on.
    pub fn set(&self, answer: Result<(), RecycleError>) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    /// The files of every operation that was answered `Ok`, oldest first.
    #[must_use]
    pub fn recycled(&self) -> Vec<Vec<PathBuf>> {
        self.recycled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Default for InMemoryRecycleBin {
    fn default() -> Self {
        Self::new()
    }
}

impl RecycleBin for InMemoryRecycleBin {
    fn unsupported_on(&self) -> Option<&'static str> {
        self.unsupported_on
    }

    fn recycle(&self, files: &[PathBuf]) -> Result<(), RecycleError> {
        if let Some(system) = self.unsupported_on {
            return Err(RecycleError::Unsupported { system });
        }
        if files.is_empty() {
            return Err(RecycleError::Gone);
        }
        self.answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        self.recycled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(files.to_vec());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_answers_what_was_set_for_the_folder_asked() {
        let library = InMemoryRecordingLibrary::new(Vec::new());
        let listed = library
            .list(Path::new("videos"), &[PathBuf::from("videos/live.mp4")])
            .unwrap();
        assert_eq!(listed.folder, Path::new("videos"));
        assert_eq!(listed.entries, Vec::new());
        library.set(Err(LibraryError::Scan("no access".into())));
        assert!(library.list(Path::new("videos"), &[]).is_err());
        assert_eq!(library.asked().len(), 2);
        assert_eq!(
            library.asked()[0].1,
            [PathBuf::from("videos/live.mp4")],
            "the files in progress are passed on"
        );
    }

    #[test]
    fn the_recycle_bin_keeps_each_operation_and_refuses_by_name() {
        let bin = InMemoryRecycleBin::new();
        assert_eq!(bin.unsupported_on(), None);
        let files = vec![PathBuf::from("a.mp4"), PathBuf::from("a.mp4.orjournal")];
        bin.recycle(&files).unwrap();
        assert_eq!(bin.recycle(&[]), Err(RecycleError::Gone));
        bin.set(Err(RecycleError::Refused));
        assert_eq!(bin.recycle(&files), Err(RecycleError::Refused));
        assert_eq!(bin.recycled(), vec![files.clone()]);

        let none = InMemoryRecycleBin::unsupported("Linux");
        assert_eq!(none.unsupported_on(), Some("Linux"));
        let refused = none.recycle(&files).unwrap_err();
        assert_eq!(refused, RecycleError::Unsupported { system: "Linux" });
        assert_eq!(
            refused.to_string(),
            "Moving files to the trash is not available on Linux yet."
        );
        assert_eq!(none.recycled(), Vec::<Vec<PathBuf>>::new());
    }
}
