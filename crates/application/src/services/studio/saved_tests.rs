//! Tests of studio mode kept between runs, with a store in memory and a
//! real scene service.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas, Transition};
use openrecord_media_core::{FrameRate, Timestamp};

use super::saved::{
    OpenCollection, Restored, SavedCanvas, SavedStudio, StudioSaver, StudioStateStore,
};
use super::stingers::{LoadedStinger, StingerLoader, StudioStingers};
use super::StudioService;
use crate::errors::ApplicationError;
use crate::ports::compositor::{CompositorError, StingerMoment, StingerOverlay};
use crate::ports::scenes::CollectionKey;
use crate::services::scene::SceneService;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;

/// A store in memory that counts its writes.
#[derive(Default)]
struct MemoryStore {
    kept: Mutex<Option<SavedStudio>>,
    writes: Mutex<usize>,
    fails: bool,
}

impl StudioStateStore for MemoryStore {
    fn load(&self) -> Result<Option<SavedStudio>, ApplicationError> {
        Ok(self.kept.lock().unwrap().clone())
    }

    fn save(&self, studio: &SavedStudio) -> Result<(), ApplicationError> {
        if self.fails {
            return Err(ApplicationError::Adapter("the disk is full".to_owned()));
        }
        *self.kept.lock().unwrap() = Some(studio.clone());
        *self.writes.lock().unwrap() += 1;
        Ok(())
    }
}

impl MemoryStore {
    fn writes(&self) -> usize {
        *self.writes.lock().unwrap()
    }

    fn kept(&self) -> Option<SavedStudio> {
        self.kept.lock().unwrap().clone()
    }
}

