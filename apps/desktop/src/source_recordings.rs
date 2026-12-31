//! The recordings of sources in the app (ADR-0465): where they are kept,
//! what they are recorded with, and who is told of them.
//!
//! They are kept in [`SOURCE_RECORDINGS_FILE`] beside the preferences, or for
//! this run only where the preferences are. The routes of the sound that hold
//! while recording, the system kept awake and the icon of the notification
//! area count them as recordings. The exit stops them with the main one, and
//! waits for their files.

use std::sync::Arc;

use openrecord_application::ports::recorder::Recorder;
use openrecord_application::ports::source_recordings::{
    InMemorySourceRecordings, SourceRecordingStore,
};
use openrecord_application::services::recordings_folder::{MediaKind, RecordingsFolderService};
use openrecord_application::services::source_recordings::SourceRecordings;
use openrecord_storage::{JsonSourceRecordings, SOURCE_RECORDINGS_FILE};
use openrecord_ui::{Persistence, UiServices};
use tracing::warn;

use crate::recording::sources::{source_recordings, SourceParts};
use crate::recording::{OutputsTold, Program};
use crate::recovery::OutputsInUse;
use crate::{lifecycle, notices, studio_wiring};

/// The recordings of sources beside `program`, handed to
/// `services`, in the recordings folder of
/// `recordings` unless they have one of their own, their files listed in
/// `outputs` while they are written. One that ends without the user is said
/// in the notifications, and the exit of `run` stops them after the main
/// recording. Nothing is probed or opened here.
pub fn compose(
    services: &mut UiServices,
    program: &Program,
    recordings: &Arc<RecordingsFolderService>,
    outputs: &Arc<OutputsInUse>,
    run: &lifecycle::Run,
) -> Arc<SourceRecordings> {
    let stops = notices::stop_notices(&notices::hand_inbox(services));
    let sources = source_recordings(
        program,
        SourceParts {
            store: store(services.preferences_persistence),
            folder: recordings.kept_in(MediaKind::Recording),
            preferences: Arc::clone(&services.preferences),
            in_use: Arc::clone(outputs),
            scene: studio_wiring::scene_on_air(services),
            stops,
        },
    );
    run.finish_at_exit("source recordings", StoppedAtExit(Arc::clone(&sources)));
    services.source_recordings = Some(Arc::clone(&sources));
    sources
}

/// `told`, given the state of `main` alone: a rule on the recording means the
/// main one, though the watch that tells it follows those of sources too.
pub fn told_of_main(mut told: OutputsTold, main: Arc<dyn Recorder>) -> OutputsTold {
    Box::new(move |_, live| told(&main.status(), live))
}

/// Where they are kept, as the preferences are.
fn store(kept: Persistence) -> Arc<dyn SourceRecordingStore> {
    let dir = (kept == Persistence::Saved)
        .then(openrecord_storage::config_dir)
        .flatten();
    let Some(dir) = dir else {
        return Arc::new(InMemorySourceRecordings::default());
    };
    match JsonSourceRecordings::open(dir.join(SOURCE_RECORDINGS_FILE)) {
        Ok(opened) => {
            if let Some(reason) = opened.unread {
                warn!(%reason, "the saved recordings of sources were not read");
            }
            Arc::new(opened.store)
        }
        Err(error) => {
            warn!(kind = ?error.kind(), "the recordings of sources are kept for this run only");
            Arc::new(InMemorySourceRecordings::default())
        }
    }
}

/// Stops the recordings of sources when dropped, and waits for their files.
struct StoppedAtExit(Arc<SourceRecordings>);

impl Drop for StoppedAtExit {
    fn drop(&mut self) {
        self.0.end(crate::EXIT_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use openrecord_application::in_memory::UnavailableRecorder;
    use openrecord_application::ports::live::LiveStatus;
    use openrecord_application::ports::recorder::RecorderStatus;

    use super::*;

    #[test]
    fn a_rule_on_the_recording_does_not_see_one_of_a_source() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&seen);
        let told: OutputsTold = Box::new(move |recorder: &RecorderStatus, _: &LiveStatus| {
            keep.lock().unwrap().push(recorder.clone());
        });
        let main = Arc::new(UnavailableRecorder::new("Not here."));
        let idle = main.status();
        let source = RecorderStatus::Recording {
            path: PathBuf::new(),
            recorded: Duration::ZERO,
            note: None,
            paused: false,
        };
        told_of_main(told, main)(&source, &LiveStatus::Stopping);
        assert_eq!(*seen.lock().unwrap(), [idle]);
    }
}
