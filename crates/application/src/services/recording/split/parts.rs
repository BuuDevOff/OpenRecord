//! The files after the first of a split recording, named after the first
//! (ADR-0176): `<first stem> part 002.<extension>`, then ` (2)` … when a
//! name is taken. The composition root says how a file and its journal
//! are made; this only picks the names and never overwrites a file.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use openrecord_domain::naming::{part_file_name, PART_ATTEMPTS};

use super::{lock, NextRecordingFile};
use crate::services::recording::RecordingOutput;

/// Opens each later part of a split recording next to its first file.
///
/// `create` makes the file at the path it is given, with its journal, and
/// fails with [`io::ErrorKind::AlreadyExists`] when that name is taken
/// (the file or its journal exists): the next name is tried then, up to
/// [`PART_ATTEMPTS`] names per part. Any other error is returned as is,
/// and the split recording tries the same part again at its next
/// keyframe.
pub struct PartFiles<C> {
    directory: PathBuf,
    stem: String,
    extension: String,
    create: C,
    /// Every part made, in order.
    made: Arc<Mutex<Vec<PathBuf>>>,
}

impl<C> std::fmt::Debug for PartFiles<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // No path: they hold the user's folder.
        f.debug_struct("PartFiles")
            .field("made", &lock(&self.made).len())
            .finish_non_exhaustive()
    }
}

impl<C> PartFiles<C>
where
    C: FnMut(&Path) -> io::Result<RecordingOutput> + Send,
{
    /// The parts of the recording whose first file is `first`, made by
    /// `create`.
    pub fn new(first: &Path, create: C) -> Self {
        Self {
            directory: first.parent().map_or_else(PathBuf::new, Path::to_owned),
            stem: first
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned()),
            extension: first.extension().map_or_else(String::new, |extension| {
                extension.to_string_lossy().into_owned()
            }),
            create,
            made: Arc::default(),
        }
    }

    /// The paths of the parts made so far, in order, the first file aside;
    /// readable while the recording runs and after it stopped.
    #[must_use]
    pub fn made(&self) -> Arc<Mutex<Vec<PathBuf>>> {
        Arc::clone(&self.made)
    }

    /// The path of part `number`, the `attempt`-th name tried.
    fn path(&self, number: u32, attempt: u32) -> PathBuf {
        self.directory
            .join(part_file_name(&self.stem, number, attempt, &self.extension))
    }
}

impl<C> NextRecordingFile for PartFiles<C>
where
    C: FnMut(&Path) -> io::Result<RecordingOutput> + Send,
{
    fn open(&mut self, number: u32) -> io::Result<RecordingOutput> {
        for attempt in 1..=PART_ATTEMPTS {
            let path = self.path(number, attempt);
            match (self.create)(&path) {
                Ok(output) => {
                    lock(&self.made).push(path);
                    return Ok(output);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "every name of this part is taken",
        ))
    }
}
