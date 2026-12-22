//! A manually driven engine over simulated 48 kHz stereo loopback
//! devices, one block per step.
//!
//! Drift correction is off, so 48 kHz sources pass through bit-exact and
//! every block of a source is exactly the device's samples.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, MixPlan, NodeKey, SourceKey, SourcePlan,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

/// One simulated endpoint: id, sine frequency, amplitude.
pub type Tone = (&'static str, f64, f64);

/// The engine and its simulated devices.
pub struct Rig {
    pub clock: Arc<ManualMediaClock>,
    pub backend: FakeDeviceBackend,
    /// Shared, so an application service can drive it too.
    pub engine: Arc<AudioEngine>,
    pub driver: ManualDriver,
    tones: Vec<Tone>,
    devices: Vec<(FakeStream, SimDevice)>,
    seen: usize,
}

/// A loopback source reading endpoint `endpoint`.
pub fn source(key: u64, endpoint: &str) -> SourcePlan {
    SourcePlan {
        key: SourceKey(key),
        label: endpoint.to_owned(),
        endpoint: EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Render,
            id: AudioEndpointId::new(endpoint),
            name_hint: None,
        }),
        mode: StreamMode::Loopback,
        gain: 1.0,
        muted: false,
        sync_offset: Duration::ZERO,
    }
}

impl Rig {
    /// An engine with one 48 kHz stereo render endpoint per tone; the
    /// first is the default.
    pub fn new(tones: &[Tone]) -> Self {
        let backend = FakeDeviceBackend::new();
        for (id, _, _) in tones {
            backend.add_endpoint(id, id, AudioFlow::Render, default_format(48_000, 2));
        }
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
        let config = AudioEngineConfig {
            drift_correction: false,
            ..AudioEngineConfig::default()
        };
        let (engine, driver) = AudioEngine::manual(
            &config,
            Arc::new(backend.clone()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .unwrap();
        Self {
            clock,
            backend,
            engine: Arc::new(engine),
            driver,
            tones: tones.to_vec(),
            devices: Vec::new(),
            seen: 0,
        }
    }

    /// Apply a plan.
    pub fn apply(&self, sources: &[SourcePlan], graph: &GraphPlan) {
        self.engine
            .apply(MixPlan {
                sources: sources.to_vec(),
                graph: Some(graph.clone()),
                effects: None,
            })
            .unwrap();
    }

    fn attach(&mut self) {
        let streams = self.backend.streams();
        if streams.len() == self.seen {
            return;
        }
        self.seen = streams.len();
        self.devices.retain(|(s, _)| s.is_running());
        let now = self.clock.now().ticks;
        for stream in streams.iter().filter(|s| s.is_running()) {
            if self.devices.iter().any(|(s, _)| s.same_stream(stream)) {
                continue;
            }
            let id = stream.endpoint().as_str().to_owned();
            let (_, freq, amplitude) = self
                .tones
                .iter()
                .find(|(t, _, _)| *t == id)
                .copied()
                .unwrap_or(("", 1000.0, 0.5));
            let format = stream.format();
            let device = SimDevice::new(
                format.sample_rate,
                format.channels,
                format.sample_rate / 100,
                now,
                freq,
                amplitude,
            );
            self.devices.push((stream.clone(), device));
        }
    }

    /// Advance to the next block deadline, deliver the device packets and
    /// render one block. Returns its pts.
    pub fn step(&mut self) -> i64 {
        self.step_with(ManualDriver::run_block)
    }

    /// [`step`](Self::step), with the block rendered by `render`: what
    /// the mixer thread does, which a test can watch on its own.
    pub fn step_with(&mut self, render: impl FnOnce(&mut ManualDriver) -> i64) -> i64 {
        self.attach();
        let deadline = self.driver.next_deadline_ns();
        let now = self.clock.now().ticks;
        if deadline > now {
            self.clock
                .advance(Duration::from_nanos(u64::try_from(deadline - now).unwrap()));
        }
        let now = self.clock.now().ticks;
        for (stream, device) in &mut self.devices {
            if !stream.is_running() {
                continue;
            }
            while device.next_ready_ns() <= now {
                stream.push(device.next_packet(PacketFlags::NONE));
            }
        }
        let pts = render(&mut self.driver);
        self.driver.pump_taps();
        if pts.rem_euclid(480 * 5) == 0 {
            self.driver.control_tick();
        }
        pts
    }

    /// Render `blocks` blocks.
    pub fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.step();
        }
    }

    /// Render until every source of the plan delivers audio (anchored).
    pub fn warm_up(&mut self) {
        self.run(20);
    }

    /// Post-fader output of `key` in the last block, planar.
    pub fn output(&self, key: NodeKey) -> Vec<Vec<f32>> {
        let planar = self
            .driver
            .node_output(key)
            .expect("node in the running graph");
        (0..planar.channels())
            .map(|c| planar.channel(c).to_vec())
            .collect()
    }

    /// Output of every source of `sources` in the last block.
    pub fn source_blocks(&self, sources: &[SourcePlan]) -> Vec<(SourceKey, Vec<Vec<f32>>)> {
        sources
            .iter()
            .filter_map(|s| {
                self.driver
                    .source_output(s.key)
                    .map(|block| (s.key, block.to_vec()))
            })
            .collect()
    }
}
