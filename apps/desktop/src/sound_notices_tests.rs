//! A device lost while recording, a device gone at the next launch, and no
//! engine at all, from the app's own engine on fake devices to the
//! window's inbox. Nothing real is opened.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};
use openrecord_application::stand_ins::InMemoryKeepAwake;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_audio::AudioEngineConfig;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState, InputKind};
use openrecord_media_core::SystemMediaClock;
use openrecord_storage::JsonAudioPresetCodec;
use openrecord_ui::UiServices;

use super::*;
use crate::recording::{follow_conditions_awake, ArmedRecorder, ConditionWatch};
use crate::sound::{AudioEncoders, EngineParts};

/// A Record control that records nothing.
#[derive(Default)]
struct Record(AtomicBool);

impl Recorder for Record {
    fn status(&self) -> RecorderStatus {
        if self.0.load(Ordering::SeqCst) {
            RecorderStatus::Recording {
                path: PathBuf::from("recording.mkv"),
                recorded: Duration::from_secs(1),
                note: None,
                paused: false,
            }
        } else {
            RecorderStatus::Ready {
                setup: String::new(),
                last: None,
                problem: None,
            }
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        self.0.store(true, Ordering::SeqCst);
        Ok(PathBuf::from("recording.mkv"))
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        unreachable!("no recording here is stopped")
    }

    fn pause(&self) -> Result<(), RecorderError> {
        unreachable!("no recording here is paused")
    }

    fn resume(&self) -> Result<(), RecorderError> {
        unreachable!("no recording here is paused")
    }
}

fn plug_microphone(backend: &FakeDeviceBackend) {
    let format = default_format(48_000, 1);
    backend.add_endpoint("mic", "Studio USB 7", AudioFlow::Capture, format);
}

/// Fake speakers.
fn speakers() -> FakeDeviceBackend {
    let backend = FakeDeviceBackend::new();
    let format = default_format(48_000, 2);
    backend.add_endpoint("speakers", "Speakers", AudioFlow::Render, format);
    backend
}

fn encoders() -> AudioEncoders {
    AudioEncoders {
        port: Arc::new(AudioCodecRegistry::new()),
        aac: None,
    }
}

/// The app's sound on fake devices and what tells what it misses, wired
/// as the app wires them, with a microphone in the saved routing.
struct Rig {
    audio: Arc<AppAudio>,
    inbox: Arc<NotificationInbox>,
    record: ArmedRecorder,
    _watch: ConditionWatch,
}

impl Rig {
    fn new(
        audio: Arc<AppAudio>,
        routing: Arc<AudioRoutingService>,
        silent: SilentStream,
        every: Duration,
    ) -> Self {
        let mut services = UiServices::in_memory();
        let inbox = crate::notices::hand_inbox(&mut services);
        let recorder: Arc<dyn Recorder> = Arc::new(Record::default());
        let sound = sound_watch(
            &audio,
            Some(routing),
            silent,
            Arc::clone(&recorder),
            Arc::clone(&inbox),
        );
        let engine = Arc::clone(&audio);
        let watch = follow_conditions_awake(
            Arc::clone(&recorder),
            Arc::clone(&services.live),
            Box::new(move || {
                let engine = engine.engine(Duration::ZERO).ok()?;
                Some(engine as Arc<dyn AudioEnginePort>)
            }),
            (Some(sound), None),
            Arc::new(InMemoryKeepAwake::default()),
            every,
        );
        Self {
            audio,
            inbox,
            record: ArmedRecorder::new(recorder, watch.arm()),
            _watch: watch,
        }
    }

    fn on(backend: &FakeDeviceBackend) -> Self {
        Self::read_every(crate::recording::CONDITIONS_POLL, backend)
    }

    fn read_every(every: Duration, backend: &FakeDeviceBackend) -> Self {
        let routing = routing();
        let parts = EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(backend.clone()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        };
        let audio = AppAudio::start(parts, Some(Arc::clone(&routing)), encoders());
        audio.engine(Duration::from_secs(30)).unwrap();
        Self::new(Arc::new(audio), routing, Box::new(|| false), every)
    }

    /// What waits for the window.
    fn told(&self) -> String {
        format!("{:?}", self.inbox)
    }

    /// Wait until the window is told `what`.
    fn hears(&self, what: &str) {
        wait_until(what, || self.told().contains(what));
    }
}

fn routing() -> Arc<AudioRoutingService> {
    let mut document = default_document();
    document
        .add_input_command("Voice", InputKind::DefaultCapture)
        .apply(&mut document)
        .unwrap();
    let state = AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    };
    let saved = Arc::new(InMemoryAudioRoutingRepository::with(state));
    Arc::new(AudioRoutingService::open(saved, Arc::new(JsonAudioPresetCodec)).unwrap())
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "never came: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

const MISSING: &str = "InputNews { input: \"Voice\", back: false }";
const BACK: &str = "InputNews { input: \"Voice\", back: true }";

fn captured(backend: &FakeDeviceBackend) -> bool {
    let running = backend.running_streams();
    running.iter().any(|open| open.endpoint().as_str() == "mic")
}

#[test]
fn a_microphone_unplugged_while_recording_is_told_and_so_is_its_return() {
    let backend = speakers();
    plug_microphone(&backend);
    let rig = Rig::on(&backend);
    wait_until("the microphone", || captured(&backend));
    rig.record.start().unwrap();
    backend.remove_endpoint("mic");
    rig.hears(MISSING);
    assert!(!rig.told().contains(BACK));
    plug_microphone(&backend);
    rig.hears(BACK);
    let told = rig.told();
    assert_eq!(told.matches("InputNews").count(), 2, "{told}");
    // Desktop Audio is still there, and no device is named.
    assert!(!told.contains("Desktop") && !told.contains("Studio USB 7"));
    assert!(rig.audio.stop());
}

#[test]
fn a_microphone_gone_since_the_last_launch_is_told_once_recording() {
    let backend = speakers();
    let rig = Rig::on(&backend);
    // The routing keeps the microphone; nothing is said before Record.
    assert!(!rig.told().contains("InputNews"));
    rig.record.start().unwrap();
    rig.hears(MISSING);
    assert!(rig.audio.stop());
}

#[test]
fn a_recording_without_any_sound_is_told() {
    let audio = Arc::new(AppAudio::unavailable(NoSound::EngineFailed, encoders()));
    let every = crate::recording::CONDITIONS_POLL;
    let rig = Rig::new(audio, routing(), Box::new(|| false), every);
    rig.record.start().unwrap();
    rig.hears("Event(NoSound)");
    assert!(!rig.told().contains("InputNews"));
}

#[test]
fn a_recording_in_which_nothing_is_heard_is_told() {
    let backend = speakers();
    plug_microphone(&backend);
    // Its reads come sooner than in the app, which takes 10 seconds.
    let rig = Rig::read_every(Duration::from_millis(10), &backend);
    wait_until("the microphone", || captured(&backend));
    rig.record.start().unwrap();
    // Both devices work, and neither gives a sound.
    rig.hears("Event(NothingHeard)");
    let told = rig.told();
    assert!(!told.contains("NoSound") && !told.contains("InputNews"));
    assert!(rig.audio.stop());
}
