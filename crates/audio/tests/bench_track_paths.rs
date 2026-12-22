//! Latency of every path through the engine, against the latency
//! planners, with its CPU and memory, for 1, 2, 6, 8 and 16 tracks
//! (TASK 6.1v). In release, alone on its test thread:
//!
//! ```text
//! cargo test --release -p openrecord-audio --test bench_track_paths -- --ignored --nocapture --test-threads=1
//! ```
//!
//! It prints its tables in Markdown and writes them to
//! `bench_track_paths.md` in Cargo's temporary directory for test
//! targets (the path is printed).
//!
//! **The mix.** Five sources on simulated devices, as in `bench_tracks`
//! (two 48 kHz loopbacks; two 44.1 kHz microphones drifting by +60 and
//! −40 ppm with ±0.5 ms of timestamp jitter; a 48 kHz loopback that
//! clicks every 253.7 ms on its right channel), drift correction on. A
//! Master bus and a Monitor bus, each fed by every source; track 1 records
//! the Master bus; tracks 2 to N are each fed by every source. Effect
//! chains with a latency, as a streamer would set them: the noise
//! suppressor on the first microphone, a limiter with 5 ms of lookahead
//! on the Master bus, a compressor and a limiter with 1 ms of lookahead
//! on every odd track from 3. Meters on every node; a tap on the Monitor
//! bus and on every track, drained after every block.
//!
//! **Paths.** The clicks travel four kinds of path: to the Monitor bus,
//! to track 1 through the Master bus, to a dry track and to a limited
//! track. For each, the benchmark gives:
//!
//! - what the planners compute from the chain latencies the engine
//!   reports: [`plan_latency_compensation`] (ADR-0156) for the latency of
//!   each node once every path into it is aligned, [`LatencyPlan::align`]
//!   for the latency the recorded tracks share, and
//!   [`monitor_path_latencies`] (ADR-0113) for the worst delay from a
//!   sound to the Monitor bus (output buffer excluded). The engine runs
//!   these delays as delay lines (ADR-0200);
//! - where each click lands in its tap block against its true capture
//!   time, in samples: the compensated latency of its node, plus, on a
//!   track, its padding to the recorded tracks' common latency (the
//!   chain latency on the route alone is shown beside it);
//! - its latency from capture to the tap, measured twice. With the
//!   manual driver (the media clock stands still while a block renders)
//!   it is the engine's scheduling alone. With the threaded engine on the
//!   system clock (`AudioEngine::start`, a fake device backend fed in
//!   real time by a feeder thread, mixer at normal priority), it is the
//!   wall-clock delay from a click's capture time to the moment a reader
//!   blocked on the tap channels receives its frame: device packet
//!   delivery, the configured latency, the block, the mixer's wake-ups
//!   and the tap thread's 5 ms period.
//!
//! **Cost.** With the manual driver, `run_block` (the mixer thread's
//! work) is timed alone and with `pump_taps` (the tap thread's); a
//! counting allocator checks that `run_block` allocates nothing and
//! reads the Rust heap the engine, its taps and its simulated devices
//! hold after warm-up (the benchmark's own records are allocated before
//! the baseline). With the threaded engine, the
//! process's CPU time over the measured window, as a share of one core,
//! and its private bytes (Windows; "n/a" elsewhere). The feeder thread is
//! part of that process; its own share is measured alone first.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

#[path = "support/process.rs"]
mod process;
#[path = "support/robust.rs"]
mod robust;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, GraphPlan, MixPlan, NodeKey, NodeKind, SourceKey, SourcePlan,
    TapConfig, TapId,
};
use openrecord_application::ports::capture::CapturedAudioFrame;
use openrecord_application::services::audio_plan::latency::{
    plan_latency_compensation, LatencyPlan, OutputAlignment,
};
use openrecord_application::services::audio_plan::monitoring::monitor_path_latencies;
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::compressor::CompressorParams;
use openrecord_audio::effects::denoise::DenoiseParams;
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{BusId, BusKind};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ChannelLayout, MediaClock, SystemMediaClock};
use robust::{link, node, ns_to_pts, Device, Harness, Spec, Wave};

struct CountingAllocator;

static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);
static TIMED_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static TIMING: Cell<bool> = const { Cell::new(false) };
}

