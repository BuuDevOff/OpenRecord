//! An effect plugin in the chains of the mixer (ADR-0449): the template
//! `audio-effect`, packaged, signed, installed and run as a process by the
//! real host, changes the sound of the real engine. The devices are fake
//! and the sound it changes is made by the test.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, TapConfig, TapId,
};
use openrecord_application::ports::plugin_effects::PluginEffects;
use openrecord_application::ports::plugin_host::PluginHostPort;
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSoundSource, PluginSoundState, PluginSounds,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::plugin_catalog::PluginEvents;
use openrecord_audio::plugin_sound::PluginSoundBackend;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{Effect, EffectSlot, InputKind, NodeRef, PluginEffect};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_plugins::host::{HostConfig, PackageHost};
use openrecord_plugins::manifest::Target;
use openrecord_plugins::pack::pack;
use openrecord_plugins::runtime::PluginRuntime;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::{Publisher, TrustStore};

/// How long a test waits for what must come.
const PATIENCE: Duration = Duration::from_secs(60);

/// A tone of 1,000 Hz at a quarter of full scale, always ready.
#[derive(Debug, Default)]
struct Tone(Mutex<u64>);

impl PluginSounds for Tone {
    fn sources(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn ask(&self, _: &PluginId, ms: u32) -> Result<u64, PluginSoundRefusal> {
        assert_eq!(ms, 20);
        let mut asked = self.0.lock().unwrap();
        *asked += 1;
        Ok(*asked)
    }

    fn take(&self, _: &PluginId, _: u64) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        // 20 ms are twenty whole periods: every block is the same.
        let samples = (0..960_u16).map(|frame| {
            let turns = f32::from(frame) / 48.0;
            0.25 * (turns * std::f32::consts::TAU).sin()
        });
        Ok(Some(PluginSoundBlock {
            sample_rate: 48_000,
            channels: 1,
            samples: samples.collect(),
        }))
    }

    fn count_late(&self, _: &PluginId) {}
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[43; 32])
}

/// The runtime of a host that holds the template, installed and off.
fn installed(root: &Path) -> (Arc<PluginRuntime>, PluginId) {
    let description = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../templates/plugins/audio-effect/plugin.json");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_openrecord-plugin-example-audio-effect"));
    let entry = [(Target::current().unwrap(), program)];
    let package = pack(&description, &entry, &root.join("package"), &publisher()).unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Open Record examples".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.openrecord.example.".into()),
        }],
    );
    let config = HostConfig::new(root.join("data"), trust.unwrap())
        .with_realtime(openrecord_audio_devices::default_realtime());
    #[cfg(windows)]
    let config = config.with_launcher(Arc::new(openrecord_platform::SystemPluginLauncher));
    let host = PackageHost::open(config).unwrap();
    let review = host.review(&package).unwrap();
    let plugin = review.manifest.id.clone();
    let capabilities = review.manifest.capabilities.clone();
    host.install(review, &capabilities).unwrap();
    let runtime = PluginRuntime::new(Arc::new(host), Arc::new(PluginEvents::default()));
    (Arc::new(runtime), plugin)
}

struct Rig {
    root: PathBuf,
    runtime: Arc<PluginRuntime>,
    plugin: PluginId,
    /// Kept: dropped, it stops.
    _engine: Arc<AudioEngine>,
    routing: AudioRoutingService,
    tap: AudioTapStream,
}

