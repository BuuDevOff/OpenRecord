//! Stingers read from their folder become their canvases' transition and
//! reach the drawers connected.

use std::path::PathBuf;

use openrecord_media_core::Timestamp;

use super::*;
use crate::ports::compositor::{CompositorError, StingerMoment};
use crate::services::scene::SceneService;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

/// A stinger that never shows a frame.
struct Overlay;

impl StingerOverlay for Overlay {
    fn moment(&self, _start: Timestamp, _now: Timestamp) -> Result<StingerMoment, CompositorError> {
        Ok(StingerMoment {
            overlay: None,
            incoming: true,
        })
    }
}

/// Reads "ten" and "also ten" as ten frames and "empty" as an error; keeps what it was
/// asked.
#[derive(Default)]
struct Loader {
    asked: Mutex<Vec<(PathBuf, FrameRate, Duration)>>,
}

impl StingerLoader for Loader {
    fn load(
        &self,
        folder: &Path,
        frame_rate: FrameRate,
        cut_point: Duration,
    ) -> Result<LoadedStinger, String> {
        self.asked
            .lock()
            .unwrap()
            .push((folder.to_owned(), frame_rate, cut_point));
        match folder.to_str() {
            Some("ten" | "also ten") => Ok(LoadedStinger {
                overlay: Arc::new(Overlay),
                frames: 10,
            }),
            _ => Err("The stinger folder holds no frame.".into()),
        }
    }
}

/// What the sinks were handed: each canvas and whether it has a
/// stinger, in order.
type Handed = Arc<Mutex<Vec<(StudioCanvas, bool)>>>;

fn stingers() -> (Arc<StudioService>, Arc<Loader>, StudioStingers) {
    let scenes = Arc::new(SceneService::in_memory());
    let studio = Arc::new(StudioService::new(scenes));
    let loader = Arc::new(Loader::default());
    let stingers = StudioStingers::new(
        Arc::clone(&studio),
        Arc::clone(&loader) as Arc<dyn StingerLoader>,
    );
    (studio, loader, stingers)
}

/// A sink that writes down whether each canvas has a stinger.
fn sink(handed: &Handed) -> StingerSink {
    let handed = Arc::clone(handed);
    Arc::new(move |canvas, overlay: Option<Arc<dyn StingerOverlay>>| {
        handed.lock().unwrap().push((canvas, overlay.is_some()));
    })
}

#[test]
fn a_stinger_read_from_its_folder_becomes_the_transition_of_its_canvas() {
    let (studio, loader, stingers) = stingers();
    let handed = Handed::default();
    stingers.connect(sink(&handed));
    assert_eq!(*handed.lock().unwrap(), [(PC, false), (MOBILE, false)]);

    let settings = StingerSettings::new("ten", FrameRate::FPS_30, 150).unwrap();
    stingers.set(CanvasTarget::One(MOBILE), &settings).unwrap();
    assert_eq!(
        *loader.asked.lock().unwrap(),
        [(
            PathBuf::from("ten"),
            FrameRate::FPS_30,
            Duration::from_millis(150)
        )]
    );
    // Ten frames at 30 per second last 334 ms, rounded up.
    assert_eq!(
        studio.transition_for(MOBILE),
        Transition::stinger(334, 150).unwrap()
    );
    assert_eq!(studio.transition_for(PC), Transition::DEFAULT);
    assert_eq!(handed.lock().unwrap().last(), Some(&(MOBILE, true)));
    assert_eq!(stingers.settings(MOBILE), Some(settings));
    assert_eq!(stingers.settings(PC), None);

    // A drawer connected later gets it at once.
    let later = Handed::default();
    stingers.connect(sink(&later));
    assert_eq!(*later.lock().unwrap(), [(PC, false), (MOBILE, true)]);

    // Cleared: the canvas goes back to the default transition.
    stingers.clear(CanvasTarget::Both);
    assert_eq!(studio.transition_for(MOBILE), Transition::DEFAULT);
    assert_eq!(stingers.settings(MOBILE), None);
    assert_eq!(later.lock().unwrap()[2..], [(PC, false), (MOBILE, false)]);
}

