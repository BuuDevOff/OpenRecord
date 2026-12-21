//! Swapping graphs mid-stream allocates and frees nothing on the mixer
//! thread, fades included (ADR-0019, ADR-0021, ADR-0112; TASK.md 6.1x).
//!
//! A counting global allocator records what a thread does while it is
//! "armed". The test arms itself only around the block render, which is
//! what the mixer thread runs; plans are compiled and applied disarmed,
//! as the control thread does. Four changes in five below drop or
//! replace a sounding node, so each is a fade graph for one block and
//! then the new graph: two swaps, two graphs sent back on the garbage
//! ring; the fifth only adds nodes and swaps once.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, ConnectionPlan, GraphPlan, NodeKey, NodeKind, NodePlan, SourceKey, SourcePlan,
};
use openrecord_domain::audio_routing::{BusId, BusKind, ProcessorId, TapPoint};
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

const A: SourceKey = SourceKey(1);
const B: SourceKey = SourceKey(2);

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

fn link(from: NodeKey, to: NodeKey) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap: TapPoint::PostFader,
        gain: 1.0,
        muted: false,
        map: None,
    }
}

fn sources() -> Vec<SourcePlan> {
    vec![source(1, "a"), source(2, "b")]
}

/// Both inputs into the Master bus and on to track 1, the Master bus
/// through a submix of `layout` (or straight, for `None`) into track 2,
/// and B through a gain processor into track 2 when `processor` is set.
fn graph(layout: Option<ChannelLayout>, processor: bool) -> GraphPlan {
    let stereo = ChannelLayout::Stereo;
    let master = NodeKey::Bus(BusId::from_raw(10));
    let submix = NodeKey::Bus(BusId::from_raw(11));
    let gain = NodeKey::Processor(ProcessorId::from_raw(12));
    let first = NodeKey::Track(AudioTrackId::from_raw(1));
    let second = NodeKey::Track(AudioTrackId::from_raw(2));
    let mut nodes = vec![
        node(NodeKey::Input(A), NodeKind::Input, stereo),
        node(NodeKey::Input(B), NodeKind::Input, stereo),
        node(master, NodeKind::Bus(BusKind::Master), stereo),
        node(first, NodeKind::Track, stereo),
        node(second, NodeKind::Track, stereo),
    ];
    let mut connections = vec![
        link(NodeKey::Input(A), master),
        link(NodeKey::Input(B), master),
        link(master, first),
    ];
    match layout {
        Some(layout) => {
            nodes.push(node(submix, NodeKind::Bus(BusKind::Submix), layout));
            connections.push(link(master, submix));
            connections.push(link(submix, second));
        }
        None => connections.push(link(master, second)),
    }
    if processor {
        nodes.push(node(gain, NodeKind::Gain, stereo));
        connections.push(link(NodeKey::Input(B), gain));
        connections.push(link(gain, second));
    }
    GraphPlan { nodes, connections }
}

#[test]
fn fades_and_swaps_on_the_mixer_thread_allocate_nothing() {
    let cycle = [
        graph(Some(ChannelLayout::Stereo), true),
        graph(None, true),
        graph(Some(ChannelLayout::Mono), false),
        graph(Some(ChannelLayout::FivePointOne), true),
        graph(None, false),
    ];
    let mut rig = Rig::new(&[("a", 925.0, 0.5), ("b", 440.0, 0.25)]);
    rig.apply(&sources(), &cycle[4]);
    rig.warm_up();
    // One lap disarmed: whatever is built once for the process is built.
    for plan in &cycle {
        rig.apply(&sources(), plan);
        rig.run(3);
    }

    // The counter sees an armed allocation.
    arm(true);
    let probe = std::hint::black_box(Box::new(1_u64));
    arm(false);
    drop(probe);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);

    let before = rig.engine.metrics();
    let changes = 500;
    let mut armed_blocks = 0;
    for change in 0..changes {
        rig.apply(&sources(), &cycle[change % cycle.len()]);
        for _ in 0..3 {
            rig.step_with(|driver| {
                arm(true);
                let pts = driver.run_block();
                arm(false);
                pts
            });
            armed_blocks += 1;
        }
    }
    let after = rig.engine.metrics();
    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    let deallocations = DEALLOCATIONS.load(Ordering::Relaxed);
    let swaps = after.graph.swaps - before.graph.swaps;
    println!(
        "armed blocks: {armed_blocks}, graph swaps: {swaps}, allocations: {allocations}, \
         deallocations: {deallocations}, garbage deferred: {}, leaked: {}",
        after.mixer.garbage_deferred, after.mixer.garbage_leaked
    );
    assert_eq!(allocations, 0);
    assert_eq!(deallocations, 0);
    // Every change but the one back to the first plan, which only adds,
    // drops or replaces a sounding node: a fade, then the new graph.
    let fades = changes - changes / cycle.len();
    assert_eq!(swaps, (changes + fades) as u64);
    assert_eq!(after.graph.generation_applied, after.graph.generation_sent);
    assert_eq!(after.mixer.garbage_leaked, 0);
    assert_eq!(after.mixer.garbage_deferred, before.mixer.garbage_deferred);
}
