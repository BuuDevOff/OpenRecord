//! Cost, memory and latency of the engine with 1, 2, 6, 8 and 16 tracks
//! and a tap on each (TASK 6.1v), in release:
//!
//! ```text
//! cargo test --release -p openrecord-audio --test bench_tracks -- --ignored --nocapture
//! ```
//!
//! Five sources on simulated devices (two at 48 kHz, two microphones at
//! 44.1 kHz drifting by +60 and −40 ppm with ±0.5 ms of timestamp
//! jitter, and a 48 kHz source that clicks about once a second on its
//! right channel), drift correction on as in production; a Master bus and N
//! stereo tracks, each fed by every source; meters on every node; a tap
//! on the Master bus and on every track, drained after every block as
//! a recording would.
//!
//! Per block, `run_block` (the mixer thread's work) is timed alone, then
//! with `pump_taps` (the tap thread's work: copying each tapped block
//! into a frame). A counting allocator checks that `run_block` allocates
//! nothing and reads the process's live heap after warm-up and at the
//! end. Latency is measured on the clicks: from the true capture time of
//! a click to the media-clock time its block reached the tap of track 1,
//! and the click's place in that block against its capture time. With
//! the manual driver the media clock does not move while a block is
//! rendered, so that latency is the engine's scheduling (its configured
//! latency, plus up to one block for a sample at the start of its block),
//! not the compute time, which the first columns give. Device delivery and the control pass are not timed.
//! The thread runs at normal priority.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

#[path = "support/robust.rs"]
mod robust;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Instant;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, GraphPlan, NodeKey, NodeKind, SourceKey, TapConfig, TapId,
};
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::audio_routing::{BusId, BusKind};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::{ChannelLayout, MediaClock};
use robust::{link, node, ns_to_pts, Harness, Spec, Wave};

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
/// A click every 1.0037 s: not a multiple of the 10 ms block, so the
/// clicks fall at every place in a block, from its first sample to its
/// last.
const CLICK_PERIOD_NS: i64 = 1_003_700_000;
const RUNS: usize = 3;
const WARM_UP: usize = 300;
/// Five minutes of audio per run.
const BLOCKS: usize = 30_000;
/// A click reaches track 1 at 0.9 · 0.5 · 0.8 = 0.36; the tones stay
/// under 0.1.
const THRESHOLD: f32 = 0.25;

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
                    amplitude: 0.9,
                },
            ],
        ),
    ]
}

fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}

fn graph(sources: u64, tracks: u64) -> GraphPlan {
    let master = NodeKey::Bus(BusId::from_raw(1000));
    let inputs: Vec<NodeKey> = (1..=sources)
        .map(|k| NodeKey::Input(SourceKey(k)))
        .collect();
    let mut graph = GraphPlan {
        nodes: inputs
            .iter()
            .map(|k| node(*k, NodeKind::Input, ChannelLayout::Stereo, 1.0))
            .collect(),
        connections: inputs.iter().map(|i| link(*i, master, 0.5)).collect(),
    };
    graph.nodes.push(node(
        master,
        NodeKind::Bus(BusKind::Master),
        ChannelLayout::Stereo,
        0.8,
    ));
    for t in 1..=tracks {
        graph
            .nodes
            .push(node(track(t), NodeKind::Track, ChannelLayout::Stereo, 0.8));
        graph
            .connections
            .extend(inputs.iter().map(|i| link(*i, track(t), 0.5)));
    }
    graph
}

struct Run {
    mix_us: Vec<f64>,
    total_us: Vec<f64>,
    allocations: u64,
    heap_after_warm_up: i64,
    heap_at_end: i64,
    preallocated: u64,
    graph_bytes: u64,
    /// Capture-to-tap latency of each click, in milliseconds.
    latency_ms: Vec<f64>,
    /// Place of each click in its tap block against its capture time, in
    /// samples.
    alignment: Vec<f64>,
}

/// Peaks over the threshold in the right channel of a stereo tap frame:
/// (pts, value).
fn peaks(
    frame: &openrecord_application::ports::capture::CapturedAudioFrame,
    out: &mut Vec<(i64, f32)>,
) {
    let samples: Vec<f32> = frame
        .frame
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let right: Vec<f32> = samples.iter().skip(1).step_by(2).copied().collect();
    if let Some((n, value)) = right
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    {
        if value.abs() >= THRESHOLD {
            out.push((
                frame.frame.pts.ticks + i64::try_from(n).unwrap(),
                value.abs(),
            ));
        }
    }
}