#[test]
fn a_folder_that_cannot_be_played_changes_nothing() {
    let (studio, _, stingers) = stingers();
    let handed = Handed::default();
    stingers.connect(sink(&handed));
    let revision = studio.revision();

    let empty = StingerSettings::new("empty", FrameRate::FPS_30, 0).unwrap();
    assert_eq!(
        stingers.set(CanvasTarget::Both, &empty),
        Err(StingerError::Unreadable(
            "The stinger folder holds no frame.".into()
        ))
    );
    // Ten frames at 30 per second end before a cut at one second.
    let late_cut = StingerSettings::new("ten", FrameRate::FPS_30, 1_000).unwrap();
    assert_eq!(
        stingers.set(CanvasTarget::Both, &late_cut),
        Err(StingerError::Transition(StudioError::StingerCutPoint))
    );
    assert_eq!(studio.revision(), revision);
    assert_eq!(handed.lock().unwrap().len(), 2);
    assert_eq!(stingers.settings(PC), None);
}

/// A folder just chosen cuts halfway through the frames found in it, at
/// the frame rate asked, on the canvases asked.
#[test]
fn a_chosen_folder_cuts_halfway_and_comes_back_after_another_kind() {
    let (studio, _, stingers) = stingers();
    assert!(!stingers.is_ready(PC));
    assert!(!stingers.play(CanvasTarget::Both), "nothing to play yet");
    assert_eq!(studio.transition_for(PC), Transition::DEFAULT);

    stingers
        .choose(CanvasTarget::One(PC), Path::new("ten"), FrameRate::FPS_30)
        .unwrap();
    let halfway = Transition::stinger(334, 167).unwrap();
    assert_eq!(studio.transition_for(PC), halfway);
    assert_eq!(studio.transition_for(MOBILE), Transition::DEFAULT);
    assert_eq!(
        stingers.settings(PC).map(|kept| kept.cut_ms()),
        Some(167),
        "the cut point found is the one kept"
    );
    assert!(stingers.is_ready(PC));

    // A fade for a while, then the stinger again without reading it.
    studio.set_transition(Transition::fade(500).unwrap());
    assert!(!stingers.play(CanvasTarget::Both), "Mobile has none");
    assert_eq!(studio.transition_for(PC), halfway);
    assert_eq!(
        studio.transition_for(MOBILE),
        Transition::fade(500).unwrap()
    );
    assert!(stingers.play(CanvasTarget::One(PC)));

    // A folder without frames changes nothing.
    assert!(stingers
        .choose(CanvasTarget::Both, Path::new("empty"), FrameRate::FPS_30)
        .is_err());
    assert_eq!(studio.transition_for(PC), halfway);
}

/// Choosing a folder wakes the studio's subscribers even when the
/// transition stays the same, so the saver writes the new folder.
#[test]
fn another_folder_of_the_same_length_is_a_change_to_keep() {
    let (studio, _, stingers) = stingers();
    let first = StingerSettings::new("ten", FrameRate::FPS_30, 100).unwrap();
    stingers.set(CanvasTarget::Both, &first).unwrap();
    let revision = studio.revision();
    let same_length = StingerSettings::new("also ten", FrameRate::FPS_30, 100).unwrap();
    stingers.set(CanvasTarget::Both, &same_length).unwrap();
    assert!(studio.revision() > revision);
    assert_eq!(stingers.chosen().get(PC), Some(&same_length));
}

