//! Audio file sources of the scenes heard through the routing
//! (ADR-0274), with an engine that records what it is told: no device is
//! opened.

use std::sync::{Arc, Mutex};

use openrecord_domain::audio_routing::limits::MAX_INPUTS;
use openrecord_domain::audio_routing::{Input, InputId, InputKind, NodeRef, RoutingCommand, Strip};
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{AudioFile, SourceKind};

use super::AudioRoutingService;
use crate::in_memory::InMemoryAudioRoutingRepository;
use crate::ports::audio::{AudioDeviceError, AudioEndpointInfo, EndpointSelector};
use crate::ports::audio_engine::{
    audio_file_endpoint, AudioEngineError, AudioEngineMetrics, AudioEnginePort, AudioFileSource,
    AudioMeterSource, AudioTapStream, FollowedSound, MeterReading, MixPlan, SourceKey, TapConfig,
    TapId,
};
use crate::services::audio_routing::tests::MemoryCodec;
use crate::services::audio_routing::EditOutcome;
use crate::services::scene::SceneService;

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Files(Vec<AudioFileSource>),
    Plan(MixPlan),
    /// Sounds followed, when there are any.
    Followed(Vec<SourceKey>),
    Restart(SourceKey),
}

/// An engine that records what it is told, in order.
#[derive(Debug, Default)]
struct FileEngine {
    calls: Mutex<Vec<Call>>,
}

#[derive(Debug)]
struct NoMeters;

impl AudioMeterSource for NoMeters {
    fn read(&self, out: &mut Vec<MeterReading>) {
        out.clear();
    }
}

impl AudioEnginePort for FileEngine {
    fn apply(&self, plan: MixPlan) -> Result<(), AudioEngineError> {
        plan.validate()?;
        self.calls.lock().unwrap().push(Call::Plan(plan));
        Ok(())
    }

    fn open_tap(
        &self,
        _tap: TapId,
        _config: TapConfig,
    ) -> Result<AudioTapStream, AudioEngineError> {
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

    fn set_audio_files(&self, files: Vec<AudioFileSource>) {
        self.calls.lock().unwrap().push(Call::Files(files));
    }

    fn set_followed_sounds(&self, sounds: Vec<FollowedSound>) {
        if !sounds.is_empty() {
            let keys = sounds.iter().map(|sound| sound.key).collect();
            self.calls.lock().unwrap().push(Call::Followed(keys));
        }
    }

    fn restart_audio_file(&self, key: SourceKey) -> bool {
        self.calls.lock().unwrap().push(Call::Restart(key));
        true
    }
}

impl FileEngine {
    fn take(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }
}

struct Rig {
    scenes: SceneService,
    routing: AudioRoutingService,
    engine: Arc<FileEngine>,
    main: SceneId,
    other: SceneId,
    source: SourceId,
}

impl Rig {
    fn new(audio: AudioFile) -> Self {
        let scenes = SceneService::in_memory();
        let main = scenes.add_scene(Some("Main")).unwrap();
        let other = scenes.add_scene(Some("Other")).unwrap();
        let (source, _) = scenes
            .add_source(main, SourceKind::AudioFile(audio), Some("Music bed"))
            .unwrap();
        scenes.set_active(main).unwrap();
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(MemoryCodec::default()),
        )
        .unwrap();
        let engine = Arc::new(FileEngine::default());
        routing.attach_engine(engine.clone()).unwrap();
        engine.take();
        Self {
            scenes,
            routing,
            engine,
            main,
            other,
            source,
        }
    }

    fn follow(&self) -> Vec<Call> {
        self.routing
            .follow_scene_audio(
                &self.scenes.snapshot(),
                self.scenes.active(),
                &self.scenes.sounds(),
            )
            .unwrap();
        self.engine.take()
    }

    /// The key of the input linked to the source.
    fn key(&self) -> SourceKey {
        let document = self.routing.document();
        let input = document
            .inputs
            .iter()
            .find(|input| input.kind == InputKind::SceneSource(self.source))
            .expect("a linked input");
        SourceKey(input.id.get())
    }
}

fn last_plan(calls: &[Call]) -> &MixPlan {
    calls
        .iter()
        .rev()
        .find_map(|call| match call {
            Call::Plan(plan) => Some(plan),
            _ => None,
        })
        .expect("a plan")
}

fn bed() -> AudioFile {
    AudioFile {
        file: Some("music/bed.wav".into()),
        ..AudioFile::default()
    }
}

