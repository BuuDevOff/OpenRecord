//! Recordings chosen as classic MP4 or MOV (ADR-0264): a launcher wrapper
//! whose recordings, written as fragmented MP4 under a journal naming the
//! classic container, are finished in place when they stop cleanly.
//!
//! The finish runs in the Stop, before it returns, so the file the user
//! is shown is the classic one: it reads the fragments' headers, appends
//! the classic `moov` and writes one header over the old one, without
//! moving a sample (`openrecord_muxing::finish_in_place`). A recording that
//! did not stop cleanly is left to the recovery scanner, as the fragmented
//! MP4 it is. A finish that fails leaves the recording fragmented, which
//! players read too, and is logged.
//!
//! A split recording (ADR-0176) finishes every part: the wrapper chains
//! its own hook before the split's to learn each part's name, and finishes
//! a part only when the journal next to it names the same classic
//! container and holds its final record, since a name tried and found
//! taken is told too. Logs never carry a path.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingChoice, RecordingContainer,
    RecordingLauncher, SplitRequest,
};
use openrecord_muxing::{finish_in_place, ClassicFlavor, Finished};
use openrecord_recovery::{journal_container, journal_path_for, read_journal};
use tracing::{info, warn};

/// The flavor `container` is finished in, when it is finished in place.
pub(super) fn flavor(container: RecordingContainer) -> Option<ClassicFlavor> {
    match container {
        RecordingContainer::ClassicMp4 => Some(ClassicFlavor::Mp4),
        RecordingContainer::Mov => Some(ClassicFlavor::QuickTime),
        RecordingContainer::FragmentedMp4
        | RecordingContainer::Matroska
        | RecordingContainer::WebM => None,
    }
}

/// Finish the file at `path` as `flavor`; `None`, logged, when it cannot
/// be: the file stays as it was written.
pub(super) fn finish(path: &Path, flavor: ClassicFlavor) -> Option<Finished> {
    match finish_in_place(path, flavor) {
        Ok(done) => Some(done),
        Err(error) => {
            warn!(%error, "the file stays fragmented MP4: it could not be finished");
            None
        }
    }
}

/// A launcher whose classic MP4 and MOV recordings are finished in place
/// at their clean stop.
pub struct FinishingLauncher {
    inner: Arc<dyn RecordingLauncher>,
}

impl std::fmt::Debug for FinishingLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinishingLauncher").finish_non_exhaustive()
    }
}

impl FinishingLauncher {
    /// The recordings of `inner`, finished in place when they are classic.
    #[must_use]
    pub fn new(inner: Arc<dyn RecordingLauncher>) -> Self {
        Self { inner }
    }
}

/// The parts of a split recording, as its hook told them.
type Parts = Arc<Mutex<Vec<PathBuf>>>;

/// `split` with a hook that lists each part in `parts` before telling the
/// split's own.
fn listing(split: SplitRequest, parts: &Parts) -> SplitRequest {
    let SplitRequest {
        limits,
        before_part,
    } = split;
    let parts = Arc::clone(parts);
    SplitRequest {
        limits,
        before_part: Some(Arc::new(move |part: &Path| {
            parts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(part.to_owned());
            if let Some(before) = &before_part {
                before(part);
            }
        })),
    }
}

impl FinishingLauncher {
    fn wrap(
        path: &Path,
        container: RecordingContainer,
        parts: Parts,
        run: Box<dyn LaunchedRecording>,
    ) -> Box<dyn LaunchedRecording> {
        match flavor(container) {
            None => run,
            Some(flavor) => Box::new(Finishing {
                inner: run,
                flavor,
                journaled: journal_container(container.journaled()),
                first: path.to_owned(),
                parts,
            }),
        }
    }
}

impl RecordingLauncher for FinishingLauncher {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.inner.launch(path)
    }

    fn launch_in(
        &self,
        path: &Path,
        container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let run = self.inner.launch_in(path, container)?;
        Ok(Self::wrap(path, container, Parts::default(), run))
    }

    fn splits(&self) -> bool {
        self.inner.splits()
    }

    fn launch_split(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: SplitRequest,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let parts = Parts::default();
        let split = match flavor(container) {
            Some(_) => listing(split, &parts),
            None => split,
        };
        let run = self.inner.launch_split(path, container, split)?;
        Ok(Self::wrap(path, container, parts, run))
    }

    fn launch_selected(
        &self,
        path: &Path,
        container: RecordingContainer,
        split: Option<SplitRequest>,
        choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let parts = Parts::default();
        let split = match flavor(container) {
            Some(_) => split.map(|split| listing(split, &parts)),
            None => split,
        };
        let run = self.inner.launch_selected(path, container, split, choice)?;
        Ok(Self::wrap(path, container, parts, run))
    }
}

/// A recording finished in place at its clean stop.
struct Finishing {
    inner: Box<dyn LaunchedRecording>,
    flavor: ClassicFlavor,
    /// What its journals name.
    journaled: &'static str,
    first: PathBuf,
    parts: Parts,
}

/// Whether the journal next to `part` names `journaled` and holds its
/// final record: a part of this recording, or one of another recording
/// meant to be finished the same way, never someone else's file.
fn finished_part(part: &Path, journaled: &str) -> bool {
    std::fs::read(journal_path_for(part))
        .ok()
        .and_then(|data| read_journal(&data).ok())
        .is_some_and(|state| state.header.container == journaled && state.finalized.is_some())
}

impl LaunchedRecording for Finishing {
    fn recorded(&self) -> Duration {
        self.inner.recorded()
    }

    fn note(&self) -> Option<String> {
        self.inner.note()
    }

    fn is_paused(&self) -> bool {
        self.inner.is_paused()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.inner.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.inner.resume()
    }

    fn ended(&self) -> Option<String> {
        self.inner.ended()
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        let Self {
            inner,
            flavor,
            journaled,
            first,
            parts,
        } = *self;
        let mut file = inner.stop()?;
        if !file.complete {
            info!("the recording did not finish cleanly: it is left to the recovery");
            return Ok(file);
        }
        let mut finished = 0;
        if let Some(done) = finish(&first, flavor) {
            file.bytes = file.bytes.max(done.len);
            finished += 1;
        }
        let parts = std::mem::take(&mut *parts.lock().unwrap_or_else(PoisonError::into_inner));
        for part in parts.iter().filter(|part| finished_part(part, journaled)) {
            if finish(part, flavor).is_some() {
                finished += 1;
            }
        }
        info!(files = finished, "the recording was finished in place");
        Ok(file)
    }
}

#[cfg(test)]
#[path = "finish_tests.rs"]
mod tests;
