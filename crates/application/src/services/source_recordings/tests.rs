//! The recordings of sources on fake recorders: each starts, fails and stops
//! alone, some with the main recording.

use std::sync::atomic::{AtomicUsize, Ordering};

use openrecord_domain::ids::SourceId;
use openrecord_domain::source_recording::SourceTarget;
use openrecord_media_core::FrameRate;

use super::*;
use crate::ports::source_recordings::InMemorySourceRecordings;

const fn fps_of(num: u32) -> FrameRate {
    FrameRate { num, den: 1 }
}

/// What a fake recorder does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Starting,
    Recording,
    Stopping,
}

/// A recorder whose start is refused, slow or good, and that ends on its own
/// when told.
struct Fake {
    phase: Mutex<Phase>,
    problem: Mutex<Option<String>>,
    refuses: bool,
    slow: Duration,
    starts: AtomicUsize,
    /// Run once, the next time its state is read.
    read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Fake {
    fn new(refuses: bool, slow: Duration) -> Arc<Self> {
        Arc::new(Self {
            phase: Mutex::new(Phase::Ready),
            problem: Mutex::default(),
            refuses,
            slow,
            starts: AtomicUsize::new(0),
            read: Mutex::default(),
        })
    }

    fn set(&self, phase: Phase) {
        *self.phase.lock().unwrap() = phase;
    }

    fn is(&self, phase: Phase) -> bool {
        *self.phase.lock().unwrap() == phase
    }
}

fn file() -> RecordedFile {
    RecordedFile {
        path: PathBuf::from("camera.mp4"),
        recorded: Duration::from_secs(1),
        bytes: 10,
        frames: 60,
        dropped: 0,
        complete: true,
    }
}

impl Recorder for Fake {
    fn status(&self) -> RecorderStatus {
        let read = self.read.lock().unwrap().take();
        if let Some(read) = read {
            read();
        }
        let path = PathBuf::from("camera.mp4");
        match *self.phase.lock().unwrap() {
            Phase::Ready => RecorderStatus::Ready {
                setup: String::new(),
                last: None,
                problem: self.problem.lock().unwrap().clone(),
            },
            Phase::Starting => RecorderStatus::Starting,
            Phase::Recording => RecorderStatus::Recording {
                path,
                recorded: Duration::from_secs(1),
                note: None,
                paused: false,
            },
            Phase::Stopping => RecorderStatus::Stopping { path },
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        self.set(Phase::Starting);
        thread::sleep(self.slow);
        if self.refuses {
            *self.problem.lock().unwrap() = Some("No encoder.".to_owned());
            self.set(Phase::Ready);
            return Err(RecorderError::Failed("No encoder.".to_owned()));
        }
        self.set(Phase::Recording);
        Ok(PathBuf::from("camera.mp4"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        if !self.is(Phase::Recording) {
            return Err(RecorderError::NotRecording);
        }
        self.set(Phase::Stopping);
        thread::sleep(self.slow);
        self.set(Phase::Ready);
        Ok(file())
    }
}

type Made = Arc<Mutex<Vec<(SourceRecordingId, Arc<Fake>)>>>;

struct Rig {
    store: Arc<InMemorySourceRecordings>,
    rates: CaptureRates,
    made: Made,
    recordings: Arc<SourceRecordings>,
}

/// Recordings whose name starts with "bad" are refused; those that start
/// with "slow" take their time.
fn rig() -> Rig {
    let store = Arc::new(InMemorySourceRecordings::default());
    let (rates, made) = (CaptureRates::default(), Made::default());
    let keep = Arc::clone(&made);
    let recorder: MakeRecorder = Arc::new(move |recording: &SourceRecording| {
        let slow = if recording.name.starts_with("slow") {
            300
        } else {
            0
        };
        let fake = Fake::new(
            recording.name.starts_with("bad"),
            Duration::from_millis(slow),
        );
        keep.lock().unwrap().push((recording.id, Arc::clone(&fake)));
        fake
    });
    Rig {
        recordings: SourceRecordings::new(Arc::clone(&store) as _, recorder, rates.clone()),
        store,
        rates,
        made,
    }
}

impl Rig {
    fn add(&self, name: &str) -> SourceRecordingId {
        self.add_with(name, |_| {})
    }

    fn add_with(&self, name: &str, edit: impl FnOnce(&mut SourceRecording)) -> SourceRecordingId {
        self.recordings
            .add(|id| {
                let target = SourceTarget::Source(SourceId::from_raw(1));
                let mut new = SourceRecording::new(id, name, target, None);
                edit(&mut new);
                new
            })
            .expect("it is added")
    }

    fn state(&self, id: SourceRecordingId) -> SourceRecordingState {
        let listed = self.recordings.list().into_iter();
        let mut found = listed.filter(|listed| listed.recording.id == id);
        found.next().expect("it is listed").state
    }

    fn records(&self, id: SourceRecordingId) -> bool {
        matches!(self.state(id), SourceRecordingState::Recording { .. })
    }

    fn fake(&self, id: SourceRecordingId) -> Arc<Fake> {
        let made = self.made.lock().unwrap();
        let mut of = made.iter().rev().filter(|(made, _)| *made == id);
        Arc::clone(&of.next().expect("it was made").1)
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn one_that_does_not_start_says_why_and_the_others_record() {
    let rig = rig();
    let (good, bad, other) = (rig.add("one"), rig.add("bad"), rig.add("two"));
    rig.recordings.start_all();
    wait_for("the good ones", || rig.records(good) && rig.records(other));
    wait_for("the reason", || {
        matches!(
            rig.state(bad),
            SourceRecordingState::Idle {
                problem: Some(_),
                ..
            }
        )
    });
    rig.recordings.stop_all();
    wait_for("the end", || !rig.recordings.any_runs());
}

#[test]
fn a_slow_start_holds_no_other_back() {
    let rig = rig();
    let (slow, fast) = (rig.add("slow"), rig.add("fast"));
    rig.recordings.start_all();
    wait_for("the fast one", || rig.records(fast));
    assert_eq!(rig.state(slow), SourceRecordingState::Starting);
    wait_for("the slow one", || rig.records(slow));
}

#[test]
fn it_starts_once_however_many_times_it_is_asked() {
    let rig = rig();
    let slow = rig.add("slow");
    rig.recordings.start_all();
    wait_for("its start", || {
        rig.state(slow) == SourceRecordingState::Starting
    });
    assert_eq!(
        rig.recordings.start(slow),
        Err(SourceRecordingError::Recorder(RecorderError::Busy))
    );
    wait_for("the recording", || rig.records(slow));
    assert_eq!(rig.made.lock().unwrap().len(), 1);
    rig.recordings.toggle(slow).expect("its shortcut stops it");
    assert!(!rig.recordings.any_runs());
}

#[test]
fn those_that_follow_the_main_recording_start_and_stop_with_it() {
    let rig = rig();
    let follows = rig.add_with("camera", |new| new.with_main = true);
    let refused = rig.add_with("bad", |new| new.with_main = true);
    let alone = rig.add("alone");
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(Arc::clone(&main) as _);
    control.start().expect("one refused does not fail it");
    wait_for("the one that follows", || rig.records(follows));
    assert!(!rig.records(alone) && !rig.records(refused));
    rig.recordings.start(alone).expect("it starts by itself");
    // Whatever ends the main recording: here it ends on its own.
    main.set(Phase::Ready);
    wait_for("its end", || !rig.records(follows));
    thread::sleep(WATCH_EVERY * 2);
    assert!(rig.records(alone), "not started by the main recording");
}

#[test]
fn one_started_by_itself_is_not_stopped_by_the_main_recording() {
    let rig = rig();
    let camera = rig.add_with("camera", |new| new.with_main = true);
    rig.recordings.start(camera).expect("it starts");
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(main);
    control.start().expect("it starts");
    control.stop().expect("it stops");
    thread::sleep(WATCH_EVERY * 3);
    assert!(rig.records(camera));
}

#[test]
fn a_main_recording_that_does_not_start_starts_none() {
    let rig = rig();
    rig.add_with("camera", |new| new.with_main = true);
    let control = rig.recordings.followed(Fake::new(true, Duration::ZERO));
    assert!(control.start().is_err());
    thread::sleep(Duration::from_millis(50));
    assert!(rig.made.lock().unwrap().is_empty());
}

#[test]
fn what_waits_for_recordings_sees_those_of_sources() {
    let rig = rig();
    let camera = rig.add("camera");
    let started = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&started);
    rig.recordings.when_started(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let both = rig.recordings.counted_in(Fake::new(false, Duration::ZERO));
    assert!(matches!(both.status(), RecorderStatus::Ready { .. }));
    rig.recordings.start(camera).expect("it starts");
    assert_eq!(started.load(Ordering::SeqCst), 1);
    assert!(matches!(both.status(), RecorderStatus::Recording { .. }));
    rig.recordings.stop(camera).expect("it stops");
    assert!(matches!(both.status(), RecorderStatus::Ready { .. }));
}

#[test]
fn the_exit_stops_every_one_even_one_that_starts() {
    let rig = rig();
    let (slow, fast) = (rig.add("slow"), rig.add("fast"));
    rig.recordings.start(fast).expect("it starts");
    rig.recordings.start_all();
    wait_for("the start", || {
        rig.state(slow) == SourceRecordingState::Starting
    });
    assert!(rig.recordings.end(Duration::from_secs(30)));
    assert!(rig.fake(slow).is(Phase::Ready) && rig.fake(fast).is(Phase::Ready));
    assert_eq!(
        rig.recordings.start(fast),
        Err(SourceRecordingError::Closing)
    );
}

#[test]
fn settings_are_saved_and_not_changed_while_it_records() {
    let rig = rig();
    let camera = rig.add_with("camera", |new| {
        new.folder = Some(std::path::absolute("first").expect("absolute"));
    });
    rig.recordings.start(camera).expect("it starts");
    let mut edited = rig.recordings.recordings().remove(0);
    edited.folder = None;
    let update = || rig.recordings.update(edited.clone());
    assert_eq!(update(), Err(SourceRecordingError::Running));
    assert_eq!(
        rig.recordings.remove(camera),
        Err(SourceRecordingError::Running)
    );
    rig.recordings.stop(camera).expect("it stops");
    update().expect("it is saved");
    // A recording cut short in the first folder is still found.
    assert_eq!(rig.recordings.folders().len(), 1);
    assert_eq!(rig.store.load().unwrap().recordings, [edited]);
    rig.recordings.remove(camera).expect("it is removed");
    assert_ne!(rig.add("new"), camera, "identifiers are not used again");
}

#[test]
fn one_that_starts_while_it_is_removed_does_not_run_without_its_row() {
    let rig = rig();
    let camera = rig.add("camera");
    rig.recordings.start(camera).expect("it starts");
    rig.recordings.stop(camera).expect("it stops");
    // As its state is read for the removal, its shortcut starts it on
    // another thread. The removal goes on once that start has returned, or
    // after a moment when the start has to wait for the removal.
    let recordings = Arc::clone(&rig.recordings);
    let (done, returned) = std::sync::mpsc::channel();
    *rig.fake(camera).read.lock().unwrap() = Some(Box::new(move || {
        thread::spawn(move || {
            let _ = recordings.start(camera);
            let _ = done.send(());
        });
        let _ = returned.recv_timeout(Duration::from_millis(500));
    }));
    let removed = rig.recordings.remove(camera);
    wait_for("the start to return", || {
        rig.made.lock().unwrap().len() == 2 || rig.recordings.list().is_empty()
    });
    thread::sleep(Duration::from_millis(50));
    let listed = !rig.recordings.list().is_empty();
    assert!(
        listed || !rig.recordings.any_runs(),
        "it records and has no row: the removal answered {removed:?}"
    );
    rig.recordings.stop_all();
}

#[test]
fn one_that_follows_starts_again_when_the_main_recording_does_before_its_file_is_finished() {
    let rig = rig();
    let follows = rig.add_with("slow camera", |new| new.with_main = true);
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(Arc::clone(&main) as _);
    control.start().expect("it starts");
    wait_for("the one that follows", || rig.records(follows));
    control.stop().expect("it stops");
    wait_for("the end of its file to begin", || {
        rig.state(follows) == SourceRecordingState::Stopping
    });
    control.start().expect("it starts again");
    wait_for("its second file", || {
        rig.made.lock().unwrap().len() == 2 && rig.records(follows)
    });
    // And it stops with the second take as with the first.
    control.stop().expect("it stops");
    wait_for("the end", || !rig.recordings.any_runs());
}

#[test]
fn one_that_was_to_start_again_does_not_once_the_main_recording_ended() {
    let rig = rig();
    let follows = rig.add_with("slow camera", |new| new.with_main = true);
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(Arc::clone(&main) as _);
    control.start().expect("it starts");
    wait_for("the one that follows", || rig.records(follows));
    control.stop().expect("it stops");
    wait_for("the end of its file to begin", || {
        rig.state(follows) == SourceRecordingState::Stopping
    });
    control.start().expect("it starts again");
    control.stop().expect("and stops at once");
    wait_for("the end", || !rig.recordings.any_runs());
    thread::sleep(WATCH_EVERY * 3);
    assert_eq!(rig.made.lock().unwrap().len(), 1, "no second file");
    assert!(!rig.recordings.lock().watching, "nothing is waited for");
}

#[test]
fn one_stopped_by_hand_that_still_finishes_its_file_starts_with_the_main_recording() {
    let rig = rig();
    let follows = rig.add_with("slow camera", |new| new.with_main = true);
    rig.recordings.start(follows).expect("it starts by itself");
    let stopping = Arc::clone(&rig.recordings);
    let stopped = thread::spawn(move || stopping.stop(follows));
    wait_for("the end of its file to begin", || {
        rig.state(follows) == SourceRecordingState::Stopping
    });
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(Arc::clone(&main) as _);
    control.start().expect("it starts");
    wait_for("its second file", || {
        rig.made.lock().unwrap().len() == 2 && rig.records(follows)
    });
    stopped
        .join()
        .unwrap()
        .expect("the first file was finished");
    control.stop().expect("it stops");
    wait_for("the end", || !rig.recordings.any_runs());
}

#[test]
fn one_that_records_when_the_main_recording_starts_is_not_started_again_later() {
    let rig = rig();
    let follows = rig.add_with("camera", |new| new.with_main = true);
    let main = Fake::new(false, Duration::ZERO);
    let control = rig.recordings.followed(Arc::clone(&main) as _);
    control.start().expect("it starts");
    wait_for("the one that follows", || rig.records(follows));
    // The main recording starts again before anything saw it end.
    control.start().expect("it starts again");
    rig.recordings.stop(follows).expect("stopped by hand");
    thread::sleep(WATCH_EVERY * 3);
    assert!(!rig.records(follows), "what the user stopped stays stopped");
    assert_eq!(rig.made.lock().unwrap().len(), 1);
    control.stop().expect("it stops");
}

#[test]
fn there_are_never_more_than_the_limit() {
    let rig = rig();
    for n in 0..MAX_SOURCE_RECORDINGS {
        rig.add(&format!("camera {n}"));
    }
    let more = rig.recordings.add(|id| {
        SourceRecording::new(
            id,
            "more",
            SourceTarget::Source(SourceId::from_raw(1)),
            None,
        )
    });
    assert_eq!(more, Err(SourceRecordingError::TooMany));
}

#[test]
fn nothing_runs_once_the_last_one_stopped() {
    let rig = rig();
    let watching = || rig.recordings.lock().watching;
    let one = rig.add("one");
    let two = rig.add("two");
    assert!(!watching(), "none runs yet");
    assert_eq!(rig.rates.fastest(), None);
    rig.recordings.start(one).expect("it starts");
    rig.recordings.start(two).expect("it starts");
    assert!(watching());
    rig.recordings.stop(one).expect("it stops");
    assert!(watching(), "one still runs");
    rig.recordings.stop(two).expect("it stops");
    wait_for("the watch to end", || !watching());
    assert_eq!(rig.rates.fastest(), None, "no capture is asked a rate");
    assert!(!rig.recordings.any_runs());
}

#[test]
fn captures_open_at_the_fastest_rate_asked_by_what_runs_or_follows() {
    let rig = rig();
    let at = |fps| move |new: &mut SourceRecording| new.video.frame_rate = fps_of(fps);
    let fast = rig.add_with("fast", at(120));
    assert_eq!(rig.rates.fastest(), None, "it does not run");
    rig.add_with("follows", |new| {
        new.with_main = true;
        new.video.frame_rate = FrameRate::FPS_30;
    });
    assert_eq!(rig.rates.fastest(), Some(FrameRate::FPS_30));
    rig.recordings.start(fast).expect("it starts");
    assert_eq!(rig.rates.fastest(), Some(fps_of(120)));
    let canvases: crate::services::multi_canvas::canvas_capture::FastestRate =
        Arc::new(|| Some(FrameRate::FPS_60));
    assert_eq!(rig.rates.with(canvases)(), Some(fps_of(120)));
    rig.recordings.stop(fast).expect("it stops");
    wait_for("the rate to go", || {
        rig.rates.fastest() == Some(FrameRate::FPS_30)
    });
}

#[test]
fn recordings_of_one_picture_get_one_encoder_while_one_holds_it() {
    use crate::services::program_output::fakes::{FakeLauncher, KeepingMuxing};
    use crate::services::program_output::ProgramOutputs;
    let encoders = SharedEncoders::<u32, FakeLauncher>::default();
    let made = AtomicUsize::new(0);
    let get = |key| {
        encoders
            .get(key, || {
                made.fetch_add(1, Ordering::SeqCst);
                let launcher =
                    Arc::new(FakeLauncher::new(crate::ports::encoding::VideoCodec::H264));
                let muxing = Arc::new(KeepingMuxing::default());
                Ok::<_, ()>(SharedEncoder {
                    outputs: Arc::new(ProgramOutputs::new(Arc::clone(&launcher) as _, muxing)),
                    launcher,
                })
            })
            .expect("made")
    };
    let (one, same, other) = (get(1), get(1), get(2));
    assert!(Arc::ptr_eq(&one.outputs, &same.outputs));
    assert!(!Arc::ptr_eq(&one.outputs, &other.outputs));
    drop((one, same));
    let _again = get(1);
    assert_eq!(made.load(Ordering::SeqCst), 3);
}

#[test]
fn whoever_shows_them_is_woken_by_changes_alone() {
    use futures::FutureExt as _;
    let rig = rig();
    let mut changes = rig.recordings.changes();
    let mut woken = || changes.changed().now_or_never().is_some();
    assert!(!woken(), "nothing changed");
    let camera = rig.add("camera");
    assert!(woken() && !woken(), "once");
    rig.recordings.start(camera).expect("it starts");
    wait_for("the start to be told", &mut woken);
    // It ends on its own: nobody asked anything.
    thread::sleep(WATCH_EVERY * 2);
    while woken() {}
    rig.fake(camera).set(Phase::Ready);
    wait_for("the end to be told", &mut woken);
}

/// The watch reads whether the main recording ended, then takes the lock.
/// A main recording that starts in between awaits one that still finishes
/// its file: judged on that reading, it was given up and never started
/// with the main recording.
#[test]
fn one_awaited_after_the_main_recording_was_read_is_not_given_up_on_that_reading() {
    let rig = rig();
    let follows = rig.add_with("slow camera", |new| new.with_main = true);
    let awaited_now = |main_ended, known: &[SourceRecordingId]| {
        let mut state = rig.recordings.lock();
        state.awaited = vec![follows];
        let now = SourceRecordings::awaited_now(&mut state, main_ended, known);
        (now, std::mem::take(&mut state.awaited))
    };
    // Awaited since the reading, which said the main recording had ended.
    assert_eq!(awaited_now(true, &[]), (vec![], vec![follows]));
    assert_eq!(awaited_now(false, &[]), (vec![], vec![follows]));
    // Awaited before it: the reading holds.
    assert_eq!(awaited_now(true, &[follows]), (vec![], vec![]));
    assert_eq!(awaited_now(false, &[follows]), (vec![follows], vec![]));
}