/// The stingers of the last run: taken back without a read, then read
/// once for the two canvases that share one.
#[test]
fn kept_stingers_are_read_later_and_only_a_stinger_transition_takes_them() {
    let (studio, loader, stingers) = stingers();
    let handed = Handed::default();
    stingers.connect(sink(&handed));
    let mut kept = CanvasStingers::default();
    let settings = StingerSettings::new("ten", FrameRate::FPS_30, 150).unwrap();
    kept.set(CanvasTarget::Both, Some(&settings));
    // PC ended the last run on a longer version of its stinger, Mobile on
    // a fade.
    studio.set_canvas_transition(
        CanvasTarget::One(PC),
        Transition::stinger(1_000, 150).unwrap(),
    );
    stingers.keep(&kept);
    assert!(loader.asked.lock().unwrap().is_empty(), "nothing is read");
    assert_eq!(stingers.chosen(), kept);
    assert!(!stingers.is_ready(PC));

    assert_eq!(stingers.read_kept(), 2);
    assert_eq!(loader.asked.lock().unwrap().len(), 1, "one read for both");
    assert_eq!(
        studio.transition_for(PC),
        Transition::stinger(334, 150).unwrap()
    );
    assert_eq!(studio.transition_for(MOBILE), Transition::DEFAULT);
    assert_eq!(handed.lock().unwrap()[2..], [(PC, true), (MOBILE, true)]);
    assert!(stingers.play(CanvasTarget::One(MOBILE)));
    // Asked again, nothing is left to read.
    assert_eq!(stingers.read_kept(), 2);
    assert_eq!(loader.asked.lock().unwrap().len(), 1);
}

/// A stinger no canvas plays takes no memory at the start: only the one
/// played is read, and the other is read when it is chosen again.
#[test]
fn a_kept_stinger_that_no_canvas_plays_is_not_read() {
    let (studio, loader, stingers) = stingers();
    let kept_for = |canvas, cut_ms| {
        let settings = StingerSettings::new("ten", FrameRate::FPS_30, cut_ms).unwrap();
        let mut kept = CanvasStingers::default();
        kept.set(CanvasTarget::One(canvas), Some(&settings));
        kept
    };
    stingers.keep(&kept_for(PC, 100));
    stingers.keep(&kept_for(MOBILE, 150));
    assert_eq!(stingers.read_kept(), 0);
    assert!(loader.asked.lock().unwrap().is_empty());
    assert!(stingers.settings(PC).is_some(), "still chosen");
    assert_eq!(stingers.problem(PC), None);

    studio.set_canvas_transition(
        CanvasTarget::One(MOBILE),
        Transition::stinger(1_000, 150).unwrap(),
    );
    assert_eq!(stingers.read_kept(), 1);
    assert_eq!(loader.asked.lock().unwrap().len(), 1);
    assert!(stingers.is_ready(MOBILE) && !stingers.is_ready(PC));

    assert!(!stingers.play(CanvasTarget::One(PC)), "to be read");
    let settings = stingers.settings(PC).unwrap();
    stingers.set(CanvasTarget::One(PC), &settings).unwrap();
    assert_eq!(studio.transition_for(PC).kind(), TransitionKind::Stinger);
}

/// A folder gone since the last run is said, and stays chosen for the
/// next one.
#[test]
fn a_kept_folder_that_is_gone_is_said_and_stays_chosen() {
    let (studio, _, stingers) = stingers();
    let mut kept = CanvasStingers::default();
    let gone = StingerSettings::new("gone", FrameRate::FPS_30, 150).unwrap();
    kept.set(CanvasTarget::One(MOBILE), Some(&gone));
    studio.set_transition(Transition::stinger(1_000, 150).unwrap());
    stingers.keep(&kept);
    let revision = studio.revision();
    assert_eq!(stingers.read_kept(), 0);
    assert!(studio.revision() > revision, "the views are told");
    let problem = stingers.problem(MOBILE).expect("why");
    assert!(!problem.contains("gone"), "{problem}");
    assert_eq!(stingers.problem(PC), None);
    assert_eq!(stingers.chosen(), kept);
    // Another folder replaces it and its problem.
    stingers
        .choose(
            CanvasTarget::One(MOBILE),
            Path::new("ten"),
            FrameRate::FPS_60,
        )
        .unwrap();
    assert_eq!(stingers.problem(MOBILE), None);
}

