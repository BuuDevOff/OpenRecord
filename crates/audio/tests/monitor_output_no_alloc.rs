//! Playing the Monitor bus on a render device allocates and frees
//! nothing on the real-time threads (ADR-0019, ADR-0199).
//!
//! A counting global allocator records what a thread does while it is
//! "armed". The test arms itself around the block render, which is what
//! the mixer thread runs (it writes the bus into the output's ring), and
//! around each device request, which is what the render thread runs
//! (the source copies the ring into the device's buffer). The requests
//! go through every case of the source: priming, steady play in uneven
//! amounts, an underrun, priming again and a skip back to the target.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector,
};
use openrecord_application::ports::audio_engine::{AudioEnginePort, MonitorOutputRequest};
use openrecord_application::services::audio_plan::build_plan;
use openrecord_audio::testing::fake_backend::default_format;
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, DeviceRef as RoutedDevice, InputKind,
    NodeRef, TapPoint,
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

#[test]
fn the_mixer_and_the_render_thread_allocate_nothing_for_the_monitor_output() {
    let mut document = default_document();
    let game = RoutedDevice {
        endpoint_id: "b".into(),
        name_hint: None,
        stable_id: None,
    };
    let command = document.add_input_command("Game", InputKind::Loopback(game));
    command.apply(&mut document).unwrap();
    let command = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    command.apply(&mut document).unwrap();
    let monitor = document.buses.last().unwrap().id;
    let game = NodeRef::Input(document.inputs[1].id);
    let command = document.connect_command(game, NodeRef::Bus(monitor), TapPoint::PostFader);
    command.apply(&mut document).unwrap();
    document.routes.monitoring.bus = Some(monitor);

    let mut rig = Rig::new(&[("a", 1000.0, 0.5), ("b", 440.0, 0.25)]);
    rig.backend.add_endpoint(
        "phones",
        "Headphones",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    rig.engine
        .apply(build_plan(&validate(&document).unwrap()))
        .unwrap();
    rig.warm_up();
    let request = MonitorOutputRequest::new(
        monitor,
        EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Render,
            id: AudioEndpointId::new("phones"),
            name_hint: None,
        }),
    );
    let output = rig.engine.open_monitor(&request).unwrap();
    let render = rig.backend.running_renders().pop().unwrap();
    // Device buffers, allocated ahead as a backend does.
    let mut buffers: Vec<Vec<f32>> = [441_usize, 519, 1_920, 480]
        .iter()
        .map(|frames| vec![0.0; frames * 2])
        .collect();
    // One lap disarmed: whatever is built once for the process is built.
    rig.run(3);
    render.pull_into(&mut buffers[0]);

    // The counter sees an armed allocation.
    arm(true);
    let probe = std::hint::black_box(Box::new(1_u64));
    arm(false);
    drop(probe);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    DEALLOCATIONS.store(0, Ordering::Relaxed);

    let mut armed_steps = 0;
    for lap in 0..50 {
        // Steady play in uneven amounts.
        for k in 0..20 {
            rig.step_with(|driver| {
                arm(true);
                let pts = driver.run_block();
                arm(false);
                pts
            });
            let buffer = &mut buffers[k % 2];
            arm(true);
            render.pull_into(buffer);
            arm(false);
            armed_steps += 1;
        }
        // An underrun, then priming again.
        arm(true);
        render.pull_into(&mut buffers[2]);
        render.pull_into(&mut buffers[3]);
        arm(false);
        // Every other lap, the mixer runs ahead: a skip.
        let ahead = if lap % 2 == 0 { 9 } else { 2 };
        for _ in 0..ahead {
            rig.step_with(|driver| {
                arm(true);
                let pts = driver.run_block();
                arm(false);
                pts
            });
        }
    }
    let metrics = output.metrics();
    assert!(metrics.underruns >= 50, "{metrics:?}");
    assert!(metrics.skipped_frames > 0, "{metrics:?}");
    assert!(metrics.priming_frames > 0, "{metrics:?}");
    assert!(metrics.played_frames > 0, "{metrics:?}");
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0, "allocations");
    assert_eq!(DEALLOCATIONS.load(Ordering::Relaxed), 0, "deallocations");
    println!(
        "{armed_steps} blocks and device requests armed: no allocation; {} underruns, {} frames \
         skipped",
        metrics.underruns, metrics.skipped_frames
    );
}