fn count(bytes: usize, sign: i64) {
    LIVE_BYTES.fetch_add(
        sign * i64::try_from(bytes).unwrap_or(i64::MAX),
        Ordering::Relaxed,
    );
    if sign > 0 && TIMING.try_with(Cell::get).unwrap_or(false) {
        TIMED_ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches atomics and a const thread-local, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size(), 1);
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(layout.size(), -1);
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(layout.size(), -1);
        count(new_size, 1);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const TRACKS: [u64; 5] = [1, 2, 6, 8, 16];
const RUNS: usize = 3;
/// A click every 253.7 ms: not a multiple of the 10 ms block, so the
/// clicks fall at every place in a block.
const CLICK_PERIOD_NS: i64 = 253_700_000;
const WARM_UP: usize = 300;
/// Two minutes of audio per manual run.
const MANUAL_BLOCKS: usize = 12_000;
const THREADED_WARM_UP: Duration = Duration::from_secs(2);
const THREADED_RUN: Duration = Duration::from_secs(15);
/// A click reaches every tap at about 0.4, or down to about 0.26 when
/// the drift-correcting resampler puts it between two samples (the
/// threaded engine's clock steers the read position, so that happens
/// there); the four tones together stay under 0.1.
const THRESHOLD: f32 = 0.15;
/// The first microphone, which carries the noise suppressor.
const MIC: SourceKey = SourceKey(3);
/// The source that clicks.
const CLICKS: SourceKey = SourceKey(5);
const SOURCES: u64 = 5;
const MASTER: u64 = 1000;
const MONITOR: u64 = 1001;
/// The configured engine latency (the default).
const ENGINE_LATENCY: Duration = Duration::from_millis(30);
/// The device period of every simulated source.
const DEVICE_PERIOD: Duration = Duration::from_millis(10);

fn master() -> NodeKey {
    NodeKey::Bus(BusId::from_raw(MASTER))
}

fn monitor() -> NodeKey {
    NodeKey::Bus(BusId::from_raw(MONITOR))
}

fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}

/// The kinds of path a click travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    Monitor,
    MasterTrack,
    DryTrack,
    LimitedTrack,
}

impl Path {
    const ALL: [Path; 4] = [
        Path::Monitor,
        Path::MasterTrack,
        Path::DryTrack,
        Path::LimitedTrack,
    ];

    fn label(self) -> &'static str {
        match self {
            Path::Monitor => "Monitor bus",
            Path::MasterTrack => "track 1 (Master bus, limiter 5 ms)",
            Path::DryTrack => "dry track",
            Path::LimitedTrack => "track with compressor + limiter 1 ms",
        }
    }

    fn of_track(id: u64) -> Path {
        match id {
            1 => Path::MasterTrack,
            id if id % 2 == 0 => Path::DryTrack,
            _ => Path::LimitedTrack,
        }
    }

    /// The node a tap of this path reads, for track `id`.
    fn node(self, id: u64) -> NodeKey {
        match self {
            Path::Monitor => monitor(),
            _ => track(id),
        }
    }
}

fn specs() -> Vec<Spec> {
    let tone = |freq| Wave::Sine {
        freq,
        amplitude: 0.05,
    };
    vec![
        Spec::loopback("a48", &[tone(440.0)]),
        Spec::loopback("b48", &[tone(550.0)]),
        Spec::capture("c44", 44_100, 60.0, &[tone(660.0)]).with_jitter(500_000, 3),
        Spec::capture("d44", 44_100, -40.0, &[tone(770.0)]).with_jitter(500_000, 4),
        Spec::loopback(
            "clicks",
            &[
                Wave::Silence,
                Wave::Clicks {
                    period_ns: CLICK_PERIOD_NS,
                    amplitude: 1.0,
                },
            ],
        ),
    ]
}

fn graph(tracks: u64) -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    let inputs: Vec<NodeKey> = (1..=SOURCES)
        .map(|k| NodeKey::Input(SourceKey(k)))
        .collect();
    let mut graph = GraphPlan {
        nodes: inputs
            .iter()
            .map(|k| node(*k, NodeKind::Input, stereo, 1.0))
            .collect(),
        connections: Vec::new(),
    };
    graph
        .nodes
        .push(node(master(), NodeKind::Bus(BusKind::Master), stereo, 0.8));
    graph.nodes.push(node(
        monitor(),
        NodeKind::Bus(BusKind::Monitor),
        stereo,
        1.0,
    ));
    for input in &inputs {
        graph.connections.push(link(*input, master(), 0.5));
        graph.connections.push(link(*input, monitor(), 0.5));
    }
    graph
        .nodes
        .push(node(track(1), NodeKind::Track, stereo, 1.0));
    graph.connections.push(link(master(), track(1), 1.0));
    for t in 2..=tracks {
        graph
            .nodes
            .push(node(track(t), NodeKind::Track, stereo, 0.8));
        graph
            .connections
            .extend(inputs.iter().map(|i| link(*i, track(t), 0.5)));
    }
    graph
}

fn limiter(lookahead_ms: f32) -> EffectConfig {
    EffectConfig::Limiter {
        lookahead_ms,
        params: LimiterParams::default(),
    }
}

/// The effect chains of the mix with `tracks` tracks.
fn chains(tracks: u64) -> Vec<(NodeKey, ChainSpec)> {
    let mut chains = vec![
        (
            NodeKey::Input(MIC),
            ChainSpec::of(&[EffectConfig::Denoise(DenoiseParams::default())]),
        ),
        (master(), ChainSpec::of(&[limiter(5.0)])),
    ];
    for t in (3..=tracks).step_by(2) {
        chains.push((
            track(t),
            ChainSpec::of(&[
                EffectConfig::Compressor(CompressorParams::default()),
                limiter(1.0),
            ]),
        ));
    }
    chains
}