/// Holds the read of "slow" until it is told to end it.
struct Held {
    started: std::sync::mpsc::Sender<()>,
    go: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl StingerLoader for Held {
    fn load(&self, folder: &Path, _: FrameRate, _: Duration) -> Result<LoadedStinger, String> {
        if folder == Path::new("empty") {
            return Err("The stinger folder holds no frame.".into());
        }
        let frames = if folder == Path::new("slow") {
            self.started.send(()).unwrap();
            self.go.lock().unwrap().recv().unwrap();
            30
        } else {
            10
        };
        Ok(LoadedStinger {
            overlay: Arc::new(Overlay),
            frames,
        })
    }
}

#[test]
fn of_two_reads_that_overlap_the_last_one_asked_wins() {
    let studio = Arc::new(StudioService::new(Arc::new(SceneService::in_memory())));
    let (started, has_started) = std::sync::mpsc::channel();
    let (go, gone) = std::sync::mpsc::channel();
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(Held {
            started,
            go: Mutex::new(gone),
        }),
    ));
    let slow = StingerSettings::new("slow", FrameRate::FPS_30, 0).unwrap();
    let fast = StingerSettings::new("fast", FrameRate::FPS_30, 0).unwrap();
    let reading = Arc::clone(&stingers);
    let asked = slow.clone();
    let thread = std::thread::spawn(move || reading.set(CanvasTarget::Both, &asked));
    has_started.recv().unwrap();
    stingers.set(CanvasTarget::One(PC), &fast).unwrap();
    go.send(()).unwrap();
    thread.join().unwrap().unwrap();
    // PC was chosen again meanwhile; Mobile was not.
    assert_eq!(stingers.settings(PC), Some(fast));
    assert_eq!(studio.transition_for(PC).duration_ms(), 334);
    assert_eq!(stingers.settings(MOBILE), Some(slow));
    assert_eq!(studio.transition_for(MOBILE).duration_ms(), 1_000);
}

/// A folder refused while the stinger of the last run is still being read
/// changes nothing: the kept one is not lost with it.
#[test]
fn a_folder_refused_meanwhile_does_not_drop_the_stinger_being_read() {
    let studio = Arc::new(StudioService::new(Arc::new(SceneService::in_memory())));
    let (started, has_started) = std::sync::mpsc::channel();
    let (go, gone) = std::sync::mpsc::channel();
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(Held {
            started,
            go: Mutex::new(gone),
        }),
    ));
    let mut kept = CanvasStingers::default();
    let slow = StingerSettings::new("slow", FrameRate::FPS_30, 0).unwrap();
    kept.set(CanvasTarget::Both, Some(&slow));
    studio.set_transition(Transition::stinger(1_000, 0).unwrap());
    stingers.keep(&kept);
    let reading = Arc::clone(&stingers);
    let thread = std::thread::spawn(move || reading.read_kept());
    has_started.recv().unwrap();
    assert!(stingers
        .choose(CanvasTarget::Both, Path::new("empty"), FrameRate::FPS_30)
        .is_err());
    go.send(()).unwrap();
    // A second read of it would fail rather than wait.
    drop(go);
    assert_eq!(thread.join().unwrap(), 2);
    assert!(stingers.is_ready(PC) && stingers.is_ready(MOBILE));
    assert_eq!(stingers.chosen(), kept);
}

/// A folder both canvases share and that is gone, on a slow network drive
/// for instance, is tried once.
#[test]
fn a_shared_folder_that_is_gone_is_tried_once() {
    let (studio, loader, stingers) = stingers();
    studio.set_transition(Transition::stinger(1_000, 150).unwrap());
    let mut kept = CanvasStingers::default();
    let gone = StingerSettings::new("gone", FrameRate::FPS_30, 150).unwrap();
    kept.set(CanvasTarget::Both, Some(&gone));
    stingers.keep(&kept);
    assert_eq!(stingers.read_kept(), 0);
    assert_eq!(loader.asked.lock().unwrap().len(), 1);
    assert!(stingers.problem(PC).is_some() && stingers.problem(MOBILE).is_some());
}
