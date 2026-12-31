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
use openrecord_storage::{
    FsEmergencyReserve, FsVolumeSpace, JsonSourceRecordings, SOURCE_RECORDINGS_FILE,
};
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
            disk: (Arc::new(FsVolumeSpace), Arc::new(FsEmergencyReserve)),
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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use openrecord_application::in_memory::UnavailableLive;
    use openrecord_application::ports::keep_awake::AwakeReason;
    use openrecord_application::ports::live::LiveStatus;
    use openrecord_application::ports::recorder::{RecordedFile, RecorderError, RecorderStatus};
    use openrecord_application::ports::source_recordings::SourceRecording;
    use openrecord_application::services::source_recordings::CaptureRates;
    use openrecord_application::stand_ins::InMemoryKeepAwake;
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source_recording::SourceTarget;

    use super::*;
    use crate::recording::{follow_conditions_awake, recording_runs};

    /// A Record control that writes nothing.
    #[derive(Default)]
    struct Control(AtomicBool);

    impl Recorder for Control {
        fn status(&self) -> RecorderStatus {
            if self.0.load(Ordering::SeqCst) {
                RecorderStatus::Recording {
                    path: PathBuf::from("a.mp4"),
                    recorded: Duration::ZERO,
                    note: None,
                    paused: false,
                }
            } else {
                RecorderStatus::Ready {
                    setup: String::new(),
                    last: None,
                    problem: None,
                }
            }
        }

        fn start(&self) -> Result<PathBuf, RecorderError> {
            self.0.store(true, Ordering::SeqCst);
            Ok(PathBuf::from("a.mp4"))
        }

        fn stop(&self) -> Result<RecordedFile, RecorderError> {
            self.0.store(false, Ordering::SeqCst);
            Err(RecorderError::NotRecording)
        }
    }

    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The watch as the app wires it: a recording of a source keeps the
    /// system awake, and a rule on the recording hears of the main one alone.
    #[test]
    fn a_rule_on_the_recording_means_the_main_one_and_the_system_stays_awake_for_all() {
        let main = Arc::new(Control::default());
        let sources = SourceRecordings::new(
            Arc::new(InMemorySourceRecordings::default()),
            Arc::new(|_: &SourceRecording| Arc::new(Control::default()) as _),
            CaptureRates::default(),
        );
        let target = SourceTarget::Source(SourceId::from_raw(1));
        let camera = sources
            .add(|id| SourceRecording::new(id, "Camera", target, None))
            .unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&heard);
        let told: OutputsTold = Box::new(move |recorder: &RecorderStatus, _: &LiveStatus| {
            keep.lock().unwrap().push(recording_runs(recorder));
        });
        let awake = Arc::new(InMemoryKeepAwake::default());
        let watch = follow_conditions_awake(
            sources.counted_in(Arc::clone(&main) as _),
            Arc::new(UnavailableLive::new("Not here.")),
            Box::new(|| None),
            (None, Some(told_of_main(told, Arc::clone(&main) as _))),
            Arc::clone(&awake) as _,
            Duration::from_millis(1),
        );
        let arm = watch.arm();
        sources.when_started(move || arm.wake());

        sources.start(camera).unwrap();
        wait_for("the system is kept awake", || {
            awake.held(AwakeReason::Recording) == 1
        });
        wait_for("a few reads", || heard.lock().unwrap().len() > 5);
        assert!(
            heard.lock().unwrap().iter().all(|records| !records),
            "a rule saw the recording of a source"
        );

        main.start().unwrap();
        wait_for("the main one is told", || {
            heard.lock().unwrap().last() == Some(&true)
        });
        let _ = main.stop();
        wait_for("its end is told while the other goes on", || {
            heard.lock().unwrap().last() == Some(&false)
        });
        assert_eq!(awake.held(AwakeReason::Recording), 1);
        let _ = sources.stop(camera);
        wait_for("the system may sleep", || {
            awake.held(AwakeReason::Recording) == 0
        });
    }
}
