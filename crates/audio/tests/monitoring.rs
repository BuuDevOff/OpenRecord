//! Monitoring latency and feedback prevention, through a manually
//! driven engine over simulated devices of the fake backend
//! (ADR-0113). No real device is opened.
//!
//! - The latency the engine reports for a path to the Monitor bus is
//!   the delay a click measures through it.
//! - A loopback of the monitor device and a microphone of the same
//!   physical device are muted on the Monitor bus only, and the verdict
//!   follows a change of the default device.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, BufferSize, BufferSizeRange, DeviceRef, EndpointDetails,
    EndpointSelector, PacketFlags, PhysicalDeviceId, StreamFormat, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ChainPlan, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan,
    SourceKey, SourcePlan,
};
use openrecord_application::services::audio_plan::monitoring::{
    guard_monitoring, resolve_monitor_output, FeedbackReason,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::signal::goertzel_amplitude;
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_domain::audio_routing::{
    BusId, BusKind, Effect, EffectChain, LimiterSettings, TapPoint,
};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ChannelLayout, ManualMediaClock, MediaClock, Timestamp};

const RATE: u32 = 48_000;
const BLOCK: i64 = 480;
const START_NS: i64 = 10_000_000_000;

const MASTER: BusId = BusId::from_raw(10);
const MONITOR: BusId = BusId::from_raw(11);
const TRACK: AudioTrackId = AudioTrackId::from_raw(1);

/// What a simulated endpoint plays: a sine and an optional click.
struct Signal {
    endpoint: &'static str,
    freq: f64,
    amplitude: f64,
    /// A click of 0.5 at every multiple of this many frames (0: none).
    click_period: u64,
}

struct Harness {
    clock: Arc<ManualMediaClock>,
    backend: FakeDeviceBackend,
    engine: AudioEngine,
    driver: ManualDriver,
    signals: Vec<Signal>,
    devices: Vec<(FakeStream, SimDevice)>,
    seen: usize,
}

fn range(default: u32) -> BufferSizeRange {
    BufferSizeRange {
        sample_rate: RATE,
        min_frames: 128,
        max_frames: 2048,
        step_frames: 32,
        default_frames: default,
    }
}

impl Harness {
    /// A laptop (its speakers, the default render device, and its
    /// microphone are one physical device) and a USB headset, read with
    /// drift correction off: 48 kHz sources pass through bit-exact.
    fn new(signals: Vec<Signal>) -> Self {
        Self::with_drift_correction(signals, false)
    }

    fn with_drift_correction(signals: Vec<Signal>, drift_correction: bool) -> Self {
        let backend = FakeDeviceBackend::new();
        let format = default_format(RATE, 2);
        // The speakers keep a 100 ms shared buffer with a 10 ms period,
        // as WASAPI shared mode does: only the period adds latency.
        let speakers = StreamFormat {
            buffer_frames: RATE / 10,
            ..format
        };
        backend.add_endpoint("speakers", "Speakers", AudioFlow::Render, speakers);
        backend.add_endpoint("headset", "Headset", AudioFlow::Render, format);
        backend.add_endpoint("laptop-mic", "Laptop Mic", AudioFlow::Capture, format);
        for (id, device, buffer) in [
            ("speakers", "laptop", range(480)),
            ("laptop-mic", "laptop", range(480)),
            ("headset", "usb", range(256)),
        ] {
            backend.set_endpoint_details(
                id,
                &EndpointDetails {
                    buffer: Some(buffer),
                    physical_device: Some(PhysicalDeviceId::new(device)),
                },
            );
        }
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(START_NS)).unwrap();
        let config = AudioEngineConfig {
            drift_correction,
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
            engine,
            driver,
            signals,
            devices: Vec::new(),
            seen: 0,
        }
    }

    fn now(&self) -> i64 {
        self.clock.now().ticks
    }

    /// Give every newly started stream a simulated device whose first
    /// frame is captured now.
    fn attach(&mut self) {
        let streams = self.backend.streams();
        if streams.len() == self.seen {
            return;
        }
        self.seen = streams.len();
        self.devices.retain(|(s, _)| s.is_running());
        let now = self.now();
        for stream in streams.iter().filter(|s| s.is_running()) {
            if self.devices.iter().any(|(s, _)| s.same_stream(stream)) {
                continue;
            }
            let signal = self
                .signals
                .iter()
                .find(|s| s.endpoint == stream.endpoint().as_str())
                .expect("a signal for every endpoint read");
            let format = stream.format();
            let mut device = SimDevice::new(
                format.sample_rate,
                format.channels,
                format.sample_rate / 100,
                now,
                signal.freq,
                signal.amplitude,
            );
            if signal.click_period > 0 {
                device = device.with_clicks(signal.click_period, 0.5);
            }
            self.devices.push((stream.clone(), device));
        }
    }

    /// Advance to the next block's deadline, deliver the packets captured
    /// by then and render the block. Returns its pts.
    fn step(&mut self) -> i64 {
        self.attach();
        let deadline = self.driver.next_deadline_ns();
        let now = self.now();
        if deadline > now {
            self.clock
                .advance(Duration::from_nanos(u64::try_from(deadline - now).unwrap()));
        }
        let now = self.now();
        for (stream, device) in &mut self.devices {
            while stream.is_running() && device.next_ready_ns() <= now {
                stream.push(device.next_packet(PacketFlags::NONE));
            }
        }
        let pts = self.driver.run_block();
        self.driver.pump_taps();
        if pts.rem_euclid(5 * BLOCK) == 0 {
            self.driver.control_tick();
        }
        pts
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.step();
        }
    }

    /// Channel 0 of node `key`'s post-fader output in the last block.
    fn left(&self, key: NodeKey) -> Vec<f32> {
        self.driver
            .node_output(key)
            .expect("node in the running graph")
            .channel(0)
            .to_vec()
    }

    /// Channel 0 of the Monitor bus and the track over `blocks` blocks.
    fn record(&mut self, blocks: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut monitor, mut track) = (Vec::new(), Vec::new());
        for _ in 0..blocks {
            self.step();
            monitor.extend(self.left(NodeKey::Bus(MONITOR)));
            track.extend(self.left(NodeKey::Track(TRACK)));
        }
        (monitor, track)
    }
}

