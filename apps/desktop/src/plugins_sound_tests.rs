//! The sound of a plugin in what the composition root builds (ADR-0342):
//! the example component, installed and turned on through the catalog the
//! Plugins page drives, then added from the list Settings > Audio shows,
//! is heard in the mix of the app's engine. The host, the sandbox and the
//! engine are the real ones; the audio devices are fake, and no process
//! is started.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, MeterTarget, SourceKey, SourceStatus, TapConfig, TapId,
};
use openrecord_application::ports::plugin_sounds::PluginSoundState;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_media_core::SystemMediaClock;
use openrecord_plugins::manifest::{encode, Entry, PackageFile, PackagePath};
use openrecord_plugins::package::write_package;
use openrecord_plugins::signature::SigningKey;
use openrecord_plugins::trust::Publisher;

use super::*;
use crate::sound::{AppAudio, AudioEncoders, EngineParts};

/// A tone of 1,000 Hz at a quarter of full scale, in mono at 44,100 Hz.
const TONE: &str = include_str!("../../../crates/plugins/components/tone.wat");

/// One that fails as soon as it is asked for sound.
const BROKEN: &str = r#"(component
  (core module $M
    (memory (export "memory") 1)
    (func (export "init"))
    (func (export "tick"))
    (func (export "make-sound") (param i32) (result i32) (unreachable)))
  (core instance $m (instantiate $M))
  (func (export "init") (canon lift (core func $m "init")))
  (func (export "tick") (canon lift (core func $m "tick")))
  (func (export "make-sound") (param "ms" u32) (result (tuple u32 u32 (list f32)))
    (canon lift (core func $m "make-sound") (memory (core memory $m "memory")))))"#;

/// How long a test waits before it fails: long, so a loaded machine does
/// not fail it.
const PATIENCE: Duration = Duration::from_secs(120);

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn publisher() -> SigningKey {
    SigningKey::from_seed(&[12; 32])
}

/// `text` as a signed package that asks to provide sound.
fn package(root: &Path, id: &str, name: &str, text: &str) -> PathBuf {
    let component = wat::parse_str(text).unwrap();
    let manifest = PluginManifest {
        id: PluginId::parse(id).unwrap(),
        name: name.into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API_VERSION),
        capabilities: vec![Capability::AudioSource],
        limits: PluginLimits {
            call_budget_ms: 1_000,
            ..PluginLimits::DEFAULT
        },
    };
    let bytes = encode(
        &manifest,
        &Entry::Any(PackagePath::parse("plugin.wasm").unwrap()),
        &[PackageFile::of("plugin.wasm", &component).unwrap()],
    );
    write_package(
        &root.join(id),
        &bytes,
        &[("plugin.wasm", &component)],
        Some(&publisher()),
    )
    .unwrap()
}

/// Wait until the last tenth of a second of the mix is the tone, at its
/// own pitch and level.
fn hear_the_tone(tap: &AudioTapStream) {
    let mut left = Vec::new();
    // What was mixed before does not count.
    tap.frames.try_iter().for_each(drop);
    wait("the tone in the mix", || {
        for frame in tap.frames.try_iter() {
            let (samples, _) = frame.frame.data.as_chunks::<4>();
            left.extend(samples.iter().step_by(2).map(|b| f32::from_le_bytes(*b)));
        }
        left.len() >= 4_800 && {
            let last = &left[left.len() - 4_800..];
            (goertzel_amplitude(last, 1_000.0, 48_000) - 0.25).abs() < 0.01
        }
    });
}

/// A folder of this run, and in it the configuration of an app that
/// trusts the publisher of the packages.
fn folders() -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir()
        .join("openrecord-desktop-plugins-sound")
        .join(std::process::id().to_string());
    let _ = std::fs::remove_dir_all(&root);
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let trust = TrustStore::new(
        None,
        vec![Publisher {
            name: "Test key".into(),
            key: publisher().public_key(),
            id_prefix: Some("org.example.".into()),
        }],
    )
    .unwrap();
    crate::plugins::write_trust(&config, trust.encode());
    (root, config)
}

/// The app's engine, playing `routing` on devices that are fake.
fn app_audio(routing: &Arc<AudioRoutingService>) -> AppAudio {
    AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(FakeDeviceBackend::new()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        },
        Some(Arc::clone(routing)),
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: None,
        },
    )
}

