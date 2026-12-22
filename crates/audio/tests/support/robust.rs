//! A manually driven engine over hand-built simulated devices, for the
//! robustness tests (silence, clipping, channel isolation, drift, sample
//! rate changes, disconnections and long sessions).
//!
//! Unlike [`SimDevice`](openrecord_audio::testing::sim_device::SimDevice),
//! every channel of a [`Device`] carries its own [`Wave`], and waves are
//! functions of the media-clock time at which a frame was truly captured,
//! not of the device position. A sine therefore continues in phase when
//! its endpoint is reopened at another sample rate, and the output of a
//! correct engine at pts `p` is the wave at time `p / 48000` s: the ground
//! truth every test compares against.
//!
//! Each test binary pulls this file in with
//! `#[path = "support/robust.rs"] mod robust;`.

#![allow(dead_code)]

use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, InputPacket, PacketFlags,
    StreamFormat, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan, SourceKey,
    SourceMetrics, SourcePlan,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::Rng;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_domain::audio_routing::TapPoint;
use openrecord_media_core::{ChannelLayout, ManualMediaClock, MediaClock, Timestamp};

/// Engine sample rate, as a float.
pub const ENGINE_RATE: f64 = 48_000.0;
/// Frames per engine block.
pub const BLOCK: usize = 480;
/// Frames per engine block, as a pts step.
pub const BLOCK_PTS: i64 = 480;
/// Nanoseconds per second.
pub const SECOND_NS: i64 = 1_000_000_000;
/// Media-clock time of the first block of every harness.
pub const START_NS: i64 = 10 * SECOND_NS;

/// What one channel of a simulated device carries, as a function of the
/// media-clock time its frames were captured at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wave {
    /// Digital silence.
    Silence,
    /// `amplitude · sin(2π · freq · (t − origin))`.
    Sine {
        /// Frequency in hertz.
        freq: f64,
        /// Peak amplitude (1.0 is full scale; more is allowed).
        amplitude: f64,
    },
    /// A sine like [`Wave::Sine`] until `until_s` seconds after the
    /// origin, digital silence after.
    Burst {
        /// Frequency in hertz.
        freq: f64,
        /// Peak amplitude.
        amplitude: f64,
        /// End of the burst, in seconds after the origin.
        until_s: f64,
    },
    /// One frame of `amplitude` at the first frame captured at or after
    /// every multiple of `period_ns` after the origin; silence elsewhere.
    Clicks {
        /// Time between clicks.
        period_ns: i64,
        /// Click amplitude.
        amplitude: f64,
    },
}

impl Wave {
    /// Value of the wave at `seconds` after the origin (clicks excluded).
    #[must_use]
    pub fn sine_at(self, seconds: f64) -> f64 {
        match self {
            Wave::Sine { freq, amplitude } => amplitude * (TAU * freq * seconds).sin(),
            Wave::Burst {
                freq,
                amplitude,
                until_s,
            } if seconds < until_s => amplitude * (TAU * freq * seconds).sin(),
            Wave::Silence | Wave::Burst { .. } | Wave::Clicks { .. } => 0.0,
        }
    }
}

/// How one endpoint behaves when the engine opens it.
#[derive(Debug, Clone)]
pub struct Spec {
    /// Endpoint id (also its name).
    pub endpoint: &'static str,
    /// Render endpoints are read in loopback mode, capture endpoints as
    /// microphones.
    pub flow: AudioFlow,
    /// Initial shared-mode format.
    pub rate: u32,
    /// Initial channel count.
    pub channels: u16,
    /// Wave of channel `c` is `waves[c % waves.len()]`.
    pub waves: Vec<Wave>,
    /// Parts per million the device clock runs fast.
    pub ppm: f64,
    /// Largest error of a reported capture time.
    pub jitter_ns: i64,
    /// Seed of the jitter.
    pub seed: u64,
}

impl Spec {
    /// A 48 kHz stereo render endpoint read in loopback, no drift, no
    /// jitter.
    #[must_use]
    pub fn loopback(endpoint: &'static str, waves: &[Wave]) -> Self {
        Self {
            endpoint,
            flow: AudioFlow::Render,
            rate: 48_000,
            channels: 2,
            waves: waves.to_vec(),
            ppm: 0.0,
            jitter_ns: 0,
            seed: 1,
        }
    }