/// Three scenes of one collection; Live is active.
fn scenes() -> (Arc<SceneService>, [SceneId; 3]) {
    let scenes = Arc::new(SceneService::in_memory());
    let live = scenes.add_scene(Some("Live")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    let other = scenes.add_scene(Some("Other")).unwrap();
    (scenes, [live, next, other])
}

fn key(raw: &str) -> CollectionKey {
    CollectionKey::new(raw)
}

fn open(raw: &'static str) -> OpenCollection {
    Arc::new(move || Some(key(raw)))
}

/// A studio in studio mode: PC Program Next, Mobile Program Other,
/// Previews Live and Next, a wipe on PC and a cut on Mobile.
fn prepared(scenes: &Arc<SceneService>, [live, next, other]: [SceneId; 3]) -> StudioService {
    let studio = StudioService::new(Arc::clone(scenes));
    studio.set_program(CanvasTarget::One(PC), next).unwrap();
    studio
        .set_program(CanvasTarget::One(MOBILE), other)
        .unwrap();
    studio.enter();
    studio.set_preview(CanvasTarget::One(PC), live).unwrap();
    studio.set_preview(CanvasTarget::One(MOBILE), next).unwrap();
    studio.set_canvas_transition(CanvasTarget::One(PC), Transition::wipe(700).unwrap());
    studio.set_canvas_transition(CanvasTarget::One(MOBILE), Transition::CUT);
    studio
}

#[test]
fn the_saved_state_names_each_canvas_and_the_collection() {
    let (scenes, [live, next, other]) = scenes();
    let studio = prepared(&scenes, [live, next, other]);
    let saved = studio.saved(Some(key("main")));
    assert_eq!(saved.collection, Some(key("main")));
    assert!(saved.enabled);
    assert_eq!(
        saved.canvas(PC),
        SavedCanvas {
            program: Some(next),
            preview: Some(live),
            transition: Transition::wipe(700).unwrap(),
        }
    );
    assert_eq!(
        saved.canvas(MOBILE),
        SavedCanvas {
            program: Some(other),
            preview: Some(next),
            transition: Transition::CUT,
        }
    );
}

#[test]
fn a_restart_on_the_same_collection_puts_back_both_canvases() {
    let (scenes, ids) = scenes();
    let saved = prepared(&scenes, ids).saved(Some(key("main")));
    let restarted = StudioService::new(Arc::clone(&scenes));
    let restored = restarted.restore(&saved, Some(&key("main")));
    assert_eq!(
        restored,
        Restored {
            enabled: true,
            scenes: 4,
            missing: 0,
        }
    );
    assert_eq!(restarted.saved(Some(key("main"))), saved);
    // Put back at startup: no canvas draws them as transitions.
    let [live, next, other] = ids;
    assert_eq!(restarted.program(PC), Some(next));
    assert_eq!(restarted.program(MOBILE), Some(other));
    assert_eq!(restarted.preview(PC), Some(live));
    // In studio mode the Programs are composed from a copy.
    assert!(restarted.program_scenes(PC).is_some());
}

#[test]
fn another_collection_keeps_the_switch_and_the_transitions_only() {
    let (scenes, ids) = scenes();
    let saved = prepared(&scenes, ids).saved(Some(key("main")));
    let restarted = StudioService::new(Arc::clone(&scenes));
    let restored = restarted.restore(&saved, Some(&key("other")));
    assert_eq!(restored.scenes, 0);
    assert!(restored.enabled);
    let live = ids[0];
    for canvas in StudioCanvas::ALL {
        assert_eq!(restarted.program(canvas), Some(live));
        assert_eq!(restarted.preview(canvas), Some(live));
    }
    assert_eq!(restarted.transition_for(PC), Transition::wipe(700).unwrap());
    assert_eq!(restarted.transition_for(MOBILE), Transition::CUT);
}

#[test]
fn scenes_kept_without_a_collection_are_never_put_back() {
    let (scenes, ids) = scenes();
    let saved = prepared(&scenes, ids).saved(None);
    let restarted = StudioService::new(Arc::clone(&scenes));
    assert_eq!(restarted.restore(&saved, None).scenes, 0);
    assert_eq!(restarted.program(PC), Some(ids[0]));
}

#[test]
fn a_scene_removed_since_is_skipped_and_that_canvas_keeps_the_active_scene() {
    let (scenes, [live, next, other]) = scenes();
    let saved = prepared(&scenes, [live, next, other]).saved(Some(key("main")));
    scenes.remove_scene(other).unwrap();
    let restarted = StudioService::new(Arc::clone(&scenes));
    let restored = restarted.restore(&saved, Some(&key("main")));
    assert_eq!(restored.missing, 1);
    assert_eq!(restored.scenes, 3);
    assert_eq!(restarted.program(MOBILE), Some(live));
    assert_eq!(restarted.program(PC), Some(next));
}

#[test]
fn studio_mode_off_puts_back_the_transitions_and_leaves_the_programs_to_the_active_scene() {
    let (scenes, ids) = scenes();
    let studio = prepared(&scenes, ids);
    studio.leave();
    let saved = studio.saved(Some(key("main")));
    assert!(!saved.enabled);
    let restarted = StudioService::new(Arc::clone(&scenes));
    let restored = restarted.restore(&saved, Some(&key("main")));
    assert_eq!(restored, Restored::default());
    assert!(!restarted.is_enabled());
    assert_eq!(restarted.program(PC), Some(ids[0]));
    assert_eq!(restarted.transition_for(PC), Transition::wipe(700).unwrap());
}

#[test]
fn the_saver_writes_a_change_once_and_skips_what_it_wrote() {
    let (scenes, _) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let store = Arc::new(MemoryStore::default());
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), None);
    assert!(saver.save_now());
    assert!(!saver.save_now());
    assert_eq!(store.writes(), 1);
    studio.enter();
    assert!(saver.save_now());
    assert_eq!(store.kept().map(|kept| kept.enabled), Some(true));
}

#[test]
fn putting_back_what_was_loaded_writes_nothing() {
    let (scenes, ids) = scenes();
    let loaded = prepared(&scenes, ids).saved(Some(key("main")));
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.restore(&loaded, Some(&key("main")));
    let store = Arc::new(MemoryStore::default());
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), Some(loaded));
    assert!(!saver.save_now());
    assert_eq!(store.writes(), 0);
}

#[test]
fn a_failed_write_is_tried_again_at_the_next_save() {
    let (scenes, _) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let store = Arc::new(MemoryStore {
        fails: true,
        ..MemoryStore::default()
    });
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), None);
    assert!(!saver.save_now());
    assert!(!saver.save_now());
    assert_eq!(store.writes(), 0);
}

