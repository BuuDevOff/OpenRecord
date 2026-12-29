//! The line of an item's menu that says why its file is not heard
//! (ADR-0333), read from the routing as the app wires it, with an engine
//! that has the troubles ready. Production runs in GPUI's test window
//! (ADR-0040), nothing on screen.

use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemorySceneRepository, UnavailablePresetCodec,
};
use openrecord_application::ports::audio::{AudioDeviceError, AudioEndpointInfo};
use openrecord_application::ports::audio_engine::{
    AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioMeterSource, AudioTapStream,
    MeterReading, MixPlan, SoundProblem, SoundTrouble, SourceKey, TapConfig, TapId,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::audio_routing::limits::MAX_INPUTS;
use openrecord_domain::audio_routing::{InputKind, NodeRef, RoutingCommand};
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::source::{AudioFile, MediaPlaylist, SourceKind, VideoFile};

use super::menus::{MenuKind, MenuLine};
use super::source_status::STATUS_INTERVAL;
use super::{demo, ScenesRail};
use crate::locale::{choose, text, Key, Language, LanguageChoice};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// "Main camera", the active sample scene.
const MAIN_CAMERA: SceneId = SceneId::from_raw(20);

/// An engine that plays nothing and says what it is told to.
#[derive(Default)]
struct Engine(Mutex<Option<SoundTrouble>>);

#[derive(Debug)]
struct NoMeters;

impl AudioMeterSource for NoMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for Engine {
    fn apply(&self, _plan: MixPlan) -> Result<(), AudioEngineError> {
        Ok(())
    }

    fn open_tap(&self, _: TapId, _: TapConfig) -> Result<AudioTapStream, AudioEngineError> {
        Err(AudioEngineError::Stopped)
    }

    fn meters(&self) -> Arc<dyn AudioMeterSource> {
        Arc::new(NoMeters)
    }

    fn metrics(&self) -> AudioEngineMetrics {
        AudioEngineMetrics::default()
    }

    fn endpoints(&self) -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
        Ok(Vec::new())
    }

    fn sound_trouble(&self, _key: SourceKey) -> Option<SoundTrouble> {
        self.0.lock().unwrap().clone()
    }
}

struct Rig {
    service: Arc<SceneService>,
    routing: Arc<AudioRoutingService>,
    engine: Arc<Engine>,
    source: SourceId,
    item: SceneItemId,
    rail: Entity<ScenesRail>,
    cx: VisualTestContext,
    // Kept for the window's lifetime.
    _app: TestAppContext,
}

impl Rig {
    /// The app's services over `kind` in the active scene, its input
    /// linked in the routing the engine runs.
    fn new(kind: SourceKind) -> Self {
        let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
        let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
        let (source, item) = service
            .add_source(MAIN_CAMERA, kind, Some("Media"))
            .unwrap();
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens");
        let engine = Arc::new(Engine::default());
        routing.attach_engine(Arc::clone(&engine) as _).unwrap();
        let add = routing
            .draft()
            .add_input_command("Media", InputKind::SceneSource(source));
        routing.edit(&add).unwrap();
        let routing = Arc::new(routing);
        let mut services = UiServices::in_memory();
        services.scenes.service = Arc::clone(&service);
        services.audio.routing = Some(Arc::clone(&routing));
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window
            .root(&mut app)
            .expect("the window's root is the view");
        let cx = VisualTestContext::from_window(window.into(), &app);
        cx.run_until_parked();
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        Self {
            service,
            routing,
            engine,
            source,
            item,
            rail,
            cx,
            _app: app,
        }
    }

    /// The engine says `problem` of the file at `path`, or that nothing is
    /// wrong; the captions of the item's menu a second later.
    fn captions(&mut self, said: Option<(&str, SoundProblem)>) -> Vec<String> {
        *self.engine.0.lock().unwrap() = said.map(|(path, problem)| SoundTrouble {
            path: path.to_owned(),
            problem,
        });
        self.cx.executor().advance_clock(STATUS_INTERVAL);
        self.cx.run_until_parked();
        let item = self.item;
        let lines = self.rail.read_with(&self.cx, |rail, _| {
            rail.menu_lines(MenuKind::Item(ItemOn::pc(item)))
        });
        lines
            .into_iter()
            .filter_map(|line| match line {
                MenuLine::Caption(caption) => Some(caption),
                _ => None,
            })
            .collect()
    }

