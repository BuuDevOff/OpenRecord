//! An input of the routing that captures one application (TASK.md 6.2c,
//! ADR-0323), from the routing service to the recorded track: heard while
//! the application plays, silent while it does not, and heard again when
//! it was started again under another process. Fake devices only.

mod support;

use std::sync::Arc;

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::{AudioFlow, EndpointSelector, StreamMode};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, NodeKey, SourceKey, SourceStatus,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::testing::fake_backend::default_format;
use openrecord_domain::audio_routing::{InputKind, NodeRef, TapPoint};
use support::rig::Rig;

/// The status of source `key` and how often it was opened again.
fn status(rig: &Rig, key: SourceKey) -> (SourceStatus, u64) {
    let source = rig
        .engine
        .metrics()
        .sources
        .into_iter()
        .find(|s| s.key == key)
        .expect("the source is in the plan");
    (source.status, source.reopens)
}

fn sounds(rig: &Rig, node: NodeKey) -> bool {
    rig.output(node).iter().flatten().any(|s| *s != 0.0)
}

/// Step until `node` sounds or is silent, as `sounding` says; how many
/// blocks it took.
fn until(rig: &mut Rig, node: NodeKey, sounding: bool) -> usize {
    for block in 0..1_000 {
        if sounds(rig, node) == sounding {
            return block;
        }
        rig.step();
    }
    panic!("the input never changed");
}

#[test]
fn an_application_is_heard_while_it_plays_and_again_after_a_restart() {
    let mut rig = Rig::new(&[("speakers", 440.0, 0.0), ("game:20", 1000.0, 0.5)]);
    // The rig made an endpoint of each tone; the game is no device.
    rig.backend.remove_endpoint("game:20");
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .expect("the routing opens");
    routing
        .edit_with(|draft| {
            let kind = InputKind::Application {
                executable: "Game.exe".into(),
            };
            Some(draft.add_input_command("Game", kind))
        })
        .expect("the input is added");
    let game = routing.draft().inputs[1].id;
    let track = routing.draft().tracks[1].id;
    routing
        .edit_with(|draft| {
            let (from, to) = (NodeRef::Input(game), NodeRef::Track(track));
            Some(draft.connect_command(from, to, TapPoint::PostFader))
        })
        .expect("it feeds the second track");
    let engine: Arc<dyn AudioEnginePort> = Arc::clone(&rig.engine) as _;
    routing.attach_engine(engine).expect("the engine takes it");
    let key = SourceKey(game.get());
    let (input, track) = (NodeKey::Input(key), NodeKey::Track(track));

    // Not running: a silent input, the other source unharmed.
    rig.run(50);
    assert_eq!(status(&rig, key).0, SourceStatus::Reconnecting);
    assert!(!sounds(&rig, input));

    // It starts to play: no event says so, the next attempt finds it.
    rig.backend
        .add_application("game.exe", "game:20", default_format(48_000, 2));
    let blocks = until(&mut rig, track, true);
    assert!(blocks <= 200, "heard after {blocks} blocks of 10 ms");
    assert_eq!(status(&rig, key).0, SourceStatus::Running);
    let stream = rig
        .backend
        .running_streams()
        .into_iter()
        .find(|s| s.endpoint().as_str() == "game:20")
        .expect("the game's stream");
    assert_eq!(stream.mode(), StreamMode::Capture);
    rig.step();
    assert_eq!(rig.output(track), rig.output(input));

    // It exits: its input goes silent, then hears its next process.
    rig.backend.remove_application("game:20");
    until(&mut rig, track, false);
    rig.run(30);
    assert!(!sounds(&rig, track));
    rig.backend
        .add_application("Game.exe", "game:55", default_format(44_100, 2));
    until(&mut rig, track, true);
    assert_eq!(status(&rig, key), (SourceStatus::Running, 1));

    // Its name is in no endpoint the engine reports.
    let metrics = format!("{:?}", rig.engine.metrics().sources);
    assert!(!metrics.to_lowercase().contains("game"), "{metrics}");
}

#[test]
fn a_backend_that_captures_no_application_leaves_the_input_silent() {
    use openrecord_application::ports::audio::{
        application_device, AudioDeviceBackend, AudioDeviceError,
    };
    use openrecord_audio::applications::ApplicationBackend;
    use openrecord_audio::testing::fake_backend::FakeDeviceBackend;

    let fake = FakeDeviceBackend::new();
    fake.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    let backend = ApplicationBackend::new(Arc::new(fake.clone()));
    let game = application_device("game.exe");
    let selector = EndpointSelector::Device(game.clone());
    assert_eq!(
        backend.resolve(&selector).unwrap_err(),
        AudioDeviceError::NotFound
    );
    // Never resolved: nothing is opened.
    assert!(matches!(
        backend.open_capture(&game.id),
        Err(AudioDeviceError::NotFound)
    ));
    // An application is never looped back or played on.
    assert!(matches!(
        backend.open_loopback(&game.id),
        Err(AudioDeviceError::WrongFlow { .. })
    ));
    // It is listed among no devices; the devices resolve as before.
    fake.add_application("game.exe", "game:1", default_format(48_000, 2));
    assert_eq!(backend.enumerate().unwrap().len(), 1);
    assert_eq!(backend.resolve(&selector).unwrap().info.id, game.id);
    let speakers = EndpointSelector::Default(AudioFlow::Render);
    let found = backend.resolve(&speakers).unwrap();
    assert_eq!(found.info.name, "Speakers");
}