    /// A capture endpoint (a microphone) at `rate`, drifting by `ppm`.
    #[must_use]
    pub fn capture(endpoint: &'static str, rate: u32, ppm: f64, waves: &[Wave]) -> Self {
        Self {
            endpoint,
            flow: AudioFlow::Capture,
            rate,
            channels: 2,
            waves: waves.to_vec(),
            ppm,
            jitter_ns: 0,
            seed: 1,
        }
    }

    /// The same endpoint at another rate.
    #[must_use]
    pub fn at_rate(mut self, rate: u32) -> Self {
        self.rate = rate;
        self
    }

    /// The same endpoint with reported capture times off by up to
    /// ±`max_ns`, drawn from `seed`.
    #[must_use]
    pub fn with_jitter(mut self, max_ns: i64, seed: u64) -> Self {
        self.jitter_ns = max_ns;
        self.seed = seed;
        self
    }

    /// The source plan that reads this endpoint as source `key`.
    #[must_use]
    pub fn plan(&self, key: u64) -> SourcePlan {
        SourcePlan {
            key: SourceKey(key),
            label: self.endpoint.to_owned(),
            endpoint: EndpointSelector::Device(DeviceRef {
                flow: self.flow,
                id: AudioEndpointId::new(self.endpoint),
                name_hint: None,
            }),
            mode: match self.flow {
                AudioFlow::Render => StreamMode::Loopback,
                AudioFlow::Capture => StreamMode::Capture,
            },
            gain: 1.0,
            muted: false,
            sync_offset: Duration::ZERO,
        }
    }
}

/// One simulated device stream: 10 ms packets of its waves, delivered
/// when its true clock completes them. Allocates nothing after
/// construction except the record of its clicks.
#[derive(Debug)]
pub struct Device {
    rate: u32,
    channels: u16,
    packet_frames: u32,
    start_ns: i64,
    origin_ns: i64,
    position: u64,
    true_rate: f64,
    jitter_ns: i64,
    rng: Rng,
    waves: Vec<Wave>,
    next_click_ns: Vec<f64>,
    buffer: Vec<f32>,
    /// True capture time, in nanoseconds, of every click emitted, per
    /// channel.
    pub clicks: Vec<Vec<f64>>,
}

impl Device {
    /// A device opened at `start_ns` in `format`, whose waves count time
    /// from `origin_ns`.
    #[must_use]
    pub fn new(spec: &Spec, format: StreamFormat, start_ns: i64, origin_ns: i64) -> Self {
        let channels = usize::from(format.channels);
        let packet_frames = format.sample_rate / 100;
        let waves: Vec<Wave> = (0..channels)
            .map(|c| spec.waves[c % spec.waves.len()])
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let next_click_ns = waves
            .iter()
            .map(|wave| match wave {
                Wave::Clicks { period_ns, .. } => {
                    let elapsed = start_ns - origin_ns;
                    let k = elapsed.div_euclid(*period_ns) + 1;
                    (origin_ns + k * period_ns) as f64
                }
                _ => f64::INFINITY,
            })
            .collect();
        Self {
            rate: format.sample_rate,
            channels: format.channels,
            packet_frames,
            start_ns,
            origin_ns,
            position: 0,
            true_rate: f64::from(format.sample_rate) * (1.0 + spec.ppm * 1e-6),
            jitter_ns: spec.jitter_ns,
            rng: Rng::new(spec.seed),
            waves,
            next_click_ns,
            buffer: vec![0.0; packet_frames as usize * channels],
            clicks: vec![Vec::new(); channels],
        }
    }

