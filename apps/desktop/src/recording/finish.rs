//! What is left to do when a recording stops: a launcher wrapper that
//! finishes classic MP4 and MOV recordings in place (ADR-0264), written as
//! fragmented MP4 under a journal naming the classic container, then removes
//! the recovery journal of every recording that ended well (ADR-0423).
//!
//! A journal goes only when it holds its durable final record and its
//! recording was finished as chosen: one that did not stop cleanly, or whose
//! finish failed, keeps it for the recovery scanner.
//!
//! One that stays fragmented MP4 gets its length written in its header at
//! the same moment (ADR-0433), without which Windows' player shows it as a
//! live video.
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
use openrecord_muxing::{finish_in_place, write_length_in_place, ClassicFlavor, Finished};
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

/// Remove the journal next to `media`, whose recording ended well. One that
/// cannot be removed is left, and says the recording is whole.
pub(super) fn remove_journal(media: &Path) {
    match std::fs::remove_file(journal_path_for(media)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            warn!(kind = ?error.kind(), "the journal of a finished recording was not removed");
        }
        _ => {}
    }
}

/// What a clean stop does to a recording's file.
#[derive(Debug, Clone, Copy)]
pub(super) enum Ending {
    /// Finish it as a classic file (ADR-0264).
    Classic(ClassicFlavor),
    /// Write its length in its header: it stays fragmented (ADR-0433).
    Length,
}

impl Ending {
    /// What a recording in `container` gets; `None` for Matroska and
    /// WebM, whose writer writes the length itself.
    pub(super) fn of(container: RecordingContainer) -> Option<Self> {
        match container {
            RecordingContainer::FragmentedMp4 => Some(Self::Length),
            other => flavor(other).map(Self::Classic),
        }
    }

    /// Do it to the file at `path`; whether the file is now as chosen. A
    /// failure is logged, and the file stays readable as it was written: one
    /// without its length is whole, and its journal could not add it.
    pub(super) fn apply(self, path: &Path) -> bool {
        match self {
            Self::Classic(flavor) => finish(path, flavor).is_some(),
            Self::Length => {
                if let Err(error) = write_length_in_place(path) {
                    warn!(%error, "the length of the recording could not be written in its file");
                }
                true
            }
        }
    }
}

/// A launcher whose classic MP4 and MOV recordings are finished in place
/// at their clean stop, whose fragmented ones get their length, and whose
/// recordings leave no journal after it.
pub struct FinishingLauncher {
    inner: Arc<dyn RecordingLauncher>,
}

impl std::fmt::Debug for FinishingLauncher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinishingLauncher").finish_non_exhaustive()
    }
}

impl FinishingLauncher {
    /// The recordings of `inner`, finished at their stop.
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
        Box::new(Finishing {
            inner: run,
            ending: Ending::of(container),
            journaled: journal_container(container.journaled()),
            first: path.to_owned(),
            parts,
        })
    }
}

impl RecordingLauncher for FinishingLauncher {
    fn setup(&self) -> Result<String, String> {
        self.inner.setup()
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        let run = self.inner.launch(path)?;
        let container = RecordingContainer::FragmentedMp4;
        Ok(Self::wrap(path, container, Parts::default(), run))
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
        let split = listing(split, &parts);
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
        let split = split.map(|split| listing(split, &parts));
        let run = self.inner.launch_selected(path, container, split, choice)?;
        Ok(Self::wrap(path, container, parts, run))
    }
}

/// A recording finished at its clean stop.
struct Finishing {
    inner: Box<dyn LaunchedRecording>,
    /// What its files get at the stop; `None` when they are as chosen
    /// already.
    ending: Option<Ending>,
    /// What its journals name.
    journaled: &'static str,
    first: PathBuf,
    parts: Parts,
}

/// Whether the journal next to `part` names `journaled` and holds its
/// durable final record: a part of this recording, or one of another
/// recording meant to be finished the same way, never someone else's file.
fn ended_well(part: &Path, journaled: &str) -> bool {
    std::fs::read(journal_path_for(part))
        .ok()
        .and_then(|data| read_journal(&data).ok())
        .is_some_and(|state| {
            state.header.container == journaled
                && state.finalized.is_some_and(|finalized| finalized.durable)
        })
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
            ending,
            journaled,
            first,
            parts,
        } = *self;
        let mut file = inner.stop()?;
        if !file.complete {
            info!("the recording did not finish cleanly: it is left to the recovery");
            return Ok(file);
        }
        let began = std::time::Instant::now();
        let parts = std::mem::take(&mut *parts.lock().unwrap_or_else(PoisonError::into_inner));
        let mut finished = 0;
        for media in std::iter::once(&first).chain(&parts) {
            let ended_well = ended_well(media, journaled);
            // The first file is this recording's whatever its journal says.
            if !ended_well && *media != first {
                continue;
            }
            if let Some(ending) = ending {
                if !ending.apply(media) {
                    continue;
                }
                if *media == first {
                    let len = std::fs::metadata(media).map_or(0, |meta| meta.len());
                    file.bytes = file.bytes.max(len);
                }
            }
            finished += 1;
            if ended_well {
                remove_journal(media);
            }
        }
        info!(
            files = finished,
            took_ms = began.elapsed().as_secs_f64() * 1000.0,
            "the recording was finished"
        );
        Ok(file)
    }
}

#[cfg(test)]
#[path = "finish_tests.rs"]
pub(super) mod tests;
