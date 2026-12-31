//! A plugin process that listens to the mixer (ADR-0459): the real engine,
//! the real analysis, the real supervisor and the real pipe. The devices
//! are fake and the sound is made by the test.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{plugin_device, EndpointSelector, StreamMode};
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, MixPlan, SourceKey, SourcePlan,
};
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSoundSource, PluginSounds,
};
use openrecord_audio::analysis::{band_edge, Mixer, SoundAnalyser};
use openrecord_audio::plugin_sound::PluginSoundBackend;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_plugins::compatibility::ANALYSIS_HOST_API;
use openrecord_plugins::gate::CapabilityGate;
use openrecord_plugins::lifecycle::{Fault, PluginState};
use openrecord_plugins::process::Launch;
use openrecord_plugins::protocol::{Call, Outcome};
use openrecord_plugins::quota::Quotas;
use openrecord_plugins::supervisor::{CallHandler, Supervisor};

const PLUGIN: &str = env!("CARGO_BIN_EXE_openrecord-plugin-example-listener");
const PATIENCE: Duration = Duration::from_secs(60);

/// A tone of 1,000 Hz at a quarter of full scale, always ready.
#[derive(Debug, Default)]
struct Tone(Mutex<u64>);

impl PluginSounds for Tone {
    fn sources(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn ask(&self, _: &PluginId, _: u32) -> Result<u64, PluginSoundRefusal> {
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

/// What the plugin said.
#[derive(Debug, Default)]
struct Said {
    heard: Vec<String>,
    logs: Vec<String>,
}

impl CallHandler for Said {
    fn call(&mut self, _: &PluginId, call: &Call) -> Outcome {
        if let Call::Store { value, .. } = call {
            self.heard.push(value.clone());
        }
        Outcome::Done
    }

    fn log(&mut self, _: &PluginId, text: &str) {
        self.logs.push(text.to_owned());
    }
}

/// An engine that plays the tone as source 1.
fn playing() -> (Arc<AudioEngine>, MixPlan, SoundAnalyser) {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let devices = PluginSoundBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::new(Tone::default()),
        Arc::clone(&clock),
    );
    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::new(devices),
        Arc::clone(&clock),
        Arc::new(NoRealtimeThreads),
    );
    let engine = Arc::new(engine.unwrap());
    let tone = PluginId::parse("org.example.tone").unwrap();
    let source = SourcePlan {
        key: SourceKey(1),
        label: "Tone".into(),
        endpoint: EndpointSelector::Device(plugin_device(&tone)),
        mode: StreamMode::Capture,
        gain: 1.0,
        muted: false,
        sync_offset: Duration::ZERO,
    };
    assert_eq!(source.mode.flow(), AudioFlow::Capture);
    let sources = vec![source];
    let plan = MixPlan {
        graph: Some(GraphPlan::default_for(&sources)),
        sources,
        effects: None,
    };
    engine.apply(plan.clone()).unwrap();
    let mixer = Mixer {
        engine: Arc::clone(&engine) as Arc<dyn AudioEnginePort>,
        clock,
    };
    let analyser = SoundAnalyser::new(move || Some(mixer.clone()));
    (engine, plan, analyser)
}

fn plugin(
    analyser: &SoundAnalyser,
    args: [&str; 2],
    capabilities: &[Capability],
    host_api: PluginVersion,
) -> Supervisor {
    let manifest = PluginManifest {
        id: PluginId::parse("org.openrecord.example.listener").unwrap(),
        name: "Listener".into(),
        version: PluginVersion::new(1, 0, 0),
        publisher: "Open Record".into(),
        license: "MIT".into(),
        kind: PluginKind::MediaProcess,
        host_api: VersionRange::compatible_with(host_api),
        capabilities: capabilities.to_vec(),
        limits: PluginLimits::DEFAULT,
    };
    let launch = Launch {
        program: PathBuf::from(PLUGIN),
        args: args.map(Into::into).to_vec(),
        working_dir: PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
    };
    let supervisor = Supervisor::new(manifest, capabilities, launch).unwrap();
    let mut supervisor = supervisor.with_analysis(Arc::new(analyser.clone()));
    supervisor.enable().unwrap();
    supervisor
}

const GRANTED: [Capability; 2] = [
    Capability::AudioAnalysis,
    Capability::Storage { quota_bytes: 4_096 },
];

fn poll_until(
    plugin: &mut Supervisor,
    said: &mut Said,
    what: &str,
    done: impl Fn(&Supervisor, &Said) -> bool,
) {
    let deadline = Instant::now() + PATIENCE;
    while !done(plugin, said) {
        assert!(
            Instant::now() < deadline,
            "{what} never came: {:?}, {said:?}",
            plugin.state()
        );
        plugin.poll(said);
        thread::sleep(Duration::from_millis(5));
    }
}

fn ended(analyser: &SoundAnalyser, engine: &AudioEngine) {
    let deadline = Instant::now() + PATIENCE;
    while analyser.is_running() || !engine.metrics().taps.is_empty() {
        assert!(Instant::now() < deadline, "the analysis still runs");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_plugin_hears_a_source_then_its_silence_and_nothing_is_left_after_it() {
    let (engine, mut plan, analyser) = playing();
    let mut said = Said::default();
    let mut plugin = plugin(&analyser, ["input-1", "tell"], &GRANTED, ANALYSIS_HOST_API);
    let band = (0..32).find(|&at| band_edge(at + 1, 32) > 1_000.0).unwrap();
    let tone = format!("5: bands {band} and {band}, 8 points");
    poll_until(&mut plugin, &mut said, "the tone", |_, said| {
        said.heard.last() == Some(&tone)
    });
    plan.sources[0].muted = true;
    engine.apply(plan).unwrap();
    poll_until(&mut plugin, &mut said, "the silence", |_, said| {
        said.heard.last().is_some_and(|heard| heard == "5: silence")
    });
    assert_eq!(said.logs, Vec::<String>::new());
    plugin.disable().unwrap();
    ended(&analyser, &engine);
}

#[test]
fn listening_needs_the_permission_a_sound_and_host_api_0_1_4() {
    let (_engine, _, analyser) = playing();
    let storage = GRANTED[1..].to_vec();
    let before = PluginVersion::new(0, 1, 3);
    for (sound, capabilities, host_api, refusal) in [
        ("", &storage[..], ANALYSIS_HOST_API, "Refused(NotGranted)"),
        ("", &GRANTED, before, "Refused(Invalid)"),
        (
            "Microphone",
            &GRANTED,
            ANALYSIS_HOST_API,
            "Refused(Invalid)",
        ),
    ] {
        let mut said = Said::default();
        let mut plugin = plugin(&analyser, [sound, "tell"], capabilities, host_api);
        poll_until(&mut plugin, &mut said, refusal, |_, said| {
            said.logs == [refusal]
        });
        assert_eq!(plugin.state(), PluginState::Running);
        assert!(!analyser.is_running());
    }
}

#[test]
fn a_plugin_that_never_reads_is_stopped_and_the_mixer_goes_on() {
    let (engine, _, analyser) = playing();
    let mut said = Said::default();
    let plugin = plugin(&analyser, ["", "deaf"], &GRANTED, ANALYSIS_HOST_API);
    let gate = CapabilityGate::new(plugin.manifest(), &GRANTED).unwrap();
    let quotas = Quotas {
        heartbeat_every: Duration::from_millis(20),
        ..Quotas::for_gate(&gate)
    };
    let mut plugin = plugin.with_quotas(quotas);
    poll_until(&mut plugin, &mut said, "the fault", |plugin, _| {
        plugin.activity().last_fault == Some(Fault::Unresponsive)
    });
    plugin.disable().unwrap();
    ended(&analyser, &engine);
    let before = engine.metrics().mixer.blocks;
    thread::sleep(Duration::from_millis(200));
    assert!(engine.metrics().mixer.blocks > before);
}
