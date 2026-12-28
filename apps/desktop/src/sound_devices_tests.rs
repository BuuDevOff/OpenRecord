//! Settings > Audio over the app's engine (ADR-0285): the real engine on
//! the fake device backend, so nothing real is opened.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::{
    AudioFlow, BufferSize, BufferSizeRange, EndpointDetails, NoRealtimeThreads,
};
use openrecord_application::ports::audio_device_settings::buffer_sizes::{
    BufferSizeStore, ChosenBufferSizes, InMemoryBufferSizes,
};
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_audio::AudioEngineConfig;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState, InputKind};
use openrecord_media_core::SystemMediaClock;
use openrecord_storage::JsonAudioPresetCodec;
use openrecord_ui::UiServices;

use super::{AppAudio, AudioEncoders, EngineParts, NoSound};

/// Speakers and a microphone that takes 96 to 960 frames in steps of
/// 48, both fake.
fn devices() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    backend.add_endpoint(
        "microphone",
        "microphone",
        AudioFlow::Capture,
        default_format(48_000, 1),
    );
    backend.set_endpoint_details(
        "microphone",
        &EndpointDetails {
            buffer: Some(BufferSizeRange {
                sample_rate: 48_000,
                min_frames: 96,
                max_frames: 960,
                step_frames: 48,
                default_frames: 480,
            }),
            physical_device: None,
        },
    );
    backend
}

/// The default routing with a microphone added, and its key.
fn routing() -> (Arc<AudioRoutingService>, SourceKey) {
    let mut document = default_document();
    document
        .add_input_command("Microphone", InputKind::DefaultCapture)
        .apply(&mut document)
        .unwrap();
    let microphone = SourceKey(document.inputs.last().unwrap().id.get());
    let service = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
            document,
            presets: Vec::new(),
            effect_presets: Vec::new(),
        })),
        Arc::new(JsonAudioPresetCodec),
    )
    .unwrap();
    (Arc::new(service), microphone)
}

fn encoders() -> AudioEncoders {
    AudioEncoders {
        port: Arc::new(AudioCodecRegistry::new()),
        aac: None,
    }
}

fn parts(backend: &FakeDeviceBackend) -> EngineParts {
    EngineParts {
        config: AudioEngineConfig::default(),
        devices: Arc::new(backend.clone()),
        realtime: Arc::new(NoRealtimeThreads),
        clock: Arc::new(SystemMediaClock::new()),
    }
}

/// The device periods of the microphone streams opened so far, waiting
/// (up to 10 s) for the first.
fn microphone_periods(backend: &FakeDeviceBackend) -> Vec<Duration> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let periods: Vec<Duration> = backend
            .streams()
            .iter()
            .filter(|stream| stream.endpoint().as_str() == "microphone")
            .map(|stream| stream.format().device_period)
            .collect();
        if !periods.is_empty() {
            return periods;
        }
        assert!(Instant::now() < deadline, "the microphone never opened");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Settings > Audio, from what the engine's backend lists to the stream:
/// a game that plays becomes an input and is captured, and nothing is
/// opened before it is added.
#[test]
fn an_application_listed_in_settings_is_captured_once_added() {
    let backend = devices();
    let (routing, _) = routing();
    let audio = AppAudio::start(parts(&backend), Some(Arc::clone(&routing)), encoders());
    audio.engine(Duration::from_secs(10)).unwrap();
    backend.add_application("game.exe", "game:20", default_format(48_000, 2));
    let mut services = UiServices::in_memory();
    audio.hand_devices(&mut services);
    let offers = services.audio_inputs.offers().unwrap();
    assert_eq!(offers.applications.len(), 1);
    let capturing = || {
        backend
            .running_streams()
            .iter()
            .any(|stream| stream.endpoint().as_str() == "game:20")
    };
    assert!(!capturing());
    let game = offers.applications[0].clone();
    routing
        .add_input(game.name.as_deref().unwrap(), game.kind)
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !capturing() {
        assert!(Instant::now() < deadline, "the game was never captured");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(audio.stop());
}

#[test]
fn a_kept_buffer_size_opens_the_microphone_once_at_that_size() {
    let backend = devices();
    let (routing, microphone) = routing();
    let kept = Arc::new(InMemoryBufferSizes::default());
    let size = BufferSize {
        frames: 144,
        sample_rate: 48_000,
    };
    kept.save(&ChosenBufferSizes::from([(microphone, size)]))
        .unwrap();
    let audio = AppAudio::start_keeping(parts(&backend), Some(routing), encoders(), kept, || true);
    assert_eq!(
        microphone_periods(&backend),
        [Duration::from_millis(3)],
        "one open, at the kept size"
    );
    audio.engine(Duration::from_secs(10)).unwrap();
    let report = audio.device_settings().report().unwrap();
    assert_eq!(report.inputs.len(), 2);
    assert_eq!(report.label(microphone), Some("Microphone"));
    assert!(audio.stop());
}

#[test]
fn a_size_chosen_in_settings_reopens_the_microphone_and_is_kept() {
    let backend = devices();
    let (routing, microphone) = routing();
    let kept = Arc::new(InMemoryBufferSizes::default());
    let audio = AppAudio::start_keeping(
        parts(&backend),
        Some(routing),
        encoders(),
        Arc::clone(&kept) as Arc<dyn BufferSizeStore>,
        || true,
    );
    assert_eq!(microphone_periods(&backend), [Duration::from_millis(10)]);
    audio.engine(Duration::from_secs(10)).unwrap();
    let chosen = audio
        .device_settings()
        .set_buffer_size(microphone, Some(240))
        .unwrap();
    assert_eq!(chosen.map(|size| size.frames), Some(240));
    assert_eq!(
        microphone_periods(&backend).last(),
        Some(&Duration::from_millis(5))
    );
    assert_eq!(
        kept.load()
            .unwrap()
            .get(&microphone)
            .map(|size| size.frames),
        Some(240)
    );
    assert!(audio.stop());
}

#[test]
fn without_a_saved_routing_or_an_engine_the_devices_cannot_be_read() {
    let backend = devices();
    let audio = AppAudio::start_keeping(
        parts(&backend),
        None,
        encoders(),
        Arc::new(InMemoryBufferSizes::default()),
        || true,
    );
    assert!(audio.device_settings().report().is_err());
    assert!(audio.stop());
    let none = AppAudio::unavailable(NoSound::NoDevices, encoders());
    assert!(none.device_settings().report().is_err());
}