impl Rig {
    /// The threads are raised and the plugin is confined as the app does.
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("effect-in-the-mixer")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (runtime, plugin) = installed(&root);
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let devices = PluginSoundBackend::new(
            Arc::new(FakeDeviceBackend::new()),
            Arc::new(Tone::default()),
            Arc::clone(&clock),
        );
        let engine = AudioEngine::start(
            &AudioEngineConfig::default(),
            Arc::new(devices),
            clock,
            openrecord_audio_devices::default_realtime(),
        );
        let engine = Arc::new(engine.unwrap());
        engine.set_plugin_effects(Arc::clone(&runtime) as Arc<dyn PluginEffects>);
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        );
        let routing = routing.unwrap();
        routing
            .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
            .unwrap();
        let tone = PluginId::parse("org.example.tone").unwrap();
        routing
            .add_input("Tone", InputKind::of_plugin(&tone))
            .unwrap();
        let tap = engine.open_tap(TapId::Master, TapConfig::default());
        Self {
            root,
            runtime,
            plugin,
            tap: tap.unwrap(),
            _engine: engine,
            routing,
        }
    }

    /// Put the plugin on `node`.
    fn add_to(&self, node: NodeRef) {
        let effect = Effect::Plugin(PluginEffect::new(&self.plugin));
        self.routing
            .add_effect(node, None, EffectSlot::new(effect))
            .unwrap();
    }

    fn known(&self) -> PluginSoundSource {
        self.runtime.effects().remove(0)
    }

    /// Wait until the effect is told to be in `state`: its sound may be heard
    /// just before.
    fn is(&self, state: PluginSoundState) {
        let deadline = Instant::now() + PATIENCE;
        while self.known().state != state {
            assert!(Instant::now() < deadline, "still {:?}", self.known().state);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Wait until the mix is the tone at `level` for 20 ms: a loaded
    /// machine may be late for a block now and then.
    fn hear(&self, level: f64) {
        let mut left: Vec<f32> = Vec::new();
        self.tap.frames.try_iter().for_each(drop);
        let deadline = Instant::now() + PATIENCE;
        loop {
            for frame in self.tap.frames.try_iter() {
                let (samples, _) = frame.frame.data.as_chunks::<4>();
                left.extend(samples.iter().step_by(2).map(|b| f32::from_le_bytes(*b)));
            }
            let mut heard = None;
            while left.len() >= 960 {
                let now = goertzel_amplitude(&left[..960], 1_000.0, 48_000);
                if (now - level).abs() < 0.005 {
                    return;
                }
                heard = Some(now);
                left.drain(..480);
            }
            assert!(Instant::now() < deadline, "{level} never came: {heard:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.runtime.shut_down();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn an_effect_plugin_changes_the_sound_of_the_mixer_while_it_runs() {
    let rig = Rig::new("heard");
    rig.hear(0.25);
    assert_eq!(rig.known().state, PluginSoundState::Off);

    // Off, it leaves the sound as it is; on, it halves it.
    let input = NodeRef::Input(rig.routing.document().inputs.last().unwrap().id);
    rig.add_to(input);
    rig.hear(0.25);
    rig.runtime.set_enabled(&rig.plugin, true).unwrap();
    rig.hear(0.125);
    rig.is(PluginSoundState::Running);

    // In a second place, the same plugin works for both at once.
    let master = NodeRef::Bus(rig.routing.document().master().unwrap().id);
    rig.add_to(master);
    rig.hear(0.062_5);

    // Off again, the sound goes on without it, and comes back with it.
    rig.runtime.set_enabled(&rig.plugin, false).unwrap();
    rig.hear(0.25);
    rig.runtime.set_enabled(&rig.plugin, true).unwrap();
    rig.hear(0.062_5);

    // Taken out of a chain, bypassed in the other.
    rig.routing.remove_effect(master, 0).unwrap();
    rig.hear(0.125);
    rig.routing.set_effect_bypass(input, 0, true).unwrap();
    rig.hear(0.25);
}

/// How often the plugin is late, first on this computer as it is, then with
/// every processor kept busy: `cargo test -p openrecord-plugins --release
/// --test effect_in_the_mixer -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn how_often_a_block_comes_back_too_late() {
    const LONG: Duration = Duration::from_secs(20);
    let rig = Rig::new("late");
    let input = NodeRef::Input(rig.routing.document().inputs.last().unwrap().id);
    rig.add_to(input);
    rig.runtime.set_enabled(&rig.plugin, true).unwrap();
    rig.hear(0.125);
    let count = |what: &str| {
        let before = rig.known().late;
        let end = Instant::now() + LONG;
        while Instant::now() < end {
            rig.tap.frames.try_iter().for_each(drop);
            std::thread::sleep(Duration::from_millis(50));
        }
        let late = rig.known().late - before;
        println!("{what}: {late} of {} blocks late", LONG.as_millis() / 10);
    };
    count("as it is");
    let busy = std::sync::atomic::AtomicBool::new(true);
    let processors = std::thread::available_parallelism().unwrap().get();
    std::thread::scope(|scope| {
        for _ in 0..processors {
            scope.spawn(|| {
                while busy.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
        }
        count("every processor busy");
        busy.store(false, std::sync::atomic::Ordering::Relaxed);
    });
}
