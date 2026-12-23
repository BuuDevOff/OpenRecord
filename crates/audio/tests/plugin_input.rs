//! The sound of a plugin as an input of the routing (ADR-0342), from a
//! plugin that is a fake here: the real one feeds the engine in the
//! app's own tests. No audio device is opened.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::{
    plugin_device, AudioDeviceBackend, AudioDeviceError, AudioInputSink, AudioStreamHandle,
    EndpointSelector, InputPacket, NoRealtimeThreads, PacketFlags, StreamEnd,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, SourceKey, SourceStatus, TapConfig, TapId,
};
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSoundSource, PluginSounds,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::plugin_sound::{PluginSoundBackend, BLOCK_MS, LEAD_BLOCKS};
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::{MediaClock, SystemMediaClock};

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(60);

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[derive(Debug)]
struct State {
    running: bool,
    /// It answers what it is asked.
    answers: bool,
    rate: u32,
    channels: u8,
    /// Frames made so far.
    made: u32,
    number: u64,
    /// Asked and not answered.
    asked: BTreeMap<u64, u32>,
    /// Answered and not taken.
    given: BTreeMap<u64, u32>,
    most_asked: usize,
    late: u64,
}

/// A plugin that gives a tone of 1,000 Hz at a quarter of full scale.
#[derive(Debug)]
struct Tone(Mutex<State>);

impl Tone {
    fn new(rate: u32, channels: u8) -> Arc<Self> {
        Arc::new(Self(Mutex::new(State {
            running: true,
            answers: true,
            rate,
            channels,
            made: 0,
            number: 0,
            asked: BTreeMap::new(),
            given: BTreeMap::new(),
            most_asked: 0,
            late: 0,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.0.lock().unwrap();
        if state.answers {
            let mut answered = std::mem::take(&mut state.asked);
            state.given.append(&mut answered);
        }
        state
    }
}

impl PluginSounds for Tone {
    fn sources(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn ask(&self, plugin: &PluginId, ms: u32) -> Result<u64, PluginSoundRefusal> {
        assert_eq!(*plugin, tone());
        let mut state = self.state();
        if !state.running {
            return Err(PluginSoundRefusal::NotRunning);
        }
        if state.asked.len() >= 8 {
            return Err(PluginSoundRefusal::Behind);
        }
        state.number += 1;
        let number = state.number;
        state.asked.insert(number, ms);
        state.most_asked = state.most_asked.max(state.asked.len());
        Ok(number)
    }

    fn take(
        &self,
        _: &PluginId,
        number: u64,
    ) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        let mut state = self.state();
        if !state.running {
            return Err(PluginSoundRefusal::NotRunning);
        }
        if state.asked.contains_key(&number) {
            return Ok(None);
        }
        let ms = state.given[&number];
        state.given.retain(|given, _| *given > number);
        let frames = state.rate * ms / 1_000;
        let step = std::f64::consts::TAU * 1_000.0 / f64::from(state.rate);
        let samples = (state.made..state.made + frames)
            .flat_map(|frame| {
                #[allow(clippy::cast_possible_truncation)]
                let sample = (0.25 * (f64::from(frame) * step).sin()) as f32;
                std::iter::repeat_n(sample, usize::from(state.channels))
            })
            .collect();
        state.made += frames;
        Ok(Some(PluginSoundBlock {
            sample_rate: state.rate,
            channels: state.channels,
            samples,
        }))
    }

    fn count_late(&self, _: &PluginId) {
        self.state().late += 1;
    }
}

fn tone() -> PluginId {
    PluginId::parse("org.example.tone").unwrap()
}

fn selector() -> EndpointSelector {
    EndpointSelector::Device(plugin_device(&tone()))
}

/// What a sink was given.
#[derive(Debug, Default)]
struct Heard {
    loud: u64,
    silent: u64,
    /// The next position, when every packet followed the one before.
    next: Option<u64>,
    ended: Option<StreamEnd>,
}

#[derive(Debug)]
struct Sink(Arc<Mutex<Heard>>);

impl AudioInputSink for Sink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let mut heard = self.0.lock().unwrap();
        assert_eq!(packet.device_position, heard.next.unwrap_or(0));
        heard.next = Some(packet.device_position + u64::from(packet.frames));
        if packet.flags.contains(PacketFlags::SILENT) {
            assert_eq!(packet.samples, []);
            heard.silent += 1;
        } else {
            let samples = packet.frames as usize * usize::from(packet.channels);
            assert_eq!(packet.samples.len(), samples);
            heard.loud += 1;
        }
    }

    fn on_stream_end(&mut self, end: StreamEnd) {
        self.0.lock().unwrap().ended = Some(end);
    }
}

fn backend(plugin: &Arc<Tone>) -> PluginSoundBackend {
    PluginSoundBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::clone(plugin) as Arc<dyn PluginSounds>,
        Arc::new(SystemMediaClock::new()),
    )
}

/// Open the plugin's sound once it comes.
fn listen(backend: &PluginSoundBackend) -> (Box<dyn AudioStreamHandle>, Arc<Mutex<Heard>>) {
    wait("the sound", || backend.resolve(&selector()).is_ok());
    let heard = Arc::new(Mutex::new(Heard::default()));
    let pending = backend.open_capture(&plugin_device(&tone()).id).unwrap();
    let handle = pending.start(Box::new(Sink(Arc::clone(&heard)))).unwrap();
    (handle, heard)
}

/// A plugin that stops answering costs silence, counted, in a stream that
/// goes on; it is asked for no more than it may have to give.
#[test]
fn a_late_plugin_is_silence_that_is_counted() {
    let plugin = Tone::new(32_000, 2);
    let backend = backend(&plugin);
    let (handle, heard) = listen(&backend);
    assert_eq!(handle.format().sample_rate, 32_000);
    assert_eq!(handle.format().channels, 2);
    wait("the tone", || heard.lock().unwrap().loud > 2);

    let before = plugin.state().late;
    plugin.state().answers = false;
    wait("the silence", || heard.lock().unwrap().silent > 20);
    assert!(plugin.state().late >= before + 20);
    assert!(handle.metrics().silent_packets >= 20);
    assert!(!handle.has_ended());
    assert!(plugin.state().most_asked <= 8);

    plugin.state().answers = true;
    let loud = heard.lock().unwrap().loud;
    wait("the tone again", || heard.lock().unwrap().loud > loud + 5);
    assert!(handle.stop().is_some());
    assert_eq!(heard.lock().unwrap().ended, Some(StreamEnd::Stopped));
    // Nobody listens: it is asked for nothing more.
    wait("the end of the asking", || Arc::strong_count(&plugin) == 2);
}

/// A plugin that is off is a device that is not there, and one that comes
/// back is one again, in whatever format it then has.
#[test]
fn a_plugin_that_stops_is_a_device_that_went() {
    let plugin = Tone::new(48_000, 1);
    plugin.state().running = false;
    let backend = backend(&plugin);
    assert_eq!(
        backend.resolve(&selector()).err(),
        Some(AudioDeviceError::NotFound)
    );
    // No thread asks a plugin that does not run.
    assert_eq!(Arc::strong_count(&plugin), 2);

    plugin.state().running = true;
    let (handle, heard) = listen(&backend);
    plugin.state().running = false;
    wait("the end", || {
        heard.lock().unwrap().ended == Some(StreamEnd::DeviceLost)
    });
    assert!(handle.has_ended());
    assert_eq!(
        backend.resolve(&selector()).err(),
        Some(AudioDeviceError::NotFound)
    );

    plugin.state().running = true;
    let (handle, heard) = listen(&backend);
    assert_eq!(handle.format().channels, 1);
    plugin.state().channels = 2;
    wait("the end of the format", || {
        heard.lock().unwrap().ended == Some(StreamEnd::DeviceLost)
    });
    let (handle, _heard) = listen(&backend);
    assert_eq!(handle.format().channels, 2);
}

/// The engine over `plugin` and devices that are fake, and the routing it
/// plays.
fn engine_and_routing(plugin: &Arc<Tone>) -> (Arc<AudioEngine>, AudioRoutingService) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let devices = PluginSoundBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::clone(plugin) as Arc<dyn PluginSounds>,
        Arc::clone(&clock),
    );
    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::new(devices),
        clock,
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    let engine = Arc::new(engine);
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    )
    .unwrap();
    routing
        .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
        .unwrap();
    (engine, routing)
}