fn source(key: u64, label: &str, endpoint: EndpointSelector, mode: StreamMode) -> SourcePlan {
    SourcePlan {
        key: SourceKey(key),
        label: label.into(),
        endpoint,
        mode,
        gain: 1.0,
        muted: false,
        sync_offset: Duration::ZERO,
    }
}

fn device(flow: AudioFlow, id: &str) -> EndpointSelector {
    EndpointSelector::Device(DeviceRef {
        flow,
        id: AudioEndpointId::new(id),
        name_hint: None,
    })
}

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

fn post(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

/// Every source into Master, Master into the track, and the Monitor bus
/// fed by `monitor_feeds`.
fn graph(sources: &[SourcePlan], monitor_feeds: &[NodeKey]) -> GraphPlan {
    let master = NodeKey::Bus(MASTER);
    let monitor = NodeKey::Bus(MONITOR);
    let mut nodes: Vec<NodePlan> = sources
        .iter()
        .map(|s| node(NodeKey::Input(s.key), NodeKind::Input))
        .collect();
    nodes.push(node(master, NodeKind::Bus(BusKind::Master)));
    nodes.push(node(monitor, NodeKind::Bus(BusKind::Monitor)));
    nodes.push(node(NodeKey::Track(TRACK), NodeKind::Track));
    let mut connections: Vec<ConnectionPlan> = sources
        .iter()
        .map(|s| post(NodeKey::Input(s.key), master))
        .collect();
    connections.push(post(master, NodeKey::Track(TRACK)));
    connections.extend(monitor_feeds.iter().map(|from| post(*from, monitor)));
    GraphPlan { nodes, connections }
}

/// Lookahead of the default limiter: 5 ms at 48 kHz.
const LIMITER_FRAMES: u64 = 240;
/// The first click, placed so it leaves the limiter on a block start:
/// the worst case, a sample that waits for its whole block.
const CLICK_FRAME: u64 = 2 * RATE as u64 - LIMITER_FRAMES;

/// Where and when a click captured by the speakers left the Monitor bus.
struct ClickRun {
    harness: Harness,
    graph: GraphPlan,
    output: Option<BufferSize>,
    /// Capture time of the click.
    click_ns: i64,
    /// Sample index (48 kHz grid) of the loudest Monitor sample.
    peak_sample: i64,
    /// Its value.
    peak: f32,
    /// When the block holding it was rendered.
    rendered_ns: i64,
}

/// Desktop audio of the speakers, monitored on the headset (no feedback),
/// through a limiter on its input strip, Master and the Monitor bus; a
/// single click captured at `CLICK_FRAME`.
fn run_click(drift_correction: bool) -> ClickRun {
    let mut harness = Harness::with_drift_correction(
        vec![Signal {
            endpoint: "speakers",
            freq: 1000.0,
            amplitude: 0.0,
            click_period: CLICK_FRAME,
        }],
        drift_correction,
    );
    let sources = vec![source(
        1,
        "Desktop Audio",
        device(AudioFlow::Render, "speakers"),
        StreamMode::Loopback,
    )];
    let input = NodeKey::Input(SourceKey(1));
    let graph = graph(&sources, &[NodeKey::Bus(MASTER)]);
    let mut plan = MixPlan {
        sources,
        graph: Some(graph.clone()),
        effects: Some(vec![ChainPlan {
            key: input,
            chain: EffectChain::of(&[Effect::Limiter(LimiterSettings::default())]),
        }]),
    };
    let output = resolve_monitor_output(
        &harness.backend,
        &device(AudioFlow::Render, "headset"),
        None,
    )
    .unwrap();
    assert_eq!(output.buffer.unwrap().frames, 256);
    assert_eq!(
        guard_monitoring(&harness.backend, &mut plan, MONITOR, &output),
        Ok(Vec::new())
    );
    harness.engine.apply(plan).unwrap();
    assert_eq!(
        harness.engine.effect_chain_latency(input),
        Some(usize::try_from(LIMITER_FRAMES).unwrap())
    );

    // The loudest sample on the Monitor bus up to 100 ms after the click
    // should have left it.
    let click_ns = START_NS + i64::try_from(CLICK_FRAME * 1_000_000_000 / u64::from(RATE)).unwrap();
    let (mut peak_sample, mut peak, mut rendered_ns) = (0, 0.0_f32, 0);
    while harness.now() < click_ns + 100_000_000 {
        let pts = harness.step();
        // The graph reaches the mixer at a block boundary after `apply`.
        let Some(block) = harness.driver.node_output(NodeKey::Bus(MONITOR)) else {
            continue;
        };
        let block = block.channel(0).to_vec();
        for (index, value) in block.iter().enumerate() {
            if value.abs() > peak.abs() {
                peak = *value;
                peak_sample = pts + i64::try_from(index).unwrap();
                rendered_ns = harness.now();
            }
        }
    }
    ClickRun {
        harness,
        graph,
        output: output.buffer,
        click_ns,
        peak_sample,
        peak,
        rendered_ns,
    }
}

/// Grid index of the click once delayed by the limiter: a block start.
fn expected_peak_sample() -> i64 {
    let start = START_NS * i64::from(RATE) / 1_000_000_000;
    start + i64::try_from(CLICK_FRAME + LIMITER_FRAMES).unwrap()
}

#[test]
fn a_click_reaches_the_monitor_after_the_reported_latency() {
    let run = run_click(false);
    // Bit-exact passthrough and a limiter below its ceiling: the click
    // itself, delayed by the lookahead, at the start of its block.
    assert_eq!(run.peak.to_bits(), 0.5_f32.to_bits());
    assert_eq!(run.peak_sample, expected_peak_sample());
    assert_eq!(run.peak_sample.rem_euclid(BLOCK), 0);
    let measured = Duration::from_nanos(u64::try_from(run.rendered_ns - run.click_ns).unwrap());

    let paths = run
        .harness
        .engine
        .monitor_latencies(&run.graph, MONITOR, run.output);
    assert_eq!(paths.len(), 1);
    let path = paths[0];
    assert_eq!(path.source, SourceKey(1));
    // The period, not the 100 ms shared buffer.
    let stream = run.harness.backend.streams()[0].format();
    assert_eq!(stream.buffer_frames, 4800);
    assert_eq!(path.input, Some(Duration::from_millis(10)));
    assert_eq!(path.effects, Duration::from_millis(5));
    assert!(!path.input_late);
    // The engine's 30 ms wait, one 10 ms block and the 5 ms lookahead.
    assert_eq!(measured, Duration::from_millis(45));
    assert_eq!(path.input.unwrap() + path.processing, measured);
    // Plus the headset's 256-frame buffer, which no output plays yet.
    assert_eq!(path.output, Some(Duration::from_nanos(5_333_333)));
    assert_eq!(
        path.total(),
        Some(measured + Duration::from_nanos(5_333_333))
    );
}

#[test]
fn the_drift_corrected_resampler_adds_no_latency_to_the_path() {
    // The default configuration steers every source through the sinc
    // resampler; its delay is compensated in the source's pts.
    let run = run_click(true);
    let offset = run.peak_sample - expected_peak_sample();
    assert!(offset.abs() <= 1, "click {offset} samples off");
    assert!(run.peak.abs() > 0.4, "peak {}", run.peak);
    let paths = run
        .harness
        .engine
        .monitor_latencies(&run.graph, MONITOR, run.output);
    assert_eq!(
        paths[0].input.unwrap() + paths[0].processing,
        Duration::from_millis(45)
    );
}

fn level(samples: &[f32], freq: f64) -> f64 {
    goertzel_amplitude(samples, freq, RATE)
}

/// The speakers play 440 Hz, the laptop microphone hears 1 kHz and the
/// headset plays 2 kHz.
fn tones() -> Vec<Signal> {
    vec![
        Signal {
            endpoint: "speakers",
            freq: 440.0,
            amplitude: 0.5,
            click_period: 0,
        },
        Signal {
            endpoint: "laptop-mic",
            freq: 1000.0,
            amplitude: 0.25,
            click_period: 0,
        },
        Signal {
            endpoint: "headset",
            freq: 2000.0,
            amplitude: 0.25,
            click_period: 0,
        },
    ]
}

/// Desktop audio of the default render device, the laptop microphone
/// and a loopback of the headset, each into Master and the Monitor bus.
fn feedback_plan() -> MixPlan {
    let sources = vec![
        source(
            1,
            "Desktop Audio",
            EndpointSelector::Default(AudioFlow::Render),
            StreamMode::Loopback,
        ),
        source(
            2,
            "Laptop Mic",
            device(AudioFlow::Capture, "laptop-mic"),
            StreamMode::Capture,
        ),
        source(
            3,
            "Headset Audio",
            device(AudioFlow::Render, "headset"),
            StreamMode::Loopback,
        ),
    ];
    let feeds: Vec<NodeKey> = sources.iter().map(|s| NodeKey::Input(s.key)).collect();
    MixPlan {
        graph: Some(graph(&sources, &feeds)),
        sources,
        effects: None,
    }
}

#[test]
fn feedback_sources_are_muted_on_the_monitor_and_follow_the_default_device() {
    let mut harness = Harness::new(tones());
    let unguarded = feedback_plan();
    let monitor_device = EndpointSelector::Default(AudioFlow::Render);

    // Monitoring on the laptop speakers, the default device.
    let output = resolve_monitor_output(&harness.backend, &monitor_device, None).unwrap();
    assert_eq!(output.endpoint.id.as_str(), "speakers");
    let mut plan = unguarded.clone();
    let muted = guard_monitoring(&harness.backend, &mut plan, MONITOR, &output).unwrap();
    let causes: Vec<_> = muted.iter().map(|m| (m.from, m.causes[0].reason)).collect();
    assert_eq!(
        causes,
        vec![
            (
                NodeKey::Input(SourceKey(1)),
                FeedbackReason::LoopbackOfMonitorOutput
            ),
            (
                NodeKey::Input(SourceKey(2)),
                FeedbackReason::SamePhysicalDevice
            ),
        ]
    );
    harness.engine.apply(plan).unwrap();
    harness.run(50);
    let (monitor, track) = harness.record(10);
    assert!(level(&monitor, 440.0) < 1e-6, "{}", level(&monitor, 440.0));
    assert!(level(&monitor, 1000.0) < 1e-6);
    assert!((level(&monitor, 2000.0) - 0.25).abs() < 1e-4);
    // Recording is untouched.
    assert!((level(&track, 440.0) - 0.5).abs() < 1e-4);
    assert!((level(&track, 1000.0) - 0.25).abs() < 1e-4);
    assert!((level(&track, 2000.0) - 0.25).abs() < 1e-4);

    // The headset becomes the default: desktop audio and the monitor
    // both move to it. The guard runs again on the new endpoints.
    harness.backend.set_default("headset");
    harness.run(20);
    let output = resolve_monitor_output(&harness.backend, &monitor_device, None).unwrap();
    assert_eq!(output.endpoint.id.as_str(), "headset");
    let mut plan = unguarded;
    let muted = guard_monitoring(&harness.backend, &mut plan, MONITOR, &output).unwrap();
    let from: Vec<NodeKey> = muted.iter().map(|m| m.from).collect();
    assert_eq!(
        from,
        vec![NodeKey::Input(SourceKey(1)), NodeKey::Input(SourceKey(3))]
    );
    assert!(muted
        .iter()
        .all(|m| m.causes[0].reason == FeedbackReason::LoopbackOfMonitorOutput));
    harness.engine.apply(plan).unwrap();
    harness.run(50);
    let (monitor, track) = harness.record(10);
    // Desktop audio now reads the headset's 2 kHz, which never reaches
    // the monitor; the laptop microphone is safe to hear.
    let desktop = harness.left(NodeKey::Input(SourceKey(1)));
    assert!((level(&desktop, 2000.0) - 0.25).abs() < 1e-4);
    assert!(
        level(&monitor, 2000.0) < 1e-6,
        "{}",
        level(&monitor, 2000.0)
    );
    assert!(level(&monitor, 440.0) < 1e-6);
    assert!((level(&monitor, 1000.0) - 0.25).abs() < 1e-4);
    assert!(level(&track, 440.0) < 1e-6);
    assert!((level(&track, 1000.0) - 0.25).abs() < 1e-4);
}