#[test]
fn the_running_saver_follows_every_change_and_ends_with_the_studio() {
    let (scenes, [_, next, _]) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let store = Arc::new(MemoryStore::default());
    let saver = Arc::new(StudioSaver::new(
        &studio,
        Arc::clone(&store) as _,
        open("main"),
        None,
    ));
    let running = Arc::clone(&saver);
    let thread = std::thread::spawn(move || running.run());
    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    let wanted = studio.saved(Some(key("main")));
    // Generous: the machine may be loaded.
    let deadline = Instant::now() + Duration::from_secs(30);
    while store.kept().as_ref() != Some(&wanted) {
        assert!(
            Instant::now() < deadline,
            "the saver never wrote the change"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(studio);
    thread.join().unwrap();
    assert!(!saver.save_now());
}

#[test]
fn a_scene_removed_before_the_studio_was_repaired_is_never_written() {
    let (scenes, [live, next, _]) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    // Removed in the scenes rail; the studio row has not repaired yet.
    scenes.remove_scene(next).unwrap();
    let store = Arc::new(MemoryStore::default());
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), None);
    assert!(saver.save_now());
    let kept = store.kept().unwrap();
    for canvas in StudioCanvas::ALL {
        assert_eq!(kept.canvas(canvas).preview, Some(live), "{canvas}");
    }
}

/// The stingers chosen and the preview switches are kept with the studio
/// (ADR-0291), and come back without a stinger being read.
#[test]
fn the_stingers_and_the_preview_switches_are_kept_and_put_back() {
    let (scenes, _) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(TenFrames),
    ));
    let store = Arc::new(MemoryStore::default());
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), None)
        .with_stingers(&stingers);
    stingers
        .choose(
            CanvasTarget::One(MOBILE),
            Path::new("swoosh"),
            FrameRate::FPS_30,
        )
        .unwrap();
    studio.set_preview_on(MOBILE, false);
    assert!(saver.save_now());
    let kept = store.kept().unwrap();
    assert_eq!(kept.previews, [true, false]);
    assert_eq!(kept.stingers, stingers.chosen());
    assert!(kept.stingers.get(MOBILE).is_some());

    let restarted = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let again = Arc::new(StudioStingers::new(
        Arc::clone(&restarted),
        Arc::new(NeverRead),
    ));
    restarted.restore(&kept, Some(&key("main")));
    again.keep(&kept.stingers);
    assert!(!restarted.is_preview_on(MOBILE));
    assert!(restarted.is_preview_on(PC));
    assert_eq!(
        restarted.transition_for(MOBILE),
        studio.transition_for(MOBILE)
    );
    // Nothing changed: nothing is written.
    let saver = StudioSaver::new(
        &restarted,
        Arc::clone(&store) as _,
        open("main"),
        Some(kept),
    )
    .with_stingers(&again);
    assert!(!saver.save_now());
}

/// At exit the windows close first, and the stingers with them, while an
/// output still holds the studio: the last write keeps the stingers.
#[test]
fn the_stingers_are_kept_by_a_write_made_after_they_are_gone() {
    let (scenes, _) = scenes();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let stingers = Arc::new(StudioStingers::new(
        Arc::clone(&studio),
        Arc::new(TenFrames),
    ));
    let store = Arc::new(MemoryStore::default());
    let saver = StudioSaver::new(&studio, Arc::clone(&store) as _, open("main"), None)
        .with_stingers(&stingers);
    stingers
        .choose(CanvasTarget::Both, Path::new("swoosh"), FrameRate::FPS_30)
        .unwrap();
    let chosen = stingers.chosen();
    drop(stingers);
    studio.enter();
    assert!(saver.save_now());
    assert_eq!(store.kept().unwrap().stingers, chosen);
    assert!(chosen.get(MOBILE).is_some());
}

/// A stinger of ten frames in any folder.
struct TenFrames;

struct NoFrame;

impl StingerOverlay for NoFrame {
    fn moment(&self, _start: Timestamp, _now: Timestamp) -> Result<StingerMoment, CompositorError> {
        Ok(StingerMoment {
            overlay: None,
            incoming: true,
        })
    }
}

impl StingerLoader for TenFrames {
    fn load(&self, _: &Path, _: FrameRate, _: Duration) -> Result<LoadedStinger, String> {
        Ok(LoadedStinger {
            overlay: Arc::new(NoFrame),
            frames: 10,
        })
    }
}

/// Fails the test when a folder is read.
struct NeverRead;

impl StingerLoader for NeverRead {
    fn load(&self, _: &Path, _: FrameRate, _: Duration) -> Result<LoadedStinger, String> {
        panic!("putting the studio back reads no stinger")
    }
}