#[allow(clippy::too_many_lines)]
fn run(tracks: u64) -> Run {
    let specs = specs();
    let config = AudioEngineConfig {
        max_taps: 32,
        ..AudioEngineConfig::default()
    };
    let mut h = Harness::new(&config, &specs);
    let sources: Vec<_> = specs
        .iter()
        .zip(1..)
        .map(|(spec, key)| spec.plan(key))
        .collect();
    h.apply(&sources, &graph(sources.len() as u64, tracks));
    let tap_config = TapConfig { queue_blocks: 64 };
    let first: AudioTapStream = h
        .engine
        .open_tap(TapId::Track(AudioTrackId::from_raw(1)), tap_config)
        .unwrap();
    let mut others: Vec<AudioTapStream> = (2..=tracks)
        .map(|t| {
            h.engine
                .open_tap(TapId::Track(AudioTrackId::from_raw(t)), tap_config)
                .unwrap()
        })
        .collect();
    others.push(h.engine.open_tap(TapId::Master, tap_config).unwrap());

    let mut mix_us = Vec::with_capacity(BLOCKS);
    let mut total_us = Vec::with_capacity(BLOCKS);
    let mut found: Vec<(i64, f32, i64)> = Vec::with_capacity(BLOCKS / 50);
    let mut frame_peaks = Vec::with_capacity(4);
    let mut heap_after_warm_up = 0;
    for iteration in 0..WARM_UP + BLOCKS {
        let timed = iteration >= WARM_UP;
        if iteration == WARM_UP {
            TIMED_ALLOCATIONS.store(0, Ordering::Relaxed);
            heap_after_warm_up = LIVE_BYTES.load(Ordering::Relaxed);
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
        for frame in first.frames.try_iter() {
            frame_peaks.clear();
            peaks(&frame, &mut frame_peaks);
            found.extend(frame_peaks.iter().map(|(pts, v)| (*pts, *v, now)));
        }
        for tap in &others {
            while tap.frames.try_recv().is_ok() {}
        }
        if timed {
            mix_us.push(mix);
            total_us.push(total);
        }
    }
    let heap_at_end = LIVE_BYTES.load(Ordering::Relaxed);
    let metrics = h.engine.metrics();
    for source in &metrics.sources {
        assert!(source.sync.corrected, "{source:?}");
        assert_eq!(source.resyncs, 0, "{source:?}");
    }

    // A click split over two blocks is found twice: keep the larger.
    found.sort_by_key(|f| f.0);
    let mut clicks: Vec<(i64, f32, i64)> = Vec::new();
    for f in found {
        match clicks.last_mut() {
            Some(last) if f.0 - last.0 < 48 => {
                if f.1 > last.1 {
                    *last = f;
                }
            }
            _ => clicks.push(f),
        }
    }
    let captured = &h.device("clicks").unwrap().clicks[1];
    let mut latency_ms = Vec::new();
    let mut alignment = Vec::new();
    for (pts, _, received) in clicks {
        #[allow(clippy::cast_precision_loss)]
        let nearest = captured
            .iter()
            .copied()
            .min_by(|a, b| {
                (ns_to_pts(*a) - pts as f64)
                    .abs()
                    .total_cmp(&(ns_to_pts(*b) - pts as f64).abs())
            })
            .unwrap();
        #[allow(clippy::cast_precision_loss)]
        let offset = pts as f64 - ns_to_pts(nearest);
        if offset.abs() < 480.0 {
            #[allow(clippy::cast_precision_loss)]
            latency_ms.push((received as f64 - nearest) / 1e6);
            alignment.push(offset);
        }
    }
    Run {
        mix_us,
        total_us,
        allocations: TIMED_ALLOCATIONS.swap(0, Ordering::Relaxed),
        heap_after_warm_up,
        heap_at_end,
        preallocated: metrics.preallocated_bytes,
        graph_bytes: metrics.graph.bytes,
        latency_ms,
        alignment,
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

#[test]
#[ignore = "benchmark: run in release with --ignored --nocapture"]
fn engine_cost_memory_and_latency_per_track_count() {
    println!(
        "{BLOCKS} blocks per run after {WARM_UP} of warm-up; 5 sources (2 at 44.1 kHz), drift \
         correction on, a tap on the Master bus and on every track"
    );
    println!(
        "| tracks | run | mix median µs | mix p95 µs | mix max µs | mix + taps median µs | \
         mix + taps p95 µs | mix + taps mean µs | % of real time | allocations in mix | \
         preallocated bytes | graph bytes | heap after warm-up | heap growth | clicks | \
         latency min ms | latency median ms | latency max ms | worst click offset samples |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for tracks in TRACKS {
        for index in 1..=RUNS {
            let result = run(tracks);
            let mix = sorted(&result.mix_us);
            let total = sorted(&result.total_us);
            #[allow(clippy::cast_precision_loss)]
            let mean = total.iter().sum::<f64>() / total.len() as f64;
            let latency = sorted(&result.latency_ms);
            let worst = result.alignment.iter().fold(0.0_f64, |m, a| m.max(a.abs()));
            println!(
                "| {tracks} | {index} | {:.2} | {:.2} | {:.1} | {:.2} | {:.2} | {mean:.2} | \
                 {:.3} % | {} | {} | {} | {} | {:+} | {} | {:.2} | {:.2} | {:.2} | {worst:.2} |",
                percentile(&mix, 0.5),
                percentile(&mix, 0.95),
                mix[mix.len() - 1],
                percentile(&total, 0.5),
                percentile(&total, 0.95),
                mean / 10_000.0 * 100.0,
                result.allocations,
                result.preallocated,
                result.graph_bytes,
                result.heap_after_warm_up,
                result.heap_at_end - result.heap_after_warm_up,
                latency.len(),
                latency[0],
                percentile(&latency, 0.5),
                latency[latency.len() - 1],
            );
            assert_eq!(result.allocations, 0, "run_block allocates nothing");
            assert!(latency.len() >= 290, "{} clicks found", latency.len());
            assert!(worst <= 48.0, "{worst}");
        }
    }
}
