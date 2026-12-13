//! Free space set by the test.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::ports::volume_space::{VolumeSpace, VolumeSpaceError, VolumeSpaceProbe};

/// Answers every read with what the test set, and remembers the folders
/// it was asked about.
#[derive(Debug)]
pub struct InMemoryVolumeSpace {
    answer: Mutex<Result<VolumeSpace, VolumeSpaceError>>,
    asked: Mutex<Vec<PathBuf>>,
}

impl InMemoryVolumeSpace {
    /// A probe that answers `answer` until [`InMemoryVolumeSpace::set`].
    #[must_use]
    pub fn new(answer: Result<VolumeSpace, VolumeSpaceError>) -> Self {
        Self {
            answer: Mutex::new(answer),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// Answer `answer` from now on.
    pub fn set(&self, answer: Result<VolumeSpace, VolumeSpaceError>) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    /// Every folder asked about, oldest first.
    #[must_use]
    pub fn asked(&self) -> Vec<PathBuf> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl VolumeSpaceProbe for InMemoryVolumeSpace {
    fn space(&self, folder: &Path) -> Result<VolumeSpace, VolumeSpaceError> {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(folder.to_path_buf());
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