/// Every tap of the mix: the Monitor bus, then every track.
fn taps(tracks: u64) -> Vec<(Path, u64, TapId)> {
    let mut taps = vec![(Path::Monitor, 0, TapId::Bus(BusId::from_raw(MONITOR)))];
    taps.extend((1..=tracks).map(|t| {
        (
            Path::of_track(t),
            t,
            TapId::Track(AudioTrackId::from_raw(t)),
        )
    }));
    taps
}

fn engine_config() -> AudioEngineConfig {
    AudioEngineConfig {
        max_taps: 32,
        latency: ENGINE_LATENCY,
        ..AudioEngineConfig::default()
    }
}

fn sources() -> Vec<SourcePlan> {
    specs()
        .iter()
        .zip(1..)
        .map(|(spec, key)| spec.plan(key))
        .collect()
}

/// Set every chain on `engine`; returns each node's chain latency.
fn set_chains(engine: &AudioEngine, tracks: u64) -> HashMap<NodeKey, usize> {
    chains(tracks)
        .into_iter()
        .map(|(key, spec)| (key, engine.set_effect_chain(key, Some(spec)).unwrap()))
        .collect()
}

/// The largest sum of chain latencies on a route from `from` to `to`,
/// both ends included; `None` when `to` is not reached.
fn route_frames(
    graph: &GraphPlan,
    chain: &HashMap<NodeKey, usize>,
    from: NodeKey,
    to: NodeKey,
) -> Option<usize> {
    let own = chain.get(&from).copied().unwrap_or(0);
    if from == to {
        return Some(own);
    }
    graph
        .connections
        .iter()
        .filter(|c| c.from == from)
        .filter_map(|c| route_frames(graph, chain, c.to, to))
        .max()
        .map(|rest| own + rest)
}

/// What the planners compute for the mix with `tracks` tracks.
struct Planned {
    chain: HashMap<NodeKey, usize>,
    plan: LatencyPlan,
    aligned: OutputAlignment,
    /// Worst delay from a sound to the Monitor bus, output buffer
    /// excluded, for the clicks and for the noise-suppressed microphone.
    monitor_clicks: Duration,
    monitor_mic: Duration,
}

fn planned(tracks: u64, chain: HashMap<NodeKey, usize>) -> Planned {
    let graph = graph(tracks);
    let frames = |key: NodeKey| chain.get(&key).copied().unwrap_or(0);
    let plan = plan_latency_compensation(&graph, &frames).unwrap();
    let outputs: Vec<NodeKey> = (1..=tracks).map(track).collect();
    let aligned = plan.align(&outputs).unwrap();
    let paths = monitor_path_latencies(
        &graph,
        BusId::from_raw(MONITOR),
        &|_| Some(DEVICE_PERIOD),
        &frames,
        ENGINE_LATENCY,
        None,
    );
    let worst = |source: SourceKey| {
        let path = paths.iter().find(|p| p.source == source).unwrap();
        path.input.unwrap_or_default() + path.processing
    };
    Planned {
        monitor_clicks: worst(CLICKS),
        monitor_mic: worst(MIC),
        chain,
        plan,
        aligned,
    }
}

impl Planned {
    /// Chain latency on the clicks' route to `path`'s node: what the
    /// engine added before it ran the compensation delays.
    fn route(&self, tracks: u64, path: Path, id: u64) -> usize {
        route_frames(
            &graph(tracks),
            &self.chain,
            NodeKey::Input(CLICKS),
            path.node(id),
        )
        .unwrap()
    }

    /// Latency of `path`'s node once every path into it is aligned.
    fn compensated(&self, path: Path, id: u64) -> usize {
        self.plan.node(path.node(id)).unwrap().output
    }

    /// Where the engine puts the clicks on `path`: its node's
    /// compensated latency, and a track's padding.
    fn runs(&self, path: Path, id: u64) -> usize {
        match path {
            Path::Monitor => self.compensated(path, id),
            _ => self.compensated(path, id) + self.padding(id),
        }
    }

    /// Padding of track `id` to the recorded tracks' common latency.
    fn padding(&self, id: u64) -> usize {
        self.aligned
            .padding
            .iter()
            .find(|(key, _)| *key == track(id))
            .map_or(0, |(_, frames)| *frames)
    }
}

/// Peak over the threshold in the right channel of a stereo tap frame:
/// (pts, value).
fn peak(frame: &CapturedAudioFrame) -> Option<(i64, f32)> {
    let right = frame
        .frame
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .skip(1)
        .step_by(2)
        .map(|b| f32::from_le_bytes(*b))
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
    (right.1.abs() >= THRESHOLD).then(|| {
        (
            frame.frame.pts.ticks + i64::try_from(right.0).unwrap(),
            right.1.abs(),
        )
    })
}