    /// Device sample rate.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// True media-clock capture time of device frame `position`, in
    /// nanoseconds.
    #[must_use]
    pub fn capture_time(&self, position: u64) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let start = self.start_ns as f64;
        #[allow(clippy::cast_precision_loss)]
        let position = position as f64;
        start + position / self.true_rate * 1e9
    }

    /// Media-clock time at which the next packet is complete.
    #[must_use]
    pub fn next_ready_ns(&self) -> i64 {
        #[allow(clippy::cast_possible_truncation)]
        let ready = self
            .capture_time(self.position + u64::from(self.packet_frames))
            .ceil() as i64;
        ready
    }

    /// The next packet.
    pub fn next_packet(&mut self) -> InputPacket<'_> {
        let channels = usize::from(self.channels);
        #[allow(clippy::cast_precision_loss)]
        let origin = self.origin_ns as f64;
        for i in 0..self.packet_frames as usize {
            let t = self.capture_time(self.position + i as u64);
            let seconds = (t - origin) / 1e9;
            for c in 0..channels {
                let value = match self.waves[c] {
                    Wave::Clicks {
                        period_ns,
                        amplitude,
                    } => {
                        if t >= self.next_click_ns[c] {
                            self.clicks[c].push(t);
                            #[allow(clippy::cast_precision_loss)]
                            let period = period_ns as f64;
                            while self.next_click_ns[c] <= t {
                                self.next_click_ns[c] += period;
                            }
                            amplitude
                        } else {
                            0.0
                        }
                    }
                    wave => wave.sine_at(seconds),
                };
                #[allow(clippy::cast_possible_truncation)]
                let sample = value as f32;
                self.buffer[i * channels + c] = sample;
            }
        }
        let position = self.position;
        self.position += u64::from(self.packet_frames);
        #[allow(clippy::cast_possible_truncation)]
        let reported =
            self.capture_time(position).round() as i64 + self.rng.symmetric(self.jitter_ns);
        InputPacket {
            samples: &self.buffer,
            channels: self.channels,
            frames: self.packet_frames,
            device_position: position,
            capture_time_ns: reported,
            flags: PacketFlags::NONE,
        }
    }
}

/// The engine, its fake backend and the devices behind its open streams.
pub struct Harness {
    /// The media clock, advanced by [`step`](Self::step).
    pub clock: Arc<ManualMediaClock>,
    /// The fake backend; tests remove endpoints or change formats on it.
    pub backend: FakeDeviceBackend,
    /// The engine under test.
    pub engine: AudioEngine,
    /// Its manual driver.
    pub driver: ManualDriver,
    specs: Vec<Spec>,
    devices: Vec<(FakeStream, Device)>,
    /// Every device ever attached, with its endpoint, oldest first, once
    /// its stream is gone (for the click records).
    pub retired: Vec<(&'static str, Device)>,
    seen: usize,
    /// Media-clock time the waves count from.
    pub origin_ns: i64,
    /// Whether device packets are delivered (false: every device is mute,
    /// as if it stalled).
    pub deliver: bool,
    /// Whether devices of ended streams are kept in
    /// [`retired`](Self::retired) (off for memory measurements).
    pub keep_retired: bool,
}

impl Harness {
    /// An engine with `config` over one endpoint per spec; the first
    /// render endpoint is the default output.
    #[must_use]
    pub fn new(config: &AudioEngineConfig, specs: &[Spec]) -> Self {
        Self::new_at(config, specs, START_NS)
    }

