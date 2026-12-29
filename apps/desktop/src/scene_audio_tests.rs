//! The scenes' audio files reach the routing from the app's wiring
//! (ADR-0274), with the routing kept in memory and no engine: nothing is
//! opened, no device and no file.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryPreferencesStore, InMemorySceneLibrary,
};
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, SourceKey, TapConfig, TapId,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::scenes::SceneCollectionLibrary;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::{SceneCollections, SceneService};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup};
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{AudioFile, SourceKind, VideoFile};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_storage::JsonAudioPresetCodec;

use super::follow;

/// Wait until `done` holds, for at most ten seconds: the thread may be
/// slow on a loaded machine, never wrong.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_audio_file_added_to_a_scene_gets_its_input_in_the_mixer() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let routing = follow(&studio, routing, Box::new(|| true));
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::AudioFile(AudioFile {
                file: Some("bed.wav".into()),
                ..AudioFile::default()
            }),
            Some("Music bed"),
        )
        .unwrap();
    wait_for("the linked input", || {
        routing
            .document()
            .inputs
            .iter()
            .any(|input| input.kind == InputKind::SceneSource(source) && input.name == "Music bed")
    });
}

/// An engine that keeps the last plan it was given.
#[derive(Default)]
struct LastPlan(Mutex<Option<MixPlan>>);

impl AudioEnginePort for LastPlan {
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
        *self.0.lock().unwrap() = Some(plan);
        Ok(())
    }

    fn open_tap(&self, _: TapId, _: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        Err(AudioEngineError::Stopped)
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        #[derive(Debug)]
        struct NoMeters;
        impl AudioMeterSource for NoMeters {
            fn read(&self, out: &mut Vec<MeterReading>) {
                out.clear();
            }
        }
        Arc::new(NoMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }
}

/// Whether `source` is muted in the plan `engine` runs; `None` while it is
/// not in it.
fn muted_in(routing: &AudioRoutingService, engine: &LastPlan, source: SourceId) -> Option<bool> {
    let document = routing.document();
    let input = document
        .inputs
        .iter()
        .find(|input| input.kind == InputKind::SceneSource(source))?;
    let plan = engine.0.lock().unwrap();
    let mut sources = plan.as_ref()?.sources.iter();
    let source = sources.find(|source| source.key == SourceKey(input.id.get()))?;
    Some(source.muted)
}

#[test]
fn in_studio_mode_a_video_is_heard_once_it_is_on_air() {
    let scenes = Arc::new(SceneService::in_memory());
    let main = scenes.add_scene(Some("Main")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    let (video, _) = scenes
        .add_source(
            next,
            SourceKind::VideoFile(VideoFile {
                file: Some("clip.mp4".into()),
                ..VideoFile::default()
            }),
            Some("Clip"),
        )
        .unwrap();
    scenes.set_active(main).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let engine = Arc::new(LastPlan::default());
    routing.attach_engine(Arc::clone(&engine) as _).unwrap();
    let routing = follow(&studio, routing, Box::new(|| true));
    let muted = || muted_in(&routing, &engine, video);
    wait_for("the video linked", || muted() == Some(true));

    studio.enter();
    studio.pick_scene(CanvasTarget::Both, next).unwrap();
    // Once the thread has looked at it, as this does: the Preview shows it.
    super::sync(&studio, &routing, true);
    assert_eq!(muted(), Some(true), "only prepared");

    studio.transition(CanvasTarget::Both).unwrap();
    wait_for("the video on air", || muted() == Some(false));
}

/// Identifiers are per collection (ADR-0129): after a switch the input is
/// the one of the new collection's source that has the number.
#[test]
fn a_collection_switched_names_the_input_after_its_own_source() {
    let audio = || {
        SourceKind::AudioFile(AudioFile {
            file: Some("bed.wav".into()),
            ..AudioFile::default()
        })
    };
    let draft = SceneService::in_memory();
    let scene = draft.add_scene(Some("Main")).unwrap();
    let (source, _) = draft.add_source(scene, audio(), Some("Music bed")).unwrap();
    let library = Arc::new(InMemorySceneLibrary::default());
    library.create(&draft.document()).unwrap();
    draft.rename_source(source, "Intro").unwrap();
    let other = library.create(&draft.document()).unwrap();
    let collections = SceneCollections::open(library).unwrap().collections;
    let studio = Arc::new(StudioService::new(Arc::clone(collections.service())));
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let routing = follow(&studio, routing, Box::new(|| true));
    let named = |name: &str| {
        let document = routing.document();
        let mut inputs = document.inputs.iter();
        inputs.any(|input| input.kind == InputKind::SceneSource(source) && input.name == name)
    };
    wait_for("the input of the first collection", || named("Music bed"));
    collections.switch(&other).unwrap();
    wait_for("the input of the other one", || named("Intro"));
}

/// What only the Mobile canvas shows is heard once it is on air there, and
/// while a Mobile canvas is on: turning it off in Settings makes no change
/// of the scenes.
#[test]
fn a_file_only_the_mobile_canvas_shows_is_heard_while_that_canvas_is_on() {
    let scenes = Arc::new(SceneService::in_memory());
    let main = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(main).unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.enter();
    let audio = SourceKind::AudioFile(AudioFile {
        file: Some("bed.wav".into()),
        ..AudioFile::default()
    });
    let mobile = CanvasTarget::One(StudioCanvas::Mobile);
    let (source, _) = scenes.add_source_to(main, mobile, audio, None).unwrap();
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let engine = Arc::new(LastPlan::default());
    routing.attach_engine(Arc::clone(&engine) as _).unwrap();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let kept = Arc::clone(&preferences);
    let routing = follow(
        &studio,
        routing,
        Box::new(move || super::has_mobile(kept.as_ref())),
    );
    let muted = || muted_in(&routing, &engine, source);
    // Only prepared: it is not even in the Program's copy of the scenes.
    super::sync(&studio, &routing, true);
    assert_eq!(muted(), None);
    // The PC canvas's Transition takes nothing of the Mobile one on air.
    studio
        .transition(CanvasTarget::One(StudioCanvas::Pc))
        .unwrap();
    wait_for("the file linked", || muted() == Some(true));
    studio.transition(mobile).unwrap();
    wait_for("the file on air", || muted() == Some(false));

    let mut set = CanvasSet::standard();
    set.apply_setup(CanvasSetup::PcOnly).unwrap();
    preferences.save_canvas_set(Some(&set)).unwrap();
    wait_for("the Mobile canvas off", || muted() == Some(true));
    preferences.save_canvas_set(None).unwrap();
    wait_for("the Mobile canvas on again", || muted() == Some(false));
}
