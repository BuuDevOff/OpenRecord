//! A clip book and a front program held in memory.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::errors::ApplicationError;
use crate::ports::clip_book::{
    ClipBook, ClipFile, ClipFiles, ClipNotes, KnownClip, KnownProgram, SavedClip,
};
use crate::ports::front_program::{FrontProgram, FrontPrograms};

/// Remembers clips and programs until it is dropped.
#[derive(Debug, Default)]
pub struct InMemoryClipBook(Mutex<ClipNotes>);

impl InMemoryClipBook {
    fn lock(&self) -> MutexGuard<'_, ClipNotes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ClipBook for InMemoryClipBook {
    fn programs(&self) -> Vec<KnownProgram> {
        self.lock().programs.clone()
    }

    fn remember(&self, program: KnownProgram) -> Result<(), ApplicationError> {
        self.lock().remember(program);
        Ok(())
    }

    fn forget_program(&self, program: &str) -> Result<(), ApplicationError> {
        self.lock().forget_program(program);
        Ok(())
    }

    fn clips(&self) -> Vec<KnownClip> {
        self.lock().clips.clone()
    }

    fn saved(&self, path: &Path, clip: SavedClip) -> Result<(), ApplicationError> {
        self.lock().saved(path, clip);
        Ok(())
    }

    fn set_favourite(&self, path: &Path, favourite: bool) -> Result<(), ApplicationError> {
        self.lock().set_favourite(path, favourite);
        Ok(())
    }

    fn forget_clips(&self, paths: &[PathBuf]) -> Result<(), ApplicationError> {
        self.lock().forget_clips(paths);
        Ok(())
    }

    fn warned_limit(&self) -> Option<u32> {
        self.lock().warned_limit
    }

    fn set_warned_limit(&self, gib: Option<u32>) -> Result<(), ApplicationError> {
        self.lock().warned_limit = gib;
        Ok(())
    }
}

/// Files that are there with the lengths a test says.
#[derive(Debug, Default)]
pub struct InMemoryClipFiles(Mutex<Vec<(PathBuf, ClipFile)>>);

impl InMemoryClipFiles {
    /// Answer `file` for `path` from now on.
    pub fn put(&self, path: &Path, file: ClipFile) {
        let mut files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        files.retain(|(known, _)| known != path);
        files.push((path.to_path_buf(), file));
    }
}

impl ClipFiles for InMemoryClipFiles {
    fn look(&self, path: &Path) -> ClipFile {
        let files = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        files
            .iter()
            .find(|(known, _)| known == path)
            .map_or(ClipFile::Gone, |(_, file)| *file)
    }
}

/// The program a test puts in front.
#[derive(Debug, Default)]
pub struct InMemoryFrontPrograms(Mutex<(Option<FrontProgram>, Option<FrontProgram>)>);

impl InMemoryFrontPrograms {
    fn lock(&self) -> MutexGuard<'_, (Option<FrontProgram>, Option<FrontProgram>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Open `program` in front, in full screen.
    pub fn show(&self, program: &str) {
        let shown = FrontProgram {
            program: program.to_owned(),
            window: (1, 1),
        };
        *self.lock() = (Some(shown.clone()), Some(shown));
    }

    /// Put the desktop in front; the program stays open.
    pub fn leave(&self) {
        self.lock().0 = None;
    }

    /// Close the program.
    pub fn close(&self) {
        *self.lock() = (None, None);
    }
}

impl FrontPrograms for InMemoryFrontPrograms {
    fn front(&self) -> Option<FrontProgram> {
        self.lock().0.clone()
    }

    fn is_open(&self, program: &FrontProgram) -> bool {
        self.lock().1.as_ref() == Some(program)
    }
}
