//! The recordings of sources in the app (ADR-0465): where they are kept,
//! what they are recorded with, and who is told of them.
//!
//! They are kept in [`SOURCE_RECORDINGS_FILE`] beside the preferences, or for
//! this run only where the preferences are. The routes of the sound that hold
//! while recording, the system kept awake and the icon of the notification
//! area count them as recordings. The exit stops them with the main one, and
//! waits for their files.

use std::sync::Arc;

use openrecord_application::ports::source_recordings::{
    InMemorySourceRecordings, SourceRecordingStore,
};
use openrecord_application::services::recordings_folder::{MediaKind, RecordingsFolderService};
use openrecord_application::services::source_recordings::SourceRecordings;
use openrecord_storage::{JsonSourceRecordings, SOURCE_RECORDINGS_FILE};
use openrecord_ui::{NotificationInbox, Persistence, UiServices};
use tracing::warn;

use crate::recording::sources::{source_recordings, SourceParts};
use crate::recording::{ConditionWatch, Program};
use crate::recovery::OutputsInUse;
use crate::{lifecycle, notices, studio_wiring};

/// The recordings of sources beside `program`, handed to
/// `services`, in the recordings folder of
/// `recordings` unless they have one of their own, their files listed in
/// `outputs` while they are written. One that ends without the user is said
/// in `inbox`. Nothing is probed or opened here.
pub fn compose(
    services: &mut UiServices,
    program: &Program,
    recordings: &Arc<RecordingsFolderService>,
    outputs: &Arc<OutputsInUse>,
    inbox: &Arc<NotificationInbox>,
) -> Arc<SourceRecordings> {
    let sources = source_recordings(
        program,
        SourceParts {
            store: store(services.preferences_persistence),
            folder: recordings.kept_in(MediaKind::Recording),
            preferences: Arc::clone(&services.preferences),
            in_use: Arc::clone(outputs),
            scene: studio_wiring::scene_on_air(services),
            stops: notices::stop_notices(inbox),
        },
    );
    services.source_recordings = Some(Arc::clone(&sources));
    sources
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

/// Tell `conditions` when one of `sources` starts, and stop them at the exit
/// of `run`, after the main recording.
pub fn follow(sources: &Arc<SourceRecordings>, conditions: &ConditionWatch, run: &lifecycle::Run) {
    let arm = conditions.arm();
    sources.when_started(move || arm.wake());
    run.finish_at_exit("source recordings", StoppedAtExit(Arc::clone(sources)));
}