/// A click seen on one tap: its pts, its level, and the media-clock time
/// it was received.
#[derive(Debug, Clone, Copy)]
struct Seen {
    pts: i64,
    value: f32,
    received_ns: i64,
}

/// Where the clicks of one path landed, and when.
#[derive(Debug, Default, Clone)]
struct Landed {
    /// Place of each click in its tap block against its capture time, in
    /// samples.
    offsets: Vec<f64>,
    /// Capture to reception, in milliseconds.
    latency_ms: Vec<f64>,
}

/// Match the clicks seen on one tap with their true capture times
/// (`captured`, ascending, in nanoseconds).
fn land(seen: &mut [Seen], captured: &[f64], into: &mut Landed) {
    // A click split over two blocks is found twice: keep the larger.
    seen.sort_by_key(|s| s.pts);
    let mut clicks: Vec<Seen> = Vec::new();
    for s in seen.iter().copied() {
        match clicks.last_mut() {
            Some(last) if s.pts - last.pts < 48 => {
                if s.value > last.value {
                    *last = s;
                }
            }
            _ => clicks.push(s),
        }
    }
    for click in clicks {
        #[allow(clippy::cast_precision_loss)]
        let pts = click.pts as f64;
        // The click captured at or before the pts that is nearest to it
        // (chains only delay).
        let index = captured.partition_point(|&ns| ns_to_pts(ns) <= pts + 2.0);
        let Some(&nearest) = index.checked_sub(1).and_then(|i| captured.get(i)) else {
            continue;
        };
        let offset = pts - ns_to_pts(nearest);
        if (-2.0..960.0).contains(&offset) {
            into.offsets.push(offset);
            #[allow(clippy::cast_precision_loss)]
            into.latency_ms
                .push((click.received_ns as f64 - nearest) / 1e6);
        }
    }
}

struct ManualRun {
    planned: Planned,
    mix_us: Vec<f64>,
    total_us: Vec<f64>,
    allocations: u64,
    heap_after_warm_up: i64,
    heap_at_end: i64,
    preallocated: u64,
    graph_bytes: u64,
    landed: Vec<(Path, u64, Landed)>,
}

#[allow(clippy::too_many_lines)]
fn manual_run(tracks: u64, blocks: usize) -> ManualRun {
    // The benchmark's own records come first, so the heap read after
    // warm-up, less this baseline, is the engine's with its simulated
    // devices and taps. One vector per tap, each with room for every
    // click (one per 25.37 blocks): `vec![v; n]` would clone `v` without
    // its capacity, and the growth would show as heap growth.
    let mut seen: Vec<Vec<Seen>> = (0..taps(tracks).len())
        .map(|_| Vec::with_capacity((WARM_UP + blocks) / 20))
        .collect();
    let mut mix_us = Vec::with_capacity(blocks);
    let mut total_us = Vec::with_capacity(blocks);
    let specs = specs();
    let baseline = LIVE_BYTES.load(Ordering::Relaxed);
    let mut h = Harness::new(&engine_config(), &specs);
    h.apply(&sources(), &graph(tracks));
    let chain = set_chains(&h.engine, tracks);
    let tap_config = TapConfig { queue_blocks: 64 };
    let streams: Vec<(Path, u64, AudioTapStream)> = taps(tracks)
        .into_iter()
        .map(|(path, id, tap)| (path, id, h.engine.open_tap(tap, tap_config).unwrap()))
        .collect();
    let mut heap_after_warm_up = 0;
    for iteration in 0..WARM_UP + blocks {
        let timed = iteration >= WARM_UP;
        if iteration == WARM_UP {
            TIMED_ALLOCATIONS.store(0, Ordering::Relaxed);
            heap_after_warm_up = LIVE_BYTES.load(Ordering::Relaxed) - baseline;
        }
        let mut mix = 0.0;
        let mut total = 0.0;
        h.step_with(|driver| {
            TIMING.with(|t| t.set(timed));
            let start = Instant::now();
            let pts = driver.run_block();
            mix = start.elapsed().as_secs_f64() * 1e6;
            TIMING.with(|t| t.set(false));
            driver.pump_taps();
            total = start.elapsed().as_secs_f64() * 1e6;
            pts
        });
        let now = h.clock.now().ticks;
        for ((_, _, stream), seen) in streams.iter().zip(&mut seen) {
            for frame in stream.frames.try_iter() {
                if let Some((pts, value)) = peak(&frame) {
                    seen.push(Seen {
                        pts,
                        value,
                        received_ns: now,
                    });
                }
            }
        }
        if timed {
            mix_us.push(mix);
            total_us.push(total);
        }
    }
    let heap_at_end = LIVE_BYTES.load(Ordering::Relaxed) - baseline;
    let metrics = h.engine.metrics();
    for source in &metrics.sources {
        assert!(source.sync.corrected, "{source:?}");
    }
    let captured = &h.device("clicks").unwrap().clicks[1];
    let landed = streams
        .iter()
        .zip(&mut seen)
        .map(|((path, id, _), seen)| {
            let mut landed = Landed::default();
            land(seen, captured, &mut landed);
            (*path, *id, landed)
        })
        .collect();
    ManualRun {
        planned: planned(tracks, chain),
        mix_us,
        total_us,
        allocations: TIMED_ALLOCATIONS.swap(0, Ordering::Relaxed),
        heap_after_warm_up,
        heap_at_end,
        preallocated: metrics.preallocated_bytes,
        graph_bytes: metrics.graph.bytes,
        landed,
    }
}

