//! The real-time path allocates and frees nothing (ADR-0019).
//!
//! A counting global allocator records every allocation and
//! deallocation made by a thread while that thread is "armed". The test
//! thread arms itself only around what the device and mixer threads do:
//! delivering packets to the engine's sinks and rendering blocks. Control
//! work (opening streams, applying plans) and tap delivery run disarmed,
//! as they do on their own threads in production.
//!
//! The run covers 10,000 blocks (100 s of audio) after warm-up, with two
//! sources (one at 48 kHz stereo, one resampled from 44.1 kHz 5.1), a
//! master tap, a gain ramp, and a default-device switch that replaces a
//! source runtime on the mixer.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineMetrics, AudioEnginePort, MixPlan, SourceKey, SourcePlan, TapConfig, TapId,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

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
// arguments, so its contract is the system allocator's. Counting only
// touches atomics and a const thread-local, which never allocate.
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
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

const BLOCKS: u64 = 10_000;

struct Device {
    stream: FakeStream,
    sim: SimDevice,
}

/// Give every newly started stream a simulated device (control side).
fn attach_new_streams(
    backend: &FakeDeviceBackend,
    devices: &mut Vec<Device>,
    seen: &mut usize,
    now: i64,
) {
    let streams = backend.streams();
    if streams.len() == *seen {
        return;
    }
    *seen = streams.len();
    devices.retain(|d| d.stream.is_running());
    for stream in streams.iter().filter(|s| s.is_running()) {
        if devices.iter().any(|d| d.stream.same_stream(stream)) {
            continue;
        }
        let format = stream.format();
        devices.push(Device {
            stream: stream.clone(),
            sim: SimDevice::new(
                format.sample_rate,
                format.channels,
                format.sample_rate / 100,
                now,
                440.0,
                0.25,
            ),
        });
    }
}

#[test]
fn ten_thousand_blocks_allocate_and_free_nothing_on_the_real_time_path() {
    // The counter works: an armed allocation is seen.
    arm(true);
    drop(std::hint::black_box(vec![0_u8; 16]));
    arm(false);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    assert_eq!(DEALLOCATIONS.swap(0, Ordering::Relaxed), 1);

    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    backend.add_endpoint("hdmi", "HDMI", AudioFlow::Render, default_format(44_100, 6));
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(5_000_000_000)).unwrap();
    let (engine, mut driver) = AudioEngine::manual(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .unwrap();

    let mut plan = MixPlan::desktop_audio();
    plan.sources.push(SourcePlan {
        key: SourceKey(2),
        label: "HDMI".into(),
        endpoint: EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Render,
            id: AudioEndpointId::new("hdmi"),
            name_hint: Some("HDMI".into()),
        }),
        mode: StreamMode::Loopback,
        gain: 1.0,
        muted: false,
    });
    engine.apply(plan.clone()).unwrap();
    let tap = engine
        .open_tap(TapId::Master, TapConfig { queue_blocks: 64 })
        .unwrap();

    let mut devices: Vec<Device> = Vec::with_capacity(8);
    let mut seen = 0;
    let mut received = 0_u64;
    let mut armed_blocks = 0_u64;
    let warm_up = 300;
    let mut iteration = 0_u64;

    while armed_blocks < BLOCKS {
        iteration += 1;
        // Control-thread work, disarmed: attach new streams, change the
        // plan, switch the default device.
        attach_new_streams(&backend, &mut devices, &mut seen, clock.now().ticks);
        if iteration == warm_up + 4000 {
            plan.sources[0].gain = 0.5;
            engine.apply(plan.clone()).unwrap();
        }
        if iteration == warm_up + 7000 {
            backend.set_default("hdmi");
        }

        clock.advance(Duration::from_millis(10));
        let now = clock.now().ticks;
        let measure = iteration > warm_up;

        // Device and mixer work, armed.
        arm(measure);
        for device in &mut devices {
            while device.sim.next_ready_ns() <= now {
                device
                    .stream
                    .push(device.sim.next_packet(PacketFlags::NONE));
            }
        }
        while driver.next_deadline_ns() <= now {
            driver.run_block();
            if measure {
                armed_blocks += 1;
            }
        }
        arm(false);

        // Tap-pump and control-thread work, disarmed.
        driver.pump_taps();
        received += tap.frames.try_iter().count() as u64;
        driver.control_tick();
    }

    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    let deallocations = DEALLOCATIONS.load(Ordering::Relaxed);
    let metrics = engine.metrics();
    println!(
        "armed blocks: {armed_blocks}, allocations: {allocations}, deallocations: {deallocations}, \
         tap frames: {received}, mixer commands: {}, garbage deferred: {}, leaked: {}",
        metrics.mixer.commands, metrics.mixer.garbage_deferred, metrics.mixer.garbage_leaked
    );
    assert_eq!(allocations, 0, "allocations on the real-time path");
    assert_eq!(deallocations, 0, "deallocations on the real-time path");

    check_work(&metrics, received, armed_blocks);
}

/// The run did real work: every block reached the tap, the default
/// switch replaced the desktop source, nothing overflowed.
fn check_work(metrics: &AudioEngineMetrics, received: u64, armed_blocks: u64) {
    assert!(
        received >= armed_blocks,
        "{received} frames for {armed_blocks} blocks"
    );
    let desktop = metrics
        .sources
        .iter()
        .find(|s| s.key == SourceKey(1))
        .unwrap();
    assert_eq!(desktop.endpoint, Some(AudioEndpointId::new("hdmi")));
    assert_eq!(desktop.reopens, 1);
    for source in &metrics.sources {
        assert_eq!(source.overrun_frames, 0, "{source:?}");
        assert_eq!(source.resyncs, 0, "{source:?}");
    }
    assert_eq!(metrics.mixer.garbage_leaked, 0);
    assert_eq!(metrics.taps[0].overflow_blocks, 0);
}