#[test]
fn an_audio_file_source_gets_an_input_sent_to_the_master_bus() {
    let rig = Rig::new(bed());
    rig.follow();
    let document = rig.routing.document();
    let input = document
        .inputs
        .iter()
        .find(|input| input.kind == InputKind::SceneSource(rig.source))
        .expect("a linked input");
    assert_eq!(input.name, "Music bed");
    let master = document.master().unwrap().id;
    assert!(document
        .connections
        .iter()
        .any(|c| c.from == NodeRef::Input(input.id) && c.to == NodeRef::Bus(master)));
    // Once: following again adds nothing.
    let before = document.inputs.len();
    rig.follow();
    assert_eq!(rig.routing.document().inputs.len(), before);
}

#[test]
fn the_engine_plays_the_file_heard_while_its_scene_is_active() {
    let rig = Rig::new(bed());
    let calls = rig.follow();
    let key = rig.key();
    let files_at = calls
        .iter()
        .rposition(|call| matches!(call, Call::Files(files) if !files.is_empty()))
        .expect("the files");
    let Call::Files(files) = &calls[files_at] else {
        unreachable!();
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].key, key);
    assert_eq!(files[0].path, "music/bed.wav");
    assert!(files[0].looping);
    let plan_at = calls
        .iter()
        .rposition(|call| matches!(call, Call::Plan(_)))
        .unwrap();
    assert!(files_at < plan_at, "the files before the plan");
    let source = last_plan(&calls)
        .sources
        .iter()
        .find(|source| source.key == key)
        .expect("a source for the file");
    assert!(!source.muted, "heard in the active scene");
    let EndpointSelector::Device(device) = &source.endpoint else {
        panic!("a file endpoint");
    };
    assert_eq!(device.id, audio_file_endpoint(key, "music/bed.wav"));
    assert_eq!(
        calls.last(),
        Some(&Call::Restart(key)),
        "it starts from the beginning when it becomes heard"
    );
}

#[test]
fn another_scene_mutes_it_and_coming_back_restarts_it() {
    let rig = Rig::new(bed());
    rig.follow();
    let key = rig.key();
    rig.scenes.set_active(rig.other).unwrap();
    let calls = rig.follow();
    let source = last_plan(&calls)
        .sources
        .iter()
        .find(|source| source.key == key)
        .unwrap();
    assert!(source.muted, "silent while another scene shows");
    assert!(!calls.contains(&Call::Restart(key)));
    rig.scenes.set_active(rig.main).unwrap();
    let calls = rig.follow();
    assert!(
        !last_plan(&calls)
            .sources
            .iter()
            .find(|source| source.key == key)
            .unwrap()
            .muted
    );
    assert_eq!(calls.last(), Some(&Call::Restart(key)));
    assert!(rig.follow().is_empty(), "nothing changed, nothing sent");
}

#[test]
fn a_hidden_item_is_not_heard() {
    let rig = Rig::new(bed());
    rig.follow();
    let key = rig.key();
    let item = rig.scenes.snapshot().scene(rig.main).unwrap().items[0].id;
    rig.scenes.set_item_visible(rig.main, item, false).unwrap();
    let calls = rig.follow();
    assert!(
        last_plan(&calls)
            .sources
            .iter()
            .find(|source| source.key == key)
            .unwrap()
            .muted
    );
}

#[test]
fn a_source_that_does_not_restart_plays_on() {
    let rig = Rig::new(AudioFile {
        restart_on_activate: false,
        ..bed()
    });
    let calls = rig.follow();
    assert!(!calls.iter().any(|call| matches!(call, Call::Restart(_))));
}

#[test]
fn a_source_without_a_file_is_linked_but_silent() {
    let rig = Rig::new(AudioFile::default());
    let calls = rig.follow();
    let key = rig.key();
    assert!(calls.iter().all(|call| match call {
        Call::Files(files) => files.is_empty(),
        Call::Plan(plan) => plan.sources.iter().all(|source| source.key != key),
        Call::Followed(_) | Call::Restart(_) => false,
    }));
}

#[test]
fn an_input_the_user_removed_is_not_added_back() {
    let rig = Rig::new(bed());
    rig.follow();
    let key = rig.key();
    let input = rig
        .routing
        .document()
        .inputs
        .iter()
        .find(|input| input.kind == InputKind::SceneSource(rig.source))
        .unwrap()
        .id;
    rig.routing
        .edit(&RoutingCommand::Remove {
            node: NodeRef::Input(input),
        })
        .unwrap();
    rig.engine.take();
    rig.scenes.set_active(rig.other).unwrap();
    let calls = rig.follow();
    assert!(rig
        .routing
        .document()
        .inputs
        .iter()
        .all(|input| input.kind != InputKind::SceneSource(rig.source)));
    assert!(last_plan(&calls)
        .sources
        .iter()
        .all(|source| source.key != key));
}

