//! The files after the first of a split recording, named after the first
//! (ADR-0176): `<first stem> part 002.<extension>`, then ` (2)` … when a
//! name is taken. The composition root says how a file and its journal
//! are made; this only picks the names and never overwrites a file.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use openrecord_domain::naming::{part_file_name, PART_ATTEMPTS};

use super::{lock, NextRecordingFile};
use crate::ports::recorder::BeforePart;
use crate::services::recording::RecordingOutput;

/// Opens each later part of a split recording next to its first file.
///
/// `create` makes the file at the path it is given, with its journal, and
/// fails with [`io::ErrorKind::AlreadyExists`] when that name is taken
/// (the file or its journal exists): the next name is tried then, up to
/// [`PART_ATTEMPTS`] names per part. Any other error is returned as is,
/// and the split recording tries the same part again at its next
/// keyframe. A [`BeforePart`] given with [`Self::before_each`] is told of
/// each name before `create` is asked to make it.
pub struct PartFiles<C> {
    directory: PathBuf,
    stem: String,
    extension: String,
    create: C,
    /// Told of each name before it is tried.
    before: Option<BeforePart>,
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
            before: None,
            made: Arc::default(),
        }
    }

    /// Tell `before` of each name before it is tried: the recovery scan
    /// then leaves the part alone while it is written.
    #[must_use]
    pub fn before_each(mut self, before: Option<BeforePart>) -> Self {
        self.before = before;
        self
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
            if let Some(before) = &self.before {
                before(&path);
            }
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn output() -> RecordingOutput {
        RecordingOutput {
            sink: Box::new(Vec::<u8>::new()),
            journal: None,
        }
    }

    #[test]
    fn a_taken_name_moves_on_and_every_name_tried_is_told_first() {
        let folder = Path::new("videos");
        let taken: HashSet<PathBuf> = [folder.join("Take 001 part 002.mp4")].into();
        let tried = Arc::new(Mutex::new(Vec::new()));
        let told = Arc::new(Mutex::new(Vec::new()));
        let mut parts = {
            let (tried, told, telling) = (Arc::clone(&tried), Arc::clone(&told), Arc::clone(&told));
            PartFiles::new(&folder.join("Take 001.mp4"), move |path: &Path| {
                // Told before it is tried.
                assert_eq!(lock(&told).last().map(PathBuf::as_path), Some(path));
                lock(&tried).push(path.to_owned());
                if taken.contains(path) {
                    Err(io::ErrorKind::AlreadyExists.into())
                } else {
                    Ok(output())
                }
            })
            .before_each(Some(Arc::new(move |path: &Path| {
                lock(&telling).push(path.to_owned());
            })))
        };
        let made = parts.made();
        assert!(parts.open(2).is_ok());
        assert!(parts.open(3).is_ok());
        let names = |paths: &[PathBuf]| -> Vec<String> {
            paths
                .iter()
                .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            names(&lock(&tried)),
            [
                "Take 001 part 002.mp4",
                "Take 001 part 002 (2).mp4",
                "Take 001 part 003.mp4"
            ]
        );
        assert_eq!(*lock(&tried), *lock(&told));
        assert_eq!(
            names(&lock(&made)),
            ["Take 001 part 002 (2).mp4", "Take 001 part 003.mp4"]
        );
        assert!(lock(&made).iter().all(|path| path.starts_with(folder)));
    }

    #[test]
    fn a_part_with_no_free_name_or_a_failed_create_is_an_error() {
        let mut full = PartFiles::new(Path::new("Take.mkv"), |_: &Path| {
            Err(io::ErrorKind::AlreadyExists.into())
        });
        let error = full.open(2).expect_err("every name is taken");
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(lock(&full.made()).is_empty());

        let mut attempts = 0;
        let mut denied = PartFiles::new(Path::new("Take.mkv"), move |_: &Path| {
            attempts += 1;
            assert_eq!(attempts, 1, "another error is not retried");
            Err(io::ErrorKind::PermissionDenied.into())
        });
        let error = denied.open(2).expect_err("denied");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }
}