#[test]
fn a_plugin_that_makes_sound_is_heard_in_the_mix_while_it_runs() {
    let _alone = alone();
    let (root, config) = folders();

    // The app starts its engine, then opens its plugins.
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::default()),
        Arc::new(UnavailablePresetCodec),
    );
    let routing = Arc::new(routing.unwrap());
    let audio = app_audio(&routing);
    let engine = audio.engine(PATIENCE).unwrap();
    let mut services = UiServices::in_memory();
    audio.hand_devices(&mut services);
    assert_eq!(services.audio_inputs.offers().unwrap().plugins.len(), 0);
    let (services, running) = with_plugins(services, Some(&config), false);
    show_and_hear(&running, &services);

    // Installed, it is offered although it is off, and asks for no more
    // than its sound.
    let catalog = services.plugins.clone().unwrap();
    for (id, name, text) in [
        ("org.example.tone", "Tone", TONE),
        ("org.example.broken", "Broken", BROKEN),
    ] {
        let review = catalog.review(&package(&root, id, name, text)).unwrap();
        catalog.install(review, &[Capability::AudioSource]).unwrap();
    }
    let state = |plugin: &PluginId| {
        let sources = services.audio_inputs.plugins();
        sources
            .into_iter()
            .find(|source| source.plugin == *plugin)
            .map(|source| source.state)
    };
    let tone = PluginId::parse("org.example.tone").unwrap();
    let broken = PluginId::parse("org.example.broken").unwrap();
    assert_eq!(state(&tone), Some(PluginSoundState::Off));
    let add = |plugin: &PluginId| {
        let offers = services.audio_inputs.offers().unwrap().plugins;
        let kind = InputKind::of_plugin(plugin);
        let offer = offers.into_iter().find(|offer| offer.kind == kind).unwrap();
        routing.add_input(&offer.name.unwrap(), offer.kind).unwrap();
        SourceKey(routing.document().inputs.last().unwrap().id.get())
    };
    let status = |engine: &AudioEngine, key: SourceKey| {
        let sources = engine.metrics().sources;
        let found = sources.iter().find(|source| source.key == key);
        found.map(|source| source.status)
    };
    let key = add(&tone);
    wait("the wait for it", || {
        status(&engine, key) == Some(SourceStatus::Reconnecting)
    });

    // On, it is heard.
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    catalog.enable(&tone).unwrap();
    hear_the_tone(&tap);
    assert_eq!(state(&tone), Some(PluginSoundState::Running));
    assert_eq!(status(&engine, key), Some(SourceStatus::Running));
    // Its strip in the mixer shows its level: -12 dBFS.
    let mut meters = Vec::new();
    wait("its level", || {
        engine.meters().read(&mut meters);
        let target = MeterTarget::Source(key);
        let reading = meters.iter().find(|reading| reading.target == target);
        reading.is_some_and(|reading| (reading.peak_dbfs[0] + 12.0).abs() < 0.5)
    });

    // Another that fails is stopped, and disturbs nothing.
    let failed = add(&broken);
    catalog.enable(&broken).unwrap();
    wait("the fault", || {
        state(&broken) == Some(PluginSoundState::Stopped)
    });
    assert_ne!(status(&engine, failed), Some(SourceStatus::Running));
    hear_the_tone(&tap);

    // Off, its input stays and waits; on again, it is heard again.
    catalog.disable(&tone).unwrap();
    wait("the loss", || {
        status(&engine, key) == Some(SourceStatus::Reconnecting)
    });
    assert_eq!(state(&tone), Some(PluginSoundState::Off));
    catalog.enable(&tone).unwrap();
    hear_the_tone(&tap);

    // Removed, its input stays too, and says that nothing provides it.
    catalog.uninstall(&tone, false).unwrap();
    wait("the loss for good", || {
        status(&engine, key) == Some(SourceStatus::Reconnecting)
    });
    assert_eq!(state(&tone), None);
    assert_eq!(routing.document().inputs.len(), 3);

    drop(running);
    assert!(audio.stop());
    let _ = std::fs::remove_dir_all(&root);
}