/// Mute Desktop Audio as the mixer does, and check that it is applied.
fn assert_the_mixer_works(rig: &Rig) {
    let desktop = NodeRef::Input(rig.routing.document().inputs[0].id);
    let strip = Strip {
        muted: true,
        ..rig.routing.document().inputs[0].strip
    };
    assert_eq!(
        rig.routing.set_strip(desktop, strip, None).unwrap(),
        EditOutcome::Applied
    );
}

#[test]
fn a_source_with_a_name_too_long_for_the_routing_is_heard_and_the_mixer_still_works() {
    let rig = Rig::new(bed());
    // The longest name a scene takes; the routing takes 64 characters.
    let name = format!("{}   {}", "\u{e9}".repeat(63), "x".repeat(34));
    rig.scenes.rename_source(rig.source, &name).unwrap();
    rig.follow();
    let key = rig.key();
    let document = rig.routing.document();
    let input = document
        .inputs
        .iter()
        .find(|input| input.id.get() == key.0)
        .unwrap();
    assert_eq!(input.name, "\u{e9}".repeat(63));
    assert_the_mixer_works(&rig);
}

#[test]
fn a_source_past_the_last_input_leaves_the_mixer_working_and_is_linked_once_there_is_room() {
    let rig = Rig::new(bed());
    while rig.routing.document().inputs.len() < MAX_INPUTS {
        let add = rig
            .routing
            .draft()
            .add_input_command("Filler", InputKind::DefaultCapture);
        assert_eq!(rig.routing.edit(&add).unwrap(), EditOutcome::Applied);
    }
    rig.follow();
    assert_eq!(rig.routing.document().inputs.len(), MAX_INPUTS);
    assert_eq!(rig.routing.draft(), rig.routing.document());
    assert_the_mixer_works(&rig);

    let last = rig.routing.document().inputs[MAX_INPUTS - 1].id;
    rig.routing
        .edit(&RoutingCommand::Remove {
            node: NodeRef::Input(last),
        })
        .unwrap();
    rig.follow();
    // The input is there now.
    rig.key();
}

#[test]
fn the_sources_past_the_last_input_are_told() {
    use openrecord_domain::source::VideoFile;

    let rig = Rig::new(bed());
    let before = rig.routing.document().inputs.len();
    let (mut sources, mut items) = (vec![rig.source], Vec::new());
    for clip in 0..99 {
        let video = SourceKind::VideoFile(VideoFile {
            file: Some(format!("clips/{clip}.mp4")),
            ..VideoFile::default()
        });
        // In the scene that is not on air: they take an input all the same.
        let (source, item) = rig.scenes.add_source(rig.other, video, None).unwrap();
        sources.push(source);
        items.push((source, item));
    }
    assert!(rig.routing.scene_sounds_without_room().is_empty());
    rig.follow();
    assert_eq!(rig.routing.document().inputs.len(), MAX_INPUTS);
    // Every source has an input or is told, never both.
    let heard = || -> Vec<SourceId> {
        let document = rig.routing.document();
        let inputs = document.inputs.iter();
        inputs
            .filter_map(|input| match input.kind {
                InputKind::SceneSource(source) => Some(source),
                _ => None,
            })
            .collect()
    };
    let untold = rig.routing.scene_sounds_without_room();
    assert_eq!(untold.len(), 100 - (MAX_INPUTS - before));
    let mut all = [heard(), untold.clone()].concat();
    all.sort_unstable();
    assert_eq!(all, sources);

    // An input removed makes room for one more; its own source, which the
    // user silenced, is not told.
    let removed = NodeRef::Input(InputId::from_raw(rig.key().0));
    rig.routing
        .edit(&RoutingCommand::Remove { node: removed })
        .unwrap();
    rig.follow();
    let left = rig.routing.scene_sounds_without_room();
    assert_eq!(left.len(), untold.len() - 1);
    assert!(!left.contains(&rig.source));

    // A source deleted is not told either, nor one of a collection left.
    let (_, item) = items.iter().find(|(source, _)| *source == left[0]).unwrap();
    rig.scenes.remove_items(rig.other, &[*item]).unwrap();
    rig.follow();
    assert_eq!(rig.routing.scene_sounds_without_room(), left[1..]);
    rig.routing.follow_scene_collection(1);
    assert!(rig.routing.scene_sounds_without_room().is_empty());
}

