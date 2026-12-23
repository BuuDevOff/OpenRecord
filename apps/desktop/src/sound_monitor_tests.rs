//! The monitor output as the app runs it (ADR-0254): the real engine on
//! the fake device backend, so nothing real is opened or played.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::audio_engine::NodeKey;
use openrecord_application::services::audio_plan::node_key;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::monitor_output::TICK;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeRender};
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::{
    AudioRoutingState, BusKind, ChannelLayout, DeviceRef, InputId, InputKind, MonitorMode, NodeRef,
};
use openrecord_media_core::SystemMediaClock;
use openrecord_storage::JsonAudioPresetCodec;

use super::{AppAudio, AudioEncoders, EngineParts};

/// Speakers (the default playback device), headphones and a
/// microphone, all fake.
fn devices() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    for (id, flow, channels) in [
        ("speakers", AudioFlow::Render, 2),
        ("phones", AudioFlow::Render, 2),
        ("microphone", AudioFlow::Capture, 1),
    ] {
        backend.add_endpoint(id, id, flow, default_format(48_000, channels));
    }
    backend
}

fn start(backend: &FakeDeviceBackend) -> (AppAudio, Arc<AudioRoutingService>) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::with(
                AudioRoutingState::default(),
            )),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let audio = AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(backend.clone()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        },
        Some(Arc::clone(&routing)),
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: None,
        },
    );
    (audio, routing)
}

fn engine(audio: &AppAudio) -> Arc<AudioEngine> {
    audio.engine(Duration::from_secs(10)).unwrap()
}

/// The endpoints of the renders that run.
fn playing(backend: &FakeDeviceBackend) -> Vec<String> {
    backend
        .running_renders()
        .iter()
        .map(|render| render.endpoint().as_str().to_owned())
        .collect()
}

/// Wait (up to 20 s) until `check` holds.
fn wait_until(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Let the monitor's watcher look a few times.
fn settle() {
    std::thread::sleep(TICK * 4);
}

/// Monitor a new input reading `kind`, on the monitoring bus only.
fn monitor(routing: &AudioRoutingService, kind: InputKind) -> InputId {
    let add = routing.draft().add_input_command("Input", kind);
    routing.edit(&add).unwrap();
    let input = routing.document().inputs.last().unwrap().id;
    routing
        .set_input_monitoring(input, MonitorMode::MonitorOnly)
        .unwrap();
    input
}

/// Whether the feeds of `input` into the Monitor bus are muted in the
/// plan the engine runs.
fn muted_on_monitor(engine: &AudioEngine, routing: &AudioRoutingService, input: InputId) -> bool {
    let bus = NodeKey::Bus(routing.document().monitoring_bus().unwrap().id);
    let from = node_key(NodeRef::Input(input));
    let graph = engine.running_graph();
    let feeds: Vec<bool> = graph
        .connections
        .iter()
        .filter(|c| c.from == from && c.to == bus)
        .map(|c| c.muted)
        .collect();
    !feeds.is_empty() && feeds.iter().all(|muted| *muted)
}

#[test]
fn no_playback_device_opens_at_startup_while_nothing_is_monitored() {
    let backend = devices();
    let (audio, routing) = start(&backend);
    let engine = engine(&audio);
    settle();
    assert!(backend.renders().is_empty(), "nothing plays at startup");

    // A Monitor bus that hears no input opens nothing either.
    let add = routing
        .draft()
        .add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    routing.edit(&add).unwrap();
    settle();
    assert!(backend.renders().is_empty());
    drop(engine);
    assert!(audio.stop());
}

#[test]
fn a_monitored_input_plays_until_the_app_stops_and_closes_before_the_engine() {
    let backend = devices();
    let (audio, routing) = start(&backend);
    let engine = engine(&audio);
    let microphone = monitor(&routing, InputKind::DefaultCapture);
    wait_until("the monitor plays", || playing(&backend) == ["speakers"]);
    assert!(!muted_on_monitor(&engine, &routing, microphone));
    drop(engine);

    assert!(audio.stop());
    // The engine's shutdown leaves an output playing silence: it is the
    // owner that closed it, first.
    assert!(backend.running_renders().is_empty());
    assert!(backend.renders().iter().all(FakeRender::is_stopped));
    assert!(backend.running_streams().is_empty());
    assert_eq!(backend.renders().len(), 1);
}

#[test]
fn the_output_follows_the_default_device_and_the_monitoring_device() {
    let backend = devices();
    let (audio, routing) = start(&backend);
    let _engine = engine(&audio);
    monitor(&routing, InputKind::DefaultCapture);
    wait_until("the monitor plays", || playing(&backend) == ["speakers"]);

    backend.set_default("phones");
    wait_until("the monitor moves to the new default", || {
        playing(&backend) == ["phones"]
    });

    let speakers = DeviceRef {
        endpoint_id: "speakers".into(),
        name_hint: None,
        stable_id: None,
    };
    routing.set_monitoring_device(Some(&speakers)).unwrap();
    wait_until("the monitor moves to the chosen device", || {
        playing(&backend) == ["speakers"]
    });
    assert!(audio.stop());
    assert!(backend.running_renders().is_empty());
}

#[test]
fn a_feedback_route_is_muted_before_it_reaches_the_playback_device() {
    let backend = devices();
    let (audio, routing) = start(&backend);
    let engine = engine(&audio);
    // The monitor plays on the headphones; Desktop Audio records the
    // default playback device, the speakers: no feedback yet.
    let phones = DeviceRef {
        endpoint_id: "phones".into(),
        name_hint: None,
        stable_id: None,
    };
    routing.set_monitoring_device(Some(&phones)).unwrap();
    let desktop = routing.document().inputs[0].id;
    routing
        .set_input_monitoring(desktop, MonitorMode::MonitorOnly)
        .unwrap();
    wait_until("the monitor plays", || playing(&backend) == ["phones"]);
    assert!(!muted_on_monitor(&engine, &routing, desktop));
    let heard = || {
        routing
            .heard_on_monitor()
            .contains(&NodeRef::Input(desktop))
    };
    assert!(heard(), "the mixer's dot is lit");

    // The headphones become the default: Desktop Audio now records what
    // the monitor plays, and is muted on the Monitor bus.
    backend.set_default("phones");
    wait_until("Desktop Audio muted on the monitor", || {
        muted_on_monitor(&engine, &routing, desktop)
    });
    settle();
    assert!(muted_on_monitor(&engine, &routing, desktop));
    assert!(!heard(), "the mixer's dot is out");
    assert_eq!(playing(&backend), ["phones"]);

    // A lost device closes the output; it plays again when it returns.
    backend.remove_endpoint("phones");
    wait_until("the output closes", || playing(&backend).is_empty());
    backend.add_endpoint(
        "phones",
        "phones",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    wait_until("the output reopens", || playing(&backend) == ["phones"]);
    drop(engine);
    assert!(audio.stop());
}

#[test]
fn the_monitoring_device_choice_lists_the_playback_devices_and_opens_none() {
    let backend = devices();
    let (audio, _routing) = start(&backend);
    let listed: Vec<String> = audio
        .playback_devices()
        .playback_devices()
        .unwrap()
        .into_iter()
        .map(|device| device.endpoint_id)
        .collect();
    assert_eq!(listed, ["speakers", "phones"]);
    assert!(backend.renders().is_empty());
    assert!(audio.stop());

    let none = AppAudio::unavailable(
        super::NoSound::NoDevices,
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: None,
        },
    );
    assert!(none.playback_devices().playback_devices().is_err());
}
