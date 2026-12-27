//! The latency compensation delay lines, channel splitters and mergers,
//! a sidechain input and a conditional node allocate and free nothing on
//! the mixer thread (ADR-0019, ADR-0200), while plans change their delays
//! (a new graph that takes over the lines it keeps) and conditions
//! open and close gates (parameters only).
//!
//! A counting global allocator records what a thread does while it is
//! "armed"; the test arms itself only around the block render, which is
//! what the mixer thread runs.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, RoutingCondition,
    SourceKey,
};
use openrecord_audio::effects::chain::{ChainSpec, EffectConfig};
use openrecord_audio::effects::compressor::CompressorParams;
use openrecord_audio::effects::limiter::LimiterParams;
use openrecord_domain::audio_routing::{BusId, BusKind, ChannelRoute, ProcessorId, TapPoint};
use openrecord_domain::ids::AudioTrackId;
use openrecord_media_core::ChannelLayout;
use support::rig::{source, Rig};

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Const-initialised and without a destructor: reading it never
    // allocates, so the allocator can consult it.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn armed() -> bool {
    ARMED.try_with(Cell::get).unwrap_or(false)
}

fn arm(on: bool) {
    ARMED.with(|armed| armed.set(on));
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting touches
// atomics and a const thread-local, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: forwarded unchanged; `ptr` came from `System` with
        // `layout`, and the caller upholds `realloc`'s contract.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const A: NodeKey = NodeKey::Input(SourceKey(1));
const B: NodeKey = NodeKey::Input(SourceKey(2));
const MASTER: NodeKey = NodeKey::Bus(BusId::from_raw(10));

fn track(id: u64) -> NodeKey {
    NodeKey::Track(AudioTrackId::from_raw(id))
}
fn processor(id: u64) -> NodeKey {
    NodeKey::Processor(ProcessorId::from_raw(id))
}

fn node(key: NodeKey, kind: NodeKind, layout: ChannelLayout) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout,
        gain: 1.0,
        muted: false,
        pan: 0.0,
    }
}

fn link(from: NodeKey, to: NodeKey, map: Option<&[(u8, u8)]>) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: map.map(|routes| {
            routes
                .iter()
                .map(|&(from, to)| ChannelRoute {
                    from,
                    to,
                    gain: 1.0,
                })
                .collect()
        }),
    }
}

/// Every kind at once: A through a limiting processor and straight into
/// the Master bus (a delayed connection), A and B merged then split to
/// two mono tracks (padded to the Master's track), B keying the Master's
/// compressor through a sidechain input, and A through a conditional
/// node into track 4. `grow` adds a track for B, so a new graph keeps
/// the lines.
fn graph(grow: bool) -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    let mut graph = GraphPlan {
        nodes: vec![
            node(A, NodeKind::Input, stereo),
            node(B, NodeKind::Input, stereo),
            node(processor(1), NodeKind::Gain, stereo),
            node(MASTER, NodeKind::Bus(BusKind::Master), stereo),
            node(track(1), NodeKind::Track, stereo),
            node(processor(2), NodeKind::Merger, stereo),
            node(processor(3), NodeKind::Splitter, stereo),
            node(track(2), NodeKind::Track, ChannelLayout::Mono),
            node(track(3), NodeKind::Track, ChannelLayout::Mono),
            node(processor(4), NodeKind::Sidechain { target: MASTER }, stereo),
            node(
                processor(5),
                NodeKind::Conditional {
                    condition: RoutingCondition::Recording,
                    pass_when: true,
                },
                stereo,
            ),
            node(track(4), NodeKind::Track, stereo),
        ],
        connections: vec![
            link(A, processor(1), None),
            link(processor(1), MASTER, None),
            link(A, MASTER, None),
            link(MASTER, track(1), None),
            link(A, processor(2), Some(&[(0, 0)])),
            link(B, processor(2), Some(&[(0, 1)])),
            link(processor(2), processor(3), None),
            link(processor(3), track(2), Some(&[(0, 0)])),
            link(processor(3), track(3), Some(&[(1, 0)])),
            link(B, processor(4), None),
            link(A, processor(5), None),
            link(processor(5), track(4), None),
            // Before the limiter of the processor (ADR-0352), beside the
            // link after it: a copy of its sound, and a delay line.
            ConnectionPlan {
                tap: TapPoint::PreEffects,
                ..link(processor(1), MASTER, None)
            },
        ],
    };
    if grow {
        graph.nodes.push(node(track(5), NodeKind::Track, stereo));
        graph.connections.push(link(B, track(5), None));
    }
    graph
}

#[test]
fn delay_lines_and_the_new_node_kinds_allocate_nothing_on_the_mixer_thread() {
    let mut rig = Rig::new(&[("a", 440.0, 0.5), ("b", 1000.0, 0.3)]);
    let sources = [source(1, "a"), source(2, "b")];
    rig.apply(&sources, &graph(false));
    rig.engine
        .set_effect_chain(
            processor(1),
            Some(ChainSpec::of(&[EffectConfig::Limiter {
                lookahead_ms: 5.0,
                params: LimiterParams::default(),
            }])),
        )
        .unwrap();
    rig.engine
        .set_effect_chain(
            MASTER,
            Some(ChainSpec::of(&[EffectConfig::Compressor(
                CompressorParams::default(),
            )])),
        )
        .unwrap();
    rig.warm_up();
    assert!(rig.engine.output_latency() > 0, "the tracks are padded");

    // The counter sees an armed allocation.
    arm(true);
    let probe = std::hint::black_box(Box::new(1_u64));
    arm(false);
    drop(probe);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);

    let before = rig.engine.metrics();
    for round in 0..40 {
        rig.apply(&sources, &graph(round % 2 == 1));
        rig.engine
            .set_condition(RoutingCondition::Recording, round % 3 == 0);
        for _ in 0..3 {
            rig.step_with(|driver| {
                arm(true);
                let pts = driver.run_block();
                arm(false);
                pts
            });
        }
    }
    let after = rig.engine.metrics();
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0);
    assert_eq!(DEALLOCATIONS.load(Ordering::Relaxed), 0);
    assert!(after.graph.swaps > before.graph.swaps, "new graphs ran");
    assert_eq!(after.graph.generation_applied, after.graph.generation_sent);
    assert_eq!(after.mixer.garbage_leaked, 0);
}
