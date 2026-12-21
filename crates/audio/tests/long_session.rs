//! A long session rendered offline keeps the heap flat (TASK 6.11).
//!
//! Two sources (48 kHz loopback, 44.1 kHz microphone 80 ppm fast with
//! jittered timestamps), effects on the Master bus, two taps drained every
//! block, meters read every second, routing replaced every few minutes
//! and the microphone unplugged and plugged back every few more. A
//! counting allocator samples the whole process's live heap once per
//! simulated minute; after a baseline taken once every kind of event has
//! happened, the heap may only grow by what the fake backend keeps per
//! stream it ever opened.
//!
//! The default test simulates 6 minutes; three hours run in release:
//!
//! ```text
//! cargo test --release -p openrecord-audio --test long_session -- --ignored --nocapture
//! ```

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

#[path = "support/robust.rs"]
mod robust;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicI64, Ordering};

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, MeterReading, NodeKey, NodeKind, SourceKey, SourceStatus,
    TapConfig, TapId,
};
use openrecord_audio::effects::biquad::{BandParams, FilterKind};
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::compressor::CompressorParams;
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::audio_routing::{BusId, BusKind};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::ChannelLayout;
use robust::{link, node, Harness, Spec, Wave};

struct CountingAllocator;

static LIVE_BYTES: AtomicI64 = AtomicI64::new(0);

fn count(bytes: usize, sign: i64) {
    LIVE_BYTES.fetch_add(
        sign * i64::try_from(bytes).unwrap_or(i64::MAX),
        Ordering::Relaxed,
    );
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches an atomic, which never allocates.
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

const DESK: SourceKey = SourceKey(1);
const MIC: SourceKey = SourceKey(2);
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(100));
const STREAM: DestinationId = DestinationId::from_raw(7);
const BLOCKS_PER_MINUTE: u64 = 6_000;
/// What the fake backend keeps of each stream it ever started (an `Arc`
/// of its shared state, with the endpoint id), generously.
const FAKE_BYTES_PER_STREAM: i64 = 1_024;
/// Allocator noise allowed on top: a few buffers in flight at the
/// moment of a reading (tap frames, a retired graph on its way back).
const SLACK_BYTES: i64 = 64 * 1024;

fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}

/// Variant `k` of the routing: four stereo tracks or three and a mono
/// one, with gains that differ from one variant to the next.
fn routing(k: u64) -> GraphPlan {
    #[allow(clippy::cast_precision_loss)]
    let gain = 0.5 + 0.1 * (k % 5) as f32;
    let mut graph = GraphPlan {
        nodes: vec![
            node(
                NodeKey::Input(DESK),
                NodeKind::Input,
                ChannelLayout::Stereo,
                gain,
            ),
            node(
                NodeKey::Input(MIC),
                NodeKind::Input,
                ChannelLayout::Stereo,
                1.0,
            ),
            node(
                MASTER,
                NodeKind::Bus(BusKind::Master),
                ChannelLayout::Stereo,
                0.9,
            ),
            node(
                NodeKey::Destination(STREAM),
                NodeKind::Destination,
                ChannelLayout::Stereo,
                1.0,
            ),
        ],
        connections: vec![
            link(NodeKey::Input(DESK), MASTER, 1.0),
            link(NodeKey::Input(MIC), MASTER, 1.0),
            link(MASTER, NodeKey::Destination(STREAM), 0.5),
            link(MASTER, track(1), 1.0),
        ],
    };
    for t in 1..=4 {
        let layout = if t == 4 && k % 2 == 1 {
            ChannelLayout::Mono
        } else {
            ChannelLayout::Stereo
        };
        graph
            .nodes
            .push(node(track(t), NodeKind::Track, layout, 1.0));
    }
    graph
        .connections
        .push(link(NodeKey::Input(DESK), track(2), gain));
    graph
        .connections
        .push(link(NodeKey::Input(MIC), track(3), 1.0));
    graph
        .connections
        .push(link(NodeKey::Input(MIC), track(4), 1.0));
    graph
}

struct Plan {
    minutes: u64,
    /// Routing replaced every this many minutes.
    route_every: u64,
    /// Microphone unplugged at minutes `cycle_every·k + cycle_every / 2`,
    /// plugged back 2 s later.
    cycle_every: u64,
    /// Minute of the baseline reading.
    baseline: u64,
}