#[test]
fn a_video_and_a_playlist_are_heard_as_they_are_shown() {
    use openrecord_domain::source::{MediaPlaylist, VideoFile};

    let rig = Rig::new(bed());
    let video = SourceKind::VideoFile(VideoFile {
        file: Some("clips/private.mp4".into()),
        ..VideoFile::default()
    });
    let (clip, item) = rig
        .scenes
        .add_source(rig.main, video, Some("Clip"))
        .unwrap();
    let playlist = SourceKind::MediaPlaylist(MediaPlaylist {
        files: vec!["clips/one.mp4".into()],
        ..MediaPlaylist::default()
    });
    let (list, _) = rig
        .scenes
        .add_source(rig.other, playlist, Some("List"))
        .unwrap();
    // A video without a file has no input yet.
    let empty = SourceKind::VideoFile(VideoFile::default());
    let (empty, _) = rig.scenes.add_source(rig.main, empty, None).unwrap();
    let calls = rig.follow();

    let document = rig.routing.document();
    let key = |source| {
        let input = document
            .inputs
            .iter()
            .find(|input| input.kind == InputKind::SceneSource(source))?;
        Some(SourceKey(input.id.get()))
    };
    let (clip, list) = (key(clip).unwrap(), key(list).unwrap());
    assert_eq!(key(empty), None);
    // The engine learns what to follow before the plan that reads it.
    let followed = calls
        .iter()
        .rposition(|call| *call == Call::Followed(vec![clip, list]))
        .expect("the followed sounds");
    assert!(matches!(&calls[followed + 1], Call::Plan(_)));
    let source = |plan: &MixPlan, key| {
        let found = plan.sources.iter().find(|source| source.key == key);
        found.cloned().expect("a source of the plan")
    };
    let plan = last_plan(&calls);
    assert_eq!(
        source(plan, clip).endpoint,
        EndpointSelector::Device(crate::ports::audio::DeviceRef {
            flow: crate::ports::audio::AudioFlow::Capture,
            id: crate::ports::audio_engine::followed_sound_endpoint(clip),
            name_hint: None,
        })
    );
    assert!(!source(plan, clip).muted, "the active scene shows it");
    assert!(source(plan, list).muted, "in another scene");
    assert!(!format!("{:?}", rig.routing.lock().scene_files).contains("private"));

    // Another file, the same stream: only the picture says what plays.
    assert!(rig.follow().is_empty(), "nothing changed");
    rig.scenes.set_item_visible(rig.main, item, false).unwrap();
    assert!(source(last_plan(&rig.follow()), clip).muted, "hidden");
}

/// Source identifiers are per collection (ADR-0129): the other collection
/// has a source with the number of this one's.
#[test]
fn another_collections_source_with_the_same_number_is_a_source_of_its_own() {
    let rig = Rig::new(bed());
    rig.follow();
    let key = rig.key();
    let input = || {
        let document = rig.routing.document();
        let mut inputs = document.inputs.iter();
        inputs
            .find(|input| input.kind == InputKind::SceneSource(rig.source))
            .cloned()
    };
    let other = Rig::new(bed());
    other.scenes.rename_source(other.source, "Intro").unwrap();
    assert_eq!(other.source, rig.source);
    let open = |opened, scenes: &SceneService| {
        rig.routing.follow_scene_collection(opened);
        rig.routing
            .follow_scene_audio(&scenes.snapshot(), scenes.active(), &scenes.sounds())
            .unwrap();
        rig.engine.take()
    };

    let calls = open(1, &other.scenes);
    assert_eq!(input().unwrap().name, "Intro");
    assert_eq!(rig.key(), key, "with its fader and its connections");
    // The very same file, heard before and after: another source all the
    // same, which starts when shown.
    assert_eq!(calls.last(), Some(&Call::Restart(key)));
    assert!(open(1, &other.scenes).is_empty(), "nothing changed");

    // Removed in one collection, it is added for the other one's source.
    let node = NodeRef::Input(input().unwrap().id);
    rig.routing.edit(&RoutingCommand::Remove { node }).unwrap();
    open(1, &other.scenes);
    assert_eq!(input(), None);
    open(2, &rig.scenes);
    assert_eq!(input().unwrap().name, "Music bed");

    // A name the user gave stays.
    let named = Input {
        name: "My jingle".into(),
        ..input().unwrap()
    };
    rig.routing
        .edit(&RoutingCommand::UpdateInput(Box::new(named)))
        .unwrap();
    open(3, &other.scenes);
    assert_eq!(input().unwrap().name, "My jingle");
}
