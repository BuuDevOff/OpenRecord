//! Editing sends while the engine runs allocates and frees nothing on
//! the mixer thread (ADR-0019, ADR-0184).
//!
//! A counting global allocator records what a thread does while it is
//! "armed". The test arms itself only around the block render, which is
//! what the mixer thread runs; plans are built and applied disarmed, as
//! the control thread does. The edits cycle through what a strip's sends
//! offer: a send's level, its mute, the source's fader and mute (which
//! only change parameters), and a send moved before or after the fader,
//! which is a new graph swapped in at a block boundary.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio_engine::{AudioEnginePort, MixPlan};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, DeviceRef, InputKind, NodeRef,
    RoutingCommand, RoutingDocument, SendSettings, Strip, TapPoint,
};
use support::rig::Rig;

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

/// A routing whose microphone sends to two Aux buses, and the plans of
/// `count` edits of its sends and its strip, built ahead.
fn plans(count: usize) -> (MixPlan, Vec<MixPlan>) {
    let mut document = default_document();
    let device = DeviceRef {
        endpoint_id: "c".into(),
        name_hint: None,
        stable_id: None,
    };
    let command = document.add_input_command("Mic", InputKind::Loopback(device));
    command.apply(&mut document).unwrap();
    let mic = NodeRef::Input(document.inputs[1].id);
    for name in ["Reverb", "Cue"] {
        let command = document.add_bus_command(name, BusKind::Aux, ChannelLayout::Stereo);
        command.apply(&mut document).unwrap();
        let aux = document.buses.last().unwrap().id;
        let command = document
            .add_send_command(mic, aux, TapPoint::PreFader)
            .unwrap();
        command.apply(&mut document).unwrap();
    }
    let plan = |document: &RoutingDocument| build_plan(&validate(document).unwrap());
    let first = plan(&document);
    let mut edits = Vec::with_capacity(count);
    for step in 0..count {
        let sends = document.sends_of(mic);
        let send = sends[step % 2];
        let level = [1.0, 0.5, 0.25, 2.0][step % 4];
        let command = match step % 5 {
            0 => RoutingCommand::SetStrip {
                node: mic,
                strip: Strip {
                    gain: level,
                    muted: step % 3 == 0,
                    ..Strip::default()
                },
            },
            1 => document
                .set_send_command(
                    send.connection,
                    SendSettings {
                        level,
                        ..send.settings
                    },
                )
                .unwrap()
                .unwrap_or(RoutingCommand::Batch(Vec::new())),
            2 => document
                .set_send_command(
                    send.connection,
                    SendSettings {
                        muted: !send.settings.muted,
                        ..send.settings
                    },
                )
                .unwrap()
                .unwrap(),
            _ => {
                let tap = match send.settings.tap {
                    TapPoint::PreFader => TapPoint::PostFader,
                    TapPoint::PostFader => TapPoint::PreEffects,
                    TapPoint::PreEffects => TapPoint::PreFader,
                };
                document
                    .set_send_command(
                        send.connection,
                        SendSettings {
                            tap,
                            ..send.settings
                        },
                    )
                    .unwrap()
                    .unwrap()
            }
        };
        command.apply(&mut document).unwrap();
        edits.push(plan(&document));
    }
    (first, edits)
}

#[test]
fn editing_sends_on_the_mixer_thread_allocates_nothing() {
    let changes = 500;
    let (first, edits) = plans(changes);
    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("c", 660.0, 0.4)]);
    rig.engine.apply(first).unwrap();
    rig.warm_up();
    // One lap disarmed: whatever is built once for the process is built.
    for plan in edits.iter().take(20) {
        rig.engine.apply(plan.clone()).unwrap();
        rig.run(3);
    }

    // The counter sees an armed allocation.
    arm(true);
    let probe = std::hint::black_box(Box::new(1_u64));
    arm(false);
    drop(probe);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);

    let before = rig.engine.metrics();
    let mut armed_blocks = 0;
    for plan in edits {
        rig.engine.apply(plan).unwrap();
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
    let updates = after.graph.parameter_updates - before.graph.parameter_updates;
    println!(
        "send edits: {changes}, armed blocks: {armed_blocks}, graph swaps: {swaps}, parameter \
         updates: {updates}, allocations: {allocations}, deallocations: {deallocations}"
    );
    assert_eq!(allocations, 0);
    assert_eq!(deallocations, 0);
    // Tap moves swap graphs; levels, mutes and faders only update
    // parameters. Both kinds ran.
    assert!(swaps > 0, "no tap move swapped a graph");
    assert!(updates > 0, "no parameter-only update");
    assert_eq!(after.graph.generation_applied, after.graph.generation_sent);
    assert_eq!(after.mixer.garbage_leaked, 0);
}