#[allow(clippy::too_many_lines)]
fn session(plan: &Plan) {
    let specs = [
        Spec::loopback(
            "desk",
            &[Wave::Sine {
                freq: 1000.0,
                amplitude: 0.3,
            }],
        ),
        Spec::capture(
            "mic",
            44_100,
            80.0,
            &[Wave::Sine {
                freq: 440.0,
                amplitude: 0.3,
            }],
        )
        .with_jitter(500_000, 9),
    ];
    let mut h = Harness::new(&AudioEngineConfig::default(), &specs);
    h.keep_retired = false;
    let sources = [specs[0].plan(1), specs[1].plan(2)];
    h.apply(&sources, &routing(0));
    h.engine
        .set_effect_chain(
            MASTER,
            Some(ChainSpec::of(&[
                EffectConfig::eq(&[BandParams::new(FilterKind::Peaking, 900.0, 1.0, 3.0)]),
                EffectConfig::Compressor(CompressorParams::default()),
                EffectConfig::Limiter {
                    lookahead_ms: 5.0,
                    params: LimiterParams::default(),
                },
            ])),
        )
        .unwrap();
    let taps = [
        h.engine
            .open_tap(TapId::Master, TapConfig::default())
            .unwrap(),
        h.engine
            .open_tap(
                TapId::Track(AudioTrackId::from_raw(1)),
                TapConfig::default(),
            )
            .unwrap(),
    ];
    let meters = h.engine.meters();
    let mut readings: Vec<MeterReading> = Vec::with_capacity(64);
    #[allow(clippy::cast_possible_truncation)]
    let mut heap: Vec<(u64, i64, usize)> = Vec::with_capacity(plan.minutes as usize + 1);
    let mut frames = 0_u64;
    let mut route = 0;
    let half = plan.cycle_every * BLOCKS_PER_MINUTE / 2;

    for block in 0..plan.minutes * BLOCKS_PER_MINUTE {
        h.step();
        for tap in &taps {
            while tap.frames.try_recv().is_ok() {
                frames += 1;
            }
        }
        if block % 100 == 0 {
            meters.read(&mut readings);
        }
        let minute = block / BLOCKS_PER_MINUTE;
        let in_minute = block % BLOCKS_PER_MINUTE;
        if in_minute == 0 && minute > 0 && minute.is_multiple_of(plan.route_every) {
            route += 1;
            h.apply(&sources, &routing(route));
        }
        let in_cycle = block % (plan.cycle_every * BLOCKS_PER_MINUTE);
        if in_cycle == half {
            h.backend.remove_endpoint("mic");
        } else if in_cycle == half + 200 {
            h.restore("mic");
        }
        if in_minute == BLOCKS_PER_MINUTE - 1 {
            heap.push((
                minute + 1,
                LIVE_BYTES.load(Ordering::Relaxed),
                h.backend.streams().len(),
            ));
        }
    }

    let metrics = h.engine.metrics();
    let (_, base_bytes, base_streams) = heap
        .iter()
        .copied()
        .find(|(m, _, _)| *m == plan.baseline)
        .unwrap();
    let mut worst = i64::MIN;
    for (minute, bytes, streams) in &heap {
        let allowed = i64::try_from(streams - base_streams.min(*streams)).unwrap()
            * FAKE_BYTES_PER_STREAM
            + SLACK_BYTES;
        if *minute >= plan.baseline {
            worst = worst.max(bytes - base_bytes);
            assert!(
                bytes - base_bytes <= allowed,
                "minute {minute}: {} bytes over the baseline, {allowed} allowed",
                bytes - base_bytes
            );
        }
    }
    let (_, last_bytes, last_streams) = *heap.last().unwrap();
    println!(
        "{} simulated minutes, {} routings, {} streams opened, {frames} tap frames",
        plan.minutes,
        route + 1,
        last_streams
    );
    for (minute, bytes, streams) in heap.iter().step_by(heap.len().div_ceil(12).max(1)) {
        println!("minute {minute:>4}: live heap {bytes:>9} bytes, {streams} streams opened");
    }
    println!(
        "baseline at minute {}: {base_bytes} bytes; at the end {last_bytes} \
         ({:+} bytes, {} more streams kept by the fake backend); worst {worst:+} bytes",
        plan.baseline,
        last_bytes - base_bytes,
        last_streams - base_streams
    );
    println!(
        "engine: preallocated {} bytes, graph {} bytes, {} blocks, {} garbage deferred, \
         {} leaked",
        metrics.preallocated_bytes,
        metrics.graph.bytes,
        metrics.mixer.blocks,
        metrics.mixer.garbage_deferred,
        metrics.mixer.garbage_leaked
    );
    // Each tap delivers every block from the one after it opened.
    let blocks = plan.minutes * BLOCKS_PER_MINUTE;
    assert!(
        frames >= 2 * (blocks - 1) && frames <= 2 * blocks,
        "{frames}"
    );
    assert_eq!(metrics.mixer.garbage_leaked, 0);
    for source in &metrics.sources {
        assert_eq!(source.status, SourceStatus::Running, "{source:?}");
    }
    let mic = metrics.sources.iter().find(|s| s.key == MIC).unwrap();
    assert_eq!(mic.reopens, plan.minutes / plan.cycle_every, "{mic:?}");
}

#[test]
fn six_minutes_with_routing_changes_and_replugs_keep_the_heap_flat() {
    session(&Plan {
        minutes: 6,
        route_every: 1,
        cycle_every: 2,
        baseline: 2,
    });
}

#[test]
#[ignore = "simulates three hours: run in release with --ignored --nocapture"]
fn three_hours_with_routing_changes_and_replugs_keep_the_heap_flat() {
    session(&Plan {
        minutes: 180,
        route_every: 5,
        cycle_every: 10,
        baseline: 12,
    });
}
