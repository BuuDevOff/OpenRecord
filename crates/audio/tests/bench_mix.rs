//! Cost of mixing one 10 ms block (ADR-0021), in release:
//!
//! ```text
//! cargo test --release -p openrecord-audio --test bench_mix -- --ignored --nocapture
//! ```
//!
//! Four loopback inputs (two at 48 kHz stereo, two at 44.1 kHz stereo
//! that need sample-rate conversion), all with drift correction on as in
//! production (so every input goes through the resampler); a Master bus
//! fed by every input; N stereo tracks, each fed by every input; meters
//! on every node. For N = 1, 2, 6, 8 and 16, three runs of 60,000 blocks
//! (10 minutes of audio) each time only `run_block`: pulling the inputs
//! from their rings, resampling, the graph, the meters. Device delivery
//! and the control thread are not timed.
//!
//! A counting allocator reports the heap in use after warm-up (every
//! thread) and checks that the timed blocks allocate nothing (the
//! benchmark thread). The thread runs at normal priority, not as the
//! engine's mixer thread would: the maximum includes preemptions by the
//! operating system.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind, NodePlan, SourceKey,
    SourcePlan,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{BusId, BusKind, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ChannelLayout, ManualMediaClock, MediaClock, Timestamp};

struct CountingAllocator;

static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);
static TIMED_ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it. Only the benchmark
    // thread's allocations count: the test harness prints from its own.
    static TIMING: Cell<bool> = const { Cell::new(false) };
}

fn timing() -> bool {
    TIMING.try_with(Cell::get).unwrap_or(false)
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches atomics and a const thread-local, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size().cast_signed());
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size().cast_signed());
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count(-layout.size().cast_signed());
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count(new_size.cast_signed() - layout.size().cast_signed());
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

fn count(bytes: isize) {
    LIVE_BYTES.fetch_add(bytes as i64, Ordering::Relaxed);
    if timing() {
        TIMED_ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const BLOCKS: usize = 60_000;
const WARM_UP: usize = 300;
const RUNS: usize = 3;
const TRACKS: [u64; 5] = [1, 2, 6, 8, 16];
const ENDPOINTS: [(&str, u32); 4] = [
    ("a48", 48_000),
    ("b48", 48_000),
    ("c44", 44_100),
    ("d44", 44_100),
];

fn sources() -> Vec<SourcePlan> {
    ENDPOINTS
        .iter()
        .enumerate()
        .map(|(i, (id, _))| SourcePlan {
            key: SourceKey(i as u64 + 1),
            label: (*id).to_owned(),
            endpoint: EndpointSelector::Device(DeviceRef {
                flow: AudioFlow::Render,
                id: AudioEndpointId::new(*id),
                name_hint: None,
            }),
            mode: StreamMode::Loopback,
            gain: 1.0,
            muted: false,
            sync_offset: Duration::ZERO,
        })
        .collect()
}

fn node(key: NodeKey, kind: NodeKind) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout: ChannelLayout::Stereo,
        gain: 0.8,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 0.5,
        muted: false,
        map: None,
    }
}

fn graph(sources: &[SourcePlan], tracks: u64) -> GraphPlan {
    let master = NodeKey::Bus(BusId::from_raw(1000));
    let inputs: Vec<NodeKey> = sources.iter().map(|s| NodeKey::Input(s.key)).collect();
    let mut graph = GraphPlan {
        nodes: inputs.iter().map(|k| node(*k, NodeKind::Input)).collect(),
        connections: inputs.iter().map(|i| link(*i, master)).collect(),
    };
    graph
        .nodes
        .push(node(master, NodeKind::Bus(BusKind::Master)));
    for t in 1..=tracks {
        let track = NodeKey::Track(AudioTrackId::from_raw(t));
        graph.nodes.push(node(track, NodeKind::Track));
        graph
            .connections
            .extend(inputs.iter().map(|i| link(*i, track)));
    }
    graph
}