struct ThreadedRun {
    landed: Vec<(Path, u64, Landed)>,
    /// Process CPU time over the measured window, as a share of one core.
    cpu_share: Option<f64>,
    private_bytes: Option<u64>,
    blocks: u64,
    late_blocks: u64,
    max_late_us: u64,
    tap_overflows: u64,
}

/// Feed every device of `devices` whose packet is complete at `now`.
fn feed(devices: &mut [(FakeStream, Device)], now: i64) {
    for (stream, device) in devices.iter_mut() {
        while device.next_ready_ns() <= now {
            stream.push(device.next_packet());
        }
    }
}

/// Process CPU share of the feeder thread alone, over `window`: the
/// same devices, their packets dropped.
fn feeder_alone(window: Duration) -> Option<f64> {
    let clock = SystemMediaClock::new();
    let start = clock.now().ticks;
    let mut devices: Vec<Device> = specs()
        .iter()
        .map(|spec| Device::new(spec, default_format(spec.rate, spec.channels), start, start))
        .collect();
    let cpu = process::cpu_time()?;
    let wall = Instant::now();
    while wall.elapsed() < window {
        let now = clock.now().ticks;
        for device in &mut devices {
            while device.next_ready_ns() <= now {
                std::hint::black_box(device.next_packet());
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let used = process::cpu_time()?.saturating_sub(cpu);
    Some(used.as_secs_f64() / wall.elapsed().as_secs_f64())
}

#[allow(clippy::too_many_lines)]
fn threaded_run(tracks: u64, warm_up: Duration, window: Duration) -> ThreadedRun {
    let specs = specs();
    let backend = FakeDeviceBackend::new();
    for spec in &specs {
        backend.add_endpoint(
            spec.endpoint,
            spec.endpoint,
            spec.flow,
            default_format(spec.rate, spec.channels),
        );
    }
    let system = SystemMediaClock::new();
    let clock: Arc<dyn MediaClock> = Arc::new(system);
    let engine = AudioEngine::start(
        &engine_config(),
        Arc::new(backend.clone()),
        Arc::clone(&clock),
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    engine
        .apply(MixPlan {
            sources: sources(),
            graph: Some(graph(tracks)),
            effects: None,
        })
        .unwrap();
    set_chains(&engine, tracks);
    let streams: Vec<(Path, u64, AudioTapStream)> = taps(tracks)
        .into_iter()
        .map(|(path, id, tap)| {
            let stream = engine
                .open_tap(tap, TapConfig { queue_blocks: 64 })
                .unwrap();
            (path, id, stream)
        })
        .collect();
    let origin = clock.now().ticks;
    let mut devices: Vec<_> = backend
        .running_streams()
        .into_iter()
        .map(|stream| {
            let spec = specs
                .iter()
                .find(|s| s.endpoint == stream.endpoint().as_str())
                .unwrap();
            let device = Device::new(spec, stream.format(), origin, origin);
            (stream, device)
        })
        .collect();
    assert_eq!(devices.len(), specs.len());

    let stop = Arc::new(AtomicBool::new(false));
    let feeder = {
        let stop = Arc::clone(&stop);
        let clock = Arc::clone(&clock);
        std::thread::spawn(move || {
            while !stop.load(Ordering::Acquire) {
                feed(&mut devices, clock.now().ticks);
                std::thread::sleep(Duration::from_millis(1));
            }
            devices
        })
    };

    let mut seen: Vec<Vec<Seen>> = vec![Vec::new(); streams.len()];
    let mut select = crossbeam_channel::Select::new();
    for (_, _, stream) in &streams {
        select.recv(&stream.frames);
    }
    let started = Instant::now();
    let mut measuring = None;
    let end = warm_up + window;
    while let Some(remaining) = end.checked_sub(started.elapsed()) {
        if measuring.is_none() && started.elapsed() >= warm_up {
            measuring = Some((
                Instant::now(),
                process::cpu_time(),
                process::private_bytes(),
                clock.now().ticks,
            ));
        }
        let Ok(operation) = select.select_timeout(remaining.min(Duration::from_millis(50))) else {
            continue;
        };
        let index = operation.index();
        let Ok(frame) = operation.recv(&streams[index].2.frames) else {
            continue;
        };
        let received_ns = clock.now().ticks;
        if let Some((pts, value)) = peak(&frame) {
            seen[index].push(Seen {
                pts,
                value,
                received_ns,
            });
        }
    }
    let (since, cpu_before, private_bytes, measured_from) = measuring.unwrap();
    let cpu_share = process::cpu_time().zip(cpu_before).map(|(after, before)| {
        after.saturating_sub(before).as_secs_f64() / since.elapsed().as_secs_f64()
    });
    let metrics = engine.metrics();
    stop.store(true, Ordering::Release);
    let devices = feeder.join().unwrap();
    engine.shutdown();

    let captured: Vec<f64> = devices
        .iter()
        .find(|(stream, _)| stream.endpoint().as_str() == "clicks")
        .map(|(_, device)| device.clicks[1].clone())
        .unwrap();
    let landed = streams
        .iter()
        .zip(&mut seen)
        .map(|((path, id, _), seen)| {
            // Clicks received during the warm-up are left out.
            seen.retain(|s| s.received_ns >= measured_from);
            let mut landed = Landed::default();
            land(seen, &captured, &mut landed);
            (*path, *id, landed)
        })
        .collect();
    ThreadedRun {
        landed,
        cpu_share,
        private_bytes,
        blocks: metrics.mixer.blocks,
        late_blocks: metrics.mixer.late_blocks,
        max_late_us: metrics.mixer.max_late_us,
        tap_overflows: metrics.taps.iter().map(|t| t.overflow_blocks).sum(),
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index]
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    values
}

fn mean(values: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let n = values.len() as f64;
    values.iter().sum::<f64>() / n
}

/// "min to max" of `values`, with `decimals` decimals; one value when
/// they agree.
fn range(values: &[f64], decimals: usize) -> String {
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let low = format!("{low:.decimals$}");
    let high = format!("{high:.decimals$}");
    if low == high {
        low
    } else {
        format!("{low} to {high}")
    }
}

fn samples_ms(frames: usize) -> String {
    #[allow(clippy::cast_precision_loss)]
    let ms = frames as f64 / 48.0;
    format!("{frames} ({ms:.2} ms)")
}

/// Every click of `path` over `runs`, pooled.
fn pooled<'a>(runs: impl Iterator<Item = &'a [(Path, u64, Landed)]>, path: Path) -> Landed {
    let mut all = Landed::default();
    for landed in runs {
        for (p, _, l) in landed {
            if *p == path {
                all.offsets.extend(&l.offsets);
                all.latency_ms.extend(&l.latency_ms);
            }
        }
    }
    all
}

/// The planned figures of the mix with `tracks` tracks.
fn planned_table(out: &mut String, runs: &[(u64, Planned)]) {
    writeln!(
        out,
        "\n| tracks | chain latency: mic, Master, limited track (samples) | recorded tracks aligned to | \
         connection delays, samples | padding of the tracks, samples | delay lines (stereo f32) | \
         Monitor worst: clicks, mic |"
    )
    .unwrap();
    writeln!(out, "|---|---|---|---|---|---|---|").unwrap();
    for (tracks, planned) in runs {
        let padding: usize = planned.aligned.padding.iter().map(|(_, f)| f).sum();
        let delays = planned.plan.total_delay_frames();
        let limited = planned
            .chain
            .get(&track(3))
            .map_or_else(|| "-".to_owned(), ToString::to_string);
        writeln!(
            out,
            "| {tracks} | {}, {}, {limited} | {} | {delays} | {padding} | {} bytes | {:.2} ms, {:.2} ms |",
            planned.chain[&NodeKey::Input(MIC)],
            planned.chain[&master()],
            samples_ms(planned.aligned.latency),
            (delays + padding) * 2 * 4,
            planned.monitor_clicks.as_secs_f64() * 1e3,
            planned.monitor_mic.as_secs_f64() * 1e3,
        )
        .unwrap();
    }
}

#[allow(clippy::too_many_lines)]
fn paths_table(out: &mut String, rows: &[(u64, &Planned, Landed, Landed, Path)]) {
    writeln!(
        out,
        "\n| tracks | path | chains on the route, samples | measured place of the clicks, samples | \
         planned once compensated, samples | planned padding to the recorded tracks | clicks (manual) | \
         manual latency min / median / max ms | clicks (threaded) | threaded latency min / median / p95 / max ms |"
    )
    .unwrap();
    writeln!(out, "|---|---|---|---|---|---|---|---|---|---|").unwrap();
    for (tracks, planned, manual, threaded, path) in rows {
        let id = match path {
            Path::Monitor | Path::MasterTrack => 1,
            Path::DryTrack => 2,
            Path::LimitedTrack => 3,
        };
        let route = planned.route(*tracks, *path, id);
        let compensated = planned.compensated(*path, id);
        let padding = match path {
            Path::Monitor => "not aligned".to_owned(),
            _ => planned.padding(id).to_string(),
        };
        let offsets = sorted(&manual.offsets);
        let offsets = format!("{:.1} to {:.1}", offsets[0], offsets[offsets.len() - 1]);
        let m = sorted(&manual.latency_ms);
        let t = sorted(&threaded.latency_ms);
        let threaded_cell = if t.is_empty() {
            "none".to_owned()
        } else {
            format!(
                "{:.2} / {:.2} / {:.2} / {:.2}",
                t[0],
                percentile(&t, 0.5),
                percentile(&t, 0.95),
                t[t.len() - 1]
            )
        };
        writeln!(
            out,
            "| {tracks} | {} | {route} | {offsets} | {compensated} | {padding} | {} | {:.2} / {:.2} / {:.2} | {} | {threaded_cell} |",
            path.label(),
            m.len(),
            m[0],
            percentile(&m, 0.5),
            m[m.len() - 1],
            t.len(),
        )
        .unwrap();
    }
}

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture --test-threads=1"]
#[allow(clippy::too_many_lines)]
fn latency_per_path_cpu_and_memory_per_track_count() {
    let mut out = String::new();
    writeln!(
        out,
        "Manual driver: {MANUAL_BLOCKS} blocks per run after {WARM_UP} of warm-up. Threaded engine: \
         {} s per run after {} s of warm-up, mixer at normal priority. {RUNS} runs per track count.",
        THREADED_RUN.as_secs(),
        THREADED_WARM_UP.as_secs()
    )
    .unwrap();
    let feeder = feeder_alone(Duration::from_secs(10));
    writeln!(
        out,
        "\nFeeder thread alone (five simulated devices, packets dropped): {} % of one core.",
        process::or_na(feeder.map(|f| format!("{:.2}", f * 100.0)))
    )
    .unwrap();

    let mut cost = String::new();
    writeln!(
        cost,
        "\n| tracks | taps | `run_block` median µs | `run_block` p95 µs | with `pump_taps` median µs | \
         mean, % of real time | allocations in `run_block` | preallocated bytes | graph bytes | \
         engine heap after warm-up | heap growth | threaded: process CPU, % of one core | \
         threaded: net of the feeder | threaded: private bytes | late blocks | tap overflows |"
    )
    .unwrap();
    writeln!(
        cost,
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    )
    .unwrap();
    let mut planned_rows = Vec::new();
    let mut path_rows = Vec::new();
    for tracks in TRACKS {
        let manual: Vec<ManualRun> = (0..RUNS)
            .map(|_| manual_run(tracks, MANUAL_BLOCKS))
            .collect();
        let threaded: Vec<ThreadedRun> = (0..RUNS)
            .map(|_| threaded_run(tracks, THREADED_WARM_UP, THREADED_RUN))
            .collect();
        for run in &manual {
            assert_eq!(run.allocations, 0, "run_block allocates nothing");
        }
        let medians: Vec<f64> = manual
            .iter()
            .map(|r| percentile(&sorted(&r.mix_us), 0.5))
            .collect();
        let p95: Vec<f64> = manual
            .iter()
            .map(|r| percentile(&sorted(&r.mix_us), 0.95))
            .collect();
        let totals: Vec<f64> = manual
            .iter()
            .map(|r| percentile(&sorted(&r.total_us), 0.5))
            .collect();
        let shares: Vec<f64> = manual
            .iter()
            .map(|r| mean(&r.total_us) / 10_000.0 * 100.0)
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let heap: Vec<f64> = manual.iter().map(|r| r.heap_after_warm_up as f64).collect();
        #[allow(clippy::cast_precision_loss)]
        let growth: Vec<f64> = manual
            .iter()
            .map(|r| (r.heap_at_end - r.heap_after_warm_up) as f64)
            .collect();
        let cpu: Vec<f64> = threaded
            .iter()
            .filter_map(|r| r.cpu_share)
            .map(|c| c * 100.0)
            .collect();
        let net: Vec<f64> =
            feeder.map_or_else(Vec::new, |f| cpu.iter().map(|c| c - f * 100.0).collect());
        #[allow(clippy::cast_precision_loss)]
        let private: Vec<f64> = threaded
            .iter()
            .filter_map(|r| r.private_bytes)
            .map(|b| b as f64)
            .collect();
        let or_range = |values: &[f64], decimals| {
            if values.is_empty() {
                "n/a".to_owned()
            } else {
                range(values, decimals)
            }
        };
        let late: Vec<String> = threaded
            .iter()
            .map(|r| {
                format!(
                    "{} of {} (worst {} µs)",
                    r.late_blocks, r.blocks, r.max_late_us
                )
            })
            .collect();
        let overflows: u64 = threaded.iter().map(|r| r.tap_overflows).sum();
        writeln!(
            cost,
            "| {tracks} | {} | {} | {} | {} | {} % | 0 | {} | {} | {} | {} | {} | {} | {} | {} | {overflows} |",
            tracks + 1,
            range(&medians, 1),
            range(&p95, 1),
            range(&totals, 1),
            range(&shares, 2),
            manual[0].preallocated,
            manual[0].graph_bytes,
            range(&heap, 0),
            range(&growth, 0),
            or_range(&cpu, 2),
            or_range(&net, 2),
            or_range(&private, 0),
            late.join("; "),
        )
        .unwrap();
        let runs_manual: Vec<&[(Path, u64, Landed)]> =
            manual.iter().map(|r| r.landed.as_slice()).collect();
        let runs_threaded: Vec<&[(Path, u64, Landed)]> =
            threaded.iter().map(|r| r.landed.as_slice()).collect();
        for path in Path::ALL {
            if !manual[0].landed.iter().any(|(p, _, _)| *p == path) {
                continue;
            }
            let m = pooled(runs_manual.iter().copied(), path);
            let t = pooled(runs_threaded.iter().copied(), path);
            path_rows.push((tracks, path, m, t));
        }
        let first = manual.into_iter().next().unwrap();
        planned_rows.push((tracks, first.planned));
    }

    writeln!(
        out,
        "\n### Latency compensation (planned, run by the engine as delay lines)"
    )
    .unwrap();
    planned_table(&mut out, &planned_rows);
    writeln!(out, "\n### Clicks on every path").unwrap();
    let rows: Vec<(u64, &Planned, Landed, Landed, Path)> = path_rows
        .into_iter()
        .map(|(tracks, path, m, t)| {
            let planned = &planned_rows.iter().find(|(n, _)| *n == tracks).unwrap().1;
            (tracks, planned, m, t, path)
        })
        .collect();
    paths_table(&mut out, &rows);
    writeln!(out, "\n### Cost and memory").unwrap();
    out.push_str(&cost);
    println!("{out}");
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("bench_track_paths.md");
    std::fs::write(&file, &out).unwrap();
    println!("table written to {}", file.display());
}

/// The benchmark's own check, small enough for every test run: with six
/// tracks, every click lands where the compensated chains put it, the
/// planners give the latencies the chains imply, and `run_block`
/// allocates nothing.
#[test]
fn every_path_lands_where_its_chains_put_it() {
    let tracks = 6;
    let run = manual_run(tracks, 800);
    assert_eq!(run.allocations, 0);
    let planned = &run.planned;
    let mic = planned.chain[&NodeKey::Input(MIC)];
    let master_frames = planned.chain[&master()];
    let limited = planned.chain[&track(3)];
    // The noise suppressor is one frame late (its 10 ms frame rounded up
    // to a 512-point FFT); the limiters by their lookahead.
    assert_eq!(mic, 512);
    assert_eq!(master_frames, 240);
    assert_eq!(limited, 48);
    for (path, id, landed) in &run.landed {
        let route = planned.runs(*path, *id);
        assert!(landed.offsets.len() >= 25, "{path:?} {id}: {landed:?}");
        for offset in &landed.offsets {
            #[allow(clippy::cast_precision_loss)]
            let error = offset - route as f64;
            assert!(
                error.abs() <= 2.0,
                "{path:?} {id}: {offset} against {route}"
            );
        }
        // Scheduling: the configured 30 ms plus the rest of the block,
        // plus the chains.
        #[allow(clippy::cast_precision_loss)]
        let chains_ms = route as f64 / 48.0;
        for latency in &landed.latency_ms {
            assert!(
                (30.0 + chains_ms - 0.1..=40.0 + chains_ms + 0.1).contains(latency),
                "{path:?} {id}: {latency} ms"
            );
        }
    }
    // Once compensated, every path into a node is as late as its
    // slowest: the noise-suppressed microphone.
    assert_eq!(planned.compensated(Path::Monitor, 0), mic);
    assert_eq!(planned.compensated(Path::DryTrack, 2), mic);
    assert_eq!(planned.compensated(Path::LimitedTrack, 3), mic + limited);
    assert_eq!(
        planned.compensated(Path::MasterTrack, 1),
        mic + master_frames
    );
    assert_eq!(planned.aligned.latency, mic + master_frames);
    assert_eq!(planned.padding(1), 0);
    assert_eq!(planned.padding(2), master_frames);
    assert_eq!(planned.padding(3), master_frames - limited);
    // The Monitor planner's worst case for the clicks: the engine's 30 ms
    // wait covers the 10 ms device period, then one 10 ms block.
    assert_eq!(planned.monitor_clicks, Duration::from_millis(40));
    assert_eq!(
        planned.monitor_mic,
        Duration::from_millis(40) + Duration::from_nanos(512 * 1_000_000_000 / 48_000)
    );
}

/// The threaded engine delivers every path within a short run.
#[test]
fn the_threaded_engine_delivers_every_path() {
    let run = threaded_run(2, Duration::from_millis(500), Duration::from_secs(2));
    for (path, id, landed) in &run.landed {
        assert!(landed.offsets.len() >= 2, "{path:?} {id}: {landed:?}");
        for latency in &landed.latency_ms {
            assert!(
                (30.0..500.0).contains(latency),
                "{path:?} {id}: {latency} ms"
            );
        }
    }
}
