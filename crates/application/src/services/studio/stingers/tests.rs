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

/// Reads "ten" as ten frames and "empty" as an error; keeps what it was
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
            Some("ten") => Ok(LoadedStinger {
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