    /// Like [`new`](Self::new), with the media clock at `now_ns` when the
    /// engine starts; waves still count from [`START_NS`].
    #[must_use]
    pub fn new_at(config: &AudioEngineConfig, specs: &[Spec], now_ns: i64) -> Self {
        let backend = FakeDeviceBackend::new();
        for spec in specs {
            backend.add_endpoint(
                spec.endpoint,
                spec.endpoint,
                spec.flow,
                default_format(spec.rate, spec.channels),
            );
        }
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(now_ns)).unwrap();
        let (engine, driver) = AudioEngine::manual(
            config,
            Arc::new(backend.clone()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .unwrap();
        Self {
            clock,
            backend,
            engine,
            driver,
            specs: specs.to_vec(),
            devices: Vec::with_capacity(16),
            retired: Vec::new(),
            seen: 0,
            origin_ns: START_NS,
            deliver: true,
            keep_retired: true,
        }
    }

    /// Apply `sources` and `graph`.
    pub fn apply(&self, sources: &[SourcePlan], graph: &GraphPlan) {
        self.engine
            .apply(MixPlan {
                sources: sources.to_vec(),
                graph: Some(graph.clone()),
                effects: None,
            })
            .unwrap();
    }

    /// The spec of `endpoint`.
    #[must_use]
    pub fn spec(&self, endpoint: &str) -> &Spec {
        self.specs
            .iter()
            .find(|s| s.endpoint == endpoint)
            .expect("known endpoint")
    }

    /// Re-add `endpoint` (after a removal) in its spec's format.
    pub fn restore(&self, endpoint: &str) {
        let spec = self.spec(endpoint);
        self.backend.add_endpoint(
            spec.endpoint,
            spec.endpoint,
            spec.flow,
            default_format(spec.rate, spec.channels),
        );
    }

    fn attach(&mut self) {
        let count = self.backend.streams().len();
        if count == self.seen {
            return;
        }
        self.seen = count;
        let mut kept = Vec::with_capacity(16);
        for (stream, device) in self.devices.drain(..) {
            if stream.is_running() {
                kept.push((stream, device));
            } else if self.keep_retired {
                let endpoint = self
                    .specs
                    .iter()
                    .find(|s| s.endpoint == stream.endpoint().as_str())
                    .map_or("", |s| s.endpoint);
                self.retired.push((endpoint, device));
            }
        }
        self.devices = kept;
        let now = self.clock.now().ticks;
        for stream in self.backend.running_streams() {
            if self.devices.iter().any(|(s, _)| s.same_stream(&stream)) {
                continue;
            }
            let Some(spec) = self
                .specs
                .iter()
                .find(|s| s.endpoint == stream.endpoint().as_str())
            else {
                continue;
            };
            let device = Device::new(spec, stream.format(), now, self.origin_ns);
            self.devices.push((stream, device));
        }
    }

    /// The device behind the running stream of `endpoint`.
    #[must_use]
    pub fn device(&self, endpoint: &str) -> Option<&Device> {
        self.devices
            .iter()
            .find(|(s, _)| s.is_running() && s.endpoint().as_str() == endpoint)
            .map(|(_, d)| d)
    }

    /// Advance to the next block deadline, deliver the device packets,
    /// render one block, move tap blocks, and run the control pass every
    /// 50 ms. Returns the block's pts.
    pub fn step(&mut self) -> i64 {
        self.step_with(|driver| {
            let pts = driver.run_block();
            driver.pump_taps();
            pts
        })
    }

    /// Like [`step`](Self::step), with the mixer and tap work (render a
    /// block, move tap blocks; returns the pts) done by `work`, so a
    /// benchmark can time it alone.
    pub fn step_with(&mut self, work: impl FnOnce(&mut ManualDriver) -> i64) -> i64 {
        self.attach();
        let deadline = self.driver.next_deadline_ns();
        let now = self.clock.now().ticks;
        if deadline > now {
            self.clock
                .advance(Duration::from_nanos(u64::try_from(deadline - now).unwrap()));
        }
        let now = self.clock.now().ticks;
        for (stream, device) in &mut self.devices {
            while device.next_ready_ns() <= now {
                let packet = device.next_packet();
                if self.deliver {
                    stream.push(packet);
                }
            }
        }
        let pts = work(&mut self.driver);
        if pts.rem_euclid(5 * BLOCK_PTS) == 0 {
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

    /// Post-fader output of `key` in the last block, planar.
    #[must_use]
    pub fn output(&self, key: NodeKey) -> Vec<Vec<f32>> {
        let planar = self
            .driver
            .node_output(key)
            .expect("node in the running graph");
        (0..planar.channels())
            .map(|c| planar.channel(c).to_vec())
            .collect()
    }

    /// Metrics of source `key`.
    #[must_use]
    pub fn source(&self, key: SourceKey) -> SourceMetrics {
        self.engine
            .metrics()
            .sources
            .into_iter()
            .find(|s| s.key == key)
            .expect("source in the plan")
    }
}

/// A node of `layout` with fader `gain`, unmuted and centred.
#[must_use]
pub fn node(key: NodeKey, kind: NodeKind, layout: ChannelLayout, gain: f32) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout,
        gain,
        muted: false,
        pan: 0.0,
    }
}

/// A post-fader connection of `gain`.
#[must_use]
pub fn link(from: NodeKey, to: NodeKey, gain: f32) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain,
        muted: false,
        map: None,
    }
}

/// Pts of a media-clock time, in fractional 48 kHz samples.
#[must_use]
pub fn ns_to_pts(ns: f64) -> f64 {
    ns * ENGINE_RATE / 1e9
}

/// Media-clock seconds after `origin_ns` of pts `pts`.
#[must_use]
pub fn pts_seconds(pts: i64, origin_ns: i64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let ns = pts as f64 * 1e9 / ENGINE_RATE - origin_ns as f64;
    ns / 1e9
}