struct Run {
    micros: Vec<f64>,
    preallocated: u64,
    graph_bytes: u64,
    live_heap: i64,
    allocations: u64,
}

fn run(tracks: u64) -> Run {
    let backend = FakeDeviceBackend::new();
    for (id, rate) in ENDPOINTS {
        backend.add_endpoint(id, id, AudioFlow::Render, default_format(rate, 2));
    }
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(5_000_000_000)).unwrap();
    let (engine, mut driver) = AudioEngine::manual(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .unwrap();
    let sources = sources();
    engine
        .apply(MixPlan {
            graph: Some(graph(&sources, tracks)),
            sources,
            effects: None,
        })
        .unwrap();

    let mut devices: Vec<(FakeStream, SimDevice)> = Vec::new();
    let mut micros = Vec::with_capacity(BLOCKS);
    let mut live_heap = 0;
    let mut iteration = 0;
    while micros.len() < BLOCKS {
        iteration += 1;
        if devices.len() < ENDPOINTS.len() {
            let now = clock.now().ticks;
            for stream in backend.running_streams() {
                if devices.iter().any(|(s, _)| s.same_stream(&stream)) {
                    continue;
                }
                let format = stream.format();
                let tone = 440.0 + 110.0 * f64::from(u32::try_from(devices.len()).unwrap());
                let device = SimDevice::new(
                    format.sample_rate,
                    format.channels,
                    format.sample_rate / 100,
                    now,
                    tone,
                    0.25,
                );
                devices.push((stream, device));
            }
        }
        clock.advance(Duration::from_millis(10));
        let now = clock.now().ticks;
        for (stream, device) in &mut devices {
            while device.next_ready_ns() <= now {
                stream.push(device.next_packet(PacketFlags::NONE));
            }
        }
        if iteration == WARM_UP {
            live_heap = LIVE_BYTES.load(Ordering::Relaxed);
        }
        while driver.next_deadline_ns() <= now {
            let timed = iteration > WARM_UP;
            TIMING.with(|t| t.set(timed));
            let start = Instant::now();
            driver.run_block();
            let elapsed = start.elapsed();
            TIMING.with(|t| t.set(false));
            if timed {
                micros.push(elapsed.as_secs_f64() * 1e6);
            }
        }
        driver.pump_taps();
        driver.control_tick();
    }
    let metrics = engine.metrics();
    for source in &metrics.sources {
        assert!(source.sync.corrected, "{source:?}");
        assert!(source.frames > 0, "{source:?}");
    }
    Run {
        micros,
        preallocated: metrics.preallocated_bytes,
        graph_bytes: metrics.graph.bytes,
        live_heap,
        allocations: TIMED_ALLOCATIONS.swap(0, Ordering::Relaxed),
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

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn mix_cost_per_block() {
    println!(
        "mix cost per 10 ms block, {BLOCKS} blocks per run, 4 inputs (2 at 44.1 kHz), \
         drift correction on, meters on every node"
    );
    println!(
        "| tracks | run | min µs | median µs | p95 µs | max µs | mean µs | % of real time | \
         allocations | preallocated bytes | graph bytes | heap after warm-up |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    for tracks in TRACKS {
        for index in 1..=RUNS {
            let result = run(tracks);
            let mut sorted = result.micros.clone();
            sorted.sort_by(f64::total_cmp);
            #[allow(clippy::cast_precision_loss)]
            let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
            println!(
                "| {tracks} | {index} | {:.2} | {:.2} | {:.2} | {:.1} | {:.2} | {:.3} % | {} | {} | {} | {} |",
                sorted[0],
                percentile(&sorted, 0.5),
                percentile(&sorted, 0.95),
                sorted[sorted.len() - 1],
                mean,
                mean / 10_000.0 * 100.0,
                result.allocations,
                result.preallocated,
                result.graph_bytes,
                result.live_heap
            );
            assert_eq!(result.allocations, 0, "the timed blocks allocate nothing");
        }
    }
}