    fn speak(&mut self, language: Language) {
        self.cx
            .update(|_, cx| choose(LanguageChoice::Fixed(language), cx));
    }
}

fn says(captions: &[String], sentence: &str) -> bool {
    captions.iter().any(|caption| caption == sentence)
}

#[test]
fn a_silent_video_says_so_until_it_plays_another_file() {
    let video = |file: &str| {
        SourceKind::VideoFile(VideoFile {
            file: Some(file.to_owned()),
            ..VideoFile::default()
        })
    };
    let mut rig = Rig::new(video("clips/silent.mp4"));
    rig.speak(Language::English);
    let silent = Some(("clips/silent.mp4", SoundProblem::NoSound));
    assert!(!says(&rig.captions(None), "This file has no sound."));
    assert!(says(&rig.captions(silent), "This file has no sound."));
    rig.speak(Language::French);
    assert!(says(&rig.captions(silent), "Ce fichier n’a pas de son."));
    rig.speak(Language::English);
    rig.service
        .set_source_kind(rig.source, video("clips/loud.mp4"), None)
        .unwrap();
    assert!(
        !says(&rig.captions(silent), "This file has no sound."),
        "said of the file before"
    );
}

#[test]
fn an_audio_file_no_decoder_reads_says_so() {
    let mut rig = Rig::new(SourceKind::AudioFile(AudioFile {
        file: Some("music/song.xm".to_owned()),
        ..AudioFile::default()
    }));
    rig.speak(Language::English);
    for (problem, sentence) in [
        (
            SoundProblem::Format,
            "Not heard: this computer has no decoder for the sound of this file.",
        ),
        (SoundProblem::Missing, "Not heard: the file is missing."),
        (
            SoundProblem::Unreadable,
            "Not heard: the sound of this file could not be read.",
        ),
    ] {
        let said = rig.captions(Some(("music/song.xm", problem)));
        assert!(says(&said, sentence), "{problem:?}: {said:?}");
    }
}

#[test]
fn a_playlist_names_the_video_that_has_no_sound() {
    let mut rig = Rig::new(SourceKind::MediaPlaylist(MediaPlaylist {
        files: vec!["clips/one.mp4".to_owned(), "clips/two.mp4".to_owned()],
        ..MediaPlaylist::default()
    }));
    rig.speak(Language::English);
    let said = rig.captions(Some(("clips/two.mp4", SoundProblem::NoSound)));
    assert!(says(&said, "two.mp4: This file has no sound."), "{said:?}");
}

/// The mixer takes 64 inputs and a collection thousands of sources: the
/// videos past the last input say why they are silent.
#[test]
fn a_video_the_mixer_has_no_room_for_says_so() {
    let video = SourceKind::VideoFile(VideoFile {
        file: Some("clips/last.mp4".to_owned()),
        ..VideoFile::default()
    });
    // In a routing that never saw its source, filled to the last input.
    let mut rig = Rig::new(video);
    let linked = rig.routing.document().inputs.last().unwrap().id;
    let remove = RoutingCommand::Remove {
        node: NodeRef::Input(linked),
    };
    rig.routing.edit(&remove).unwrap();
    while rig.routing.document().inputs.len() < MAX_INPUTS {
        let filler = InputKind::DefaultCapture;
        let add = rig.routing.draft().add_input_command("Filler", filler);
        rig.routing.edit(&add).unwrap();
    }
    let follow = |rig: &Rig| {
        let scenes = &rig.service;
        rig.routing
            .follow_scene_audio(&scenes.snapshot(), scenes.active(), None, &scenes.sounds())
            .unwrap();
    };
    follow(&rig);
    let english = "Not heard: the mixer has no room for another source. Remove one in its \
                   patchbay, then switch scenes.";
    let french = text(Key::MediaSoundNoRoom, Language::French);
    assert_ne!(french, english);
    rig.speak(Language::English);
    let said = rig.captions(None);
    assert!(says(&said, english), "{said:?}");
    rig.speak(Language::French);
    let said = rig.captions(None);
    assert!(says(&said, french), "{said:?}");

    // With room again, it is linked and nothing is said.
    let node = NodeRef::Input(rig.routing.document().inputs.last().unwrap().id);
    rig.routing.edit(&RoutingCommand::Remove { node }).unwrap();
    follow(&rig);
    let said = rig.captions(None);
    assert!(!says(&said, french), "{said:?}");
}