/// Wait until the left of the mix is the tone at `level`, over the last
/// tenth of a second: whole periods of it.
fn hear(tap: &AudioTapStream, level: f64) {
    let mut left = Vec::new();
    wait("the tone in the mix", || {
        for frame in tap.frames.try_iter() {
            let (samples, _) = frame.frame.data.as_chunks::<4>();
            left.extend(samples.iter().step_by(2).map(|b| f32::from_le_bytes(*b)));
        }
        left.len() >= 4_800 && {
            let last = &left[left.len() - 4_800..];
            (goertzel_amplitude(last, 1_000.0, 48_000) - level).abs() < 0.01
        }
    });
}

/// From the routing service to the Master mix of the running engine: the
/// tone keeps its pitch and its level at the engine's own rate, and an
/// input whose plugin goes waits for it.
#[test]
fn a_plugin_input_added_to_the_routing_reaches_the_mix() {
    assert_eq!((BLOCK_MS, LEAD_BLOCKS), (20, 4));
    let plugin = Tone::new(44_100, 1);
    let (engine, routing) = engine_and_routing(&plugin);
    assert_eq!(plugin.state().number, 0, "nothing plays it yet");
    routing
        .add_input("Tone", InputKind::of_plugin(&tone()))
        .unwrap();
    let key = SourceKey(routing.document().inputs[1].id.get());

    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    hear(&tap, 0.25);
    let status = |engine: &AudioEngine| {
        let sources = engine.metrics().sources;
        sources.iter().find(|s| s.key == key).unwrap().status
    };
    assert_eq!(status(&engine), SourceStatus::Running);
    plugin.state().running = false;
    wait("the loss", || status(&engine) == SourceStatus::Reconnecting);
    plugin.state().running = true;
    wait("the return", || status(&engine) == SourceStatus::Running);
    routing
        .remove_input(routing.document().inputs[1].id)
        .unwrap();
    wait("the end of the asking", || {
        let before = plugin.state().number;
        std::thread::sleep(Duration::from_millis(3 * u64::from(BLOCK_MS)));
        plugin.state().number == before
    });
    engine.shutdown();
}

/// The largest block a plugin may give, the slowest rate and an odd layout
/// reach the mix too, folded down as a device's channels are.
#[test]
fn a_plugin_is_heard_in_every_format_it_may_give() {
    let surround = 0.25 * (1.0 + 3.0 * std::f64::consts::FRAC_1_SQRT_2);
    for (rate, channels, level) in [
        (192_000, 8, surround),
        (8_000, 1, 0.25),
        // No standard layout: its first two channels.
        (22_050, 3, 0.25),
    ] {
        let plugin = Tone::new(rate, channels);
        let (engine, routing) = engine_and_routing(&plugin);
        routing
            .add_input("Tone", InputKind::of_plugin(&tone()))
            .unwrap();
        let tap = engine
            .open_tap(TapId::Master, TapConfig::default())
            .unwrap();
        hear(&tap, level);
        engine.shutdown();
    }
}
