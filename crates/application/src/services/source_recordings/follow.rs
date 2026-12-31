//! The recordings of sources beside the main recording: those that start and
//! stop with it, and what is told of both together.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::SourceRecordings;
use crate::ports::recorder::{RecordedFile, Recorder, RecorderError, RecorderStatus};

impl SourceRecordings {
    /// `main`, the main recording, starting with it those set up to follow
    /// it. They stop once it records no more, whatever stopped it.
    #[must_use]
    pub fn followed(self: &Arc<Self>, main: Arc<dyn Recorder>) -> Arc<dyn Recorder> {
        let _ = self.main.set(Arc::clone(&main));
        Arc::new(Followed {
            main,
            sources: Arc::clone(self),
        })
    }

    /// `main` as whoever waits for every recording to end sees it: recording
    /// while one of a source does.
    #[must_use]
    pub fn counted_in(self: &Arc<Self>, main: Arc<dyn Recorder>) -> Arc<dyn Recorder> {
        Arc::new(CountedIn {
            main,
            sources: Arc::clone(self),
        })
    }

    /// Whether the main recording records nothing.
    pub(super) fn main_ended(&self) -> bool {
        self.main
            .get()
            .is_none_or(|main| !matches!(main.status(), RecorderStatus::Recording { .. }))
    }

    fn main_started(self: &Arc<Self>) {
        for recording in self.recordings() {
            if recording.with_main && !self.is_running(recording.id) {
                self.start_apart(recording.id, true);
            }
        }
    }
}

/// The main recording, which others follow.
struct Followed {
    main: Arc<dyn Recorder>,
    sources: Arc<SourceRecordings>,
}

impl Recorder for Followed {
    fn status(&self) -> RecorderStatus {
        self.main.status()
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        let started = self.main.start()?;
        self.sources.main_started();
        Ok(started)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.main.stop()
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.main.pause()
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.main.resume()
    }
}

/// The main recording, read as running while one of a source is.
struct CountedIn {
    main: Arc<dyn Recorder>,
    sources: Arc<SourceRecordings>,
}

impl Recorder for CountedIn {
    fn status(&self) -> RecorderStatus {
        let main = self.main.status();
        match main {
            RecorderStatus::Recording { .. } | RecorderStatus::Stopping { .. } => main,
            _ if self.sources.any_runs() => RecorderStatus::Recording {
                path: PathBuf::new(),
                recorded: Duration::ZERO,
                note: None,
                paused: false,
            },
            _ => main,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.main.start()
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        self.main.stop()
    }

    fn pause(&self) -> Result<(), RecorderError> {
        self.main.pause()
    }

    fn resume(&self) -> Result<(), RecorderError> {
        self.main.resume()
    }
}
