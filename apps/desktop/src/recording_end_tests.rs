//! A recording that ends on its own reaches the window's notifications,
//! once, with why, through the Record control the app builds. The only
//! reader of the recorder's status is the watch the app runs while it
//! records, as when the window is minimised or behind a game: nothing
//! here asks the status.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedCanvases, RecordedFile, RecordedTracks,
    RecordingChoice, RecordingContainer, RecordingSelection, SplitRequest,
};
use openrecord_application::services::program_output::RecordingEnd;
use openrecord_application::stand_ins::InMemoryKeepAwake;
use openrecord_domain::canvas::CanvasSet;
use openrecord_ui::NotificationInbox;

use super::*;

/// What the recordings of [`Ending`] share: why they ended, when they
/// did, and how many were stopped.
#[derive(Default)]
struct Shared {
    ended: Mutex<Option<RecordingEnd>>,
    stopped: AtomicUsize,
}

/// A launcher whose recordings write nothing and end when told.
#[derive(Default)]
struct Ending(Arc<Shared>);

struct Run(std::path::PathBuf, Arc<Shared>);

impl LaunchedRecording for Run {
    fn recorded(&self) -> Duration {
        Duration::from_secs(3)
    }

    fn ended(&self) -> Option<String> {
        self.1
            .ended
            .lock()
            .unwrap()
            .map(|end| end.sentence().to_owned())
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.1.stopped.fetch_add(1, Ordering::SeqCst);
        Ok(RecordedFile {
            path: self.0,
            recorded: Duration::from_secs(3),
            bytes: 4096,
            frames: 90,
            dropped: 0,
            complete: false,
        })
    }
}

impl RecordingLauncher for Ending {
    fn setup(&self) -> Result<String, String> {
        Ok("Primary display".to_owned())
    }

    fn launch(&self, path: &Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        Ok(Box::new(Run(path.to_owned(), Arc::clone(&self.0))))
    }

    fn launch_selected(
        &self,
        path: &Path,
        _container: RecordingContainer,
        _split: Option<SplitRequest>,
        _choice: &RecordingChoice,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch(path)
    }
}

/// The Record control of the app over [`Ending`], armed as the app arms
/// it, and the inbox its notices go to.
struct Rig {
    recorder: recording::ArmedRecorder,
    shared: Arc<Shared>,
    inbox: Arc<NotificationInbox>,
    _watch: recording::ConditionWatch,
    _scratch: Scratch,
}

impl Rig {
    fn new(name: &str, canvases: RecordedCanvases) -> Self {
        let scratch = Scratch::new(name);
        let (preferences, recordings) = recordings_in(&scratch.0);
        preferences
            .save_canvas_set(Some(&CanvasSet::standard()))
            .unwrap();
        preferences
            .save_recording_selection(Some(&RecordingSelection {
                canvases,
                tracks: RecordedTracks::All,
            }))
            .unwrap();
        let mut services = UiServices::in_memory();
        let inbox = notices::hand_inbox(&mut services);
        let launcher = Ending::default();
        let shared = Arc::clone(&launcher.0);
        let control = record_control(
            Arc::new(launcher),
            &preferences,
            &recordings,
            &Arc::new(recovery::OutputsInUse::default()),
            SpaceValve::new(),
            Arc::new(SceneService::in_memory()),
            notices::stop_notices(&inbox),
        );
        let watch = recording::follow_conditions_awake(
            Arc::clone(&control.recorder),
            Arc::clone(&services.live),
            Box::new(|| None),
            Arc::new(InMemoryKeepAwake::default()),
            Duration::from_millis(1),
        );
        Self {
            recorder: recording::ArmedRecorder::new(control.recorder, watch.arm()),
            shared,
            inbox,
            _watch: watch,
            _scratch: scratch,
        }
    }

    /// How many notices of a recording's end wait for the window, and
    /// all that waits.
    fn told(&self) -> (usize, String) {
        let waiting = format!("{:?}", self.inbox);
        (waiting.matches("Event(").count(), waiting)
    }

    fn end(&self, end: RecordingEnd) {
        *self.shared.ended.lock().unwrap() = Some(end);
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while self.told().0 == 0 {
            assert!(std::time::Instant::now() < deadline, "nobody was told");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn a_recording_that_ends_on_its_own_is_told_once_with_its_reason() {
    for end in RecordingEnd::ALL {
        let rig = Rig::new("record-ended", RecordedCanvases::Pc);
        rig.recorder.start().expect("the recording starts");
        rig.end(end);
        // Told once its file is closed.
        assert_eq!(rig.shared.stopped.load(Ordering::SeqCst), 1);
        let (count, waiting) = rig.told();
        assert_eq!(count, 1, "{waiting}");
        assert!(
            waiting.contains(&format!("Event(RecordingEnded({end:?}))")),
            "{waiting}"
        );
        // The user can record again.
        *rig.shared.ended.lock().unwrap() = None;
        rig.recorder.start().expect("the next one starts");
        rig.recorder.stop().expect("the user stops it");
        assert_eq!(rig.told().0, 1, "the user's own stop is not told");
    }
}

/// Two files from one start end as one recording.
#[test]
fn a_recording_of_both_canvases_that_ends_is_told_once() {
    let rig = Rig::new("record-ended-both", RecordedCanvases::Both);
    rig.recorder.start().expect("the recording starts");
    rig.end(RecordingEnd::Pipeline);
    assert_eq!(rig.shared.stopped.load(Ordering::SeqCst), 2, "both files");
    let (count, waiting) = rig.told();
    assert_eq!(count, 1, "{waiting}");
}
