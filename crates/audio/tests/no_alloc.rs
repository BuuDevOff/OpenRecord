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
//! source runtime on the mixer. Both device clocks drift (+300 and
//! −700 ppm) with ±0.5 ms timestamp jitter, so drift estimation and rate
//! steering run on every block; one device timeline moves by 50 ms
//! (estimator restart, then a hard resync) and the other goes idle for
//! a second (re-anchor on resume), all while armed.
//!
//! Every 10 blocks the routing changes (ADR-0021): a new graph is swapped
//! in (tracks, a destination, a balance processor, mono and 5.1 layouts
//! come and go) or only gains change, and the meters are read, so graph
//! swaps, ramps, ghosts and meter writes run armed too.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, PacketFlags, StreamMode,
};
use openrecord_application::ports::audio_engine::{
    AudioEngineMetrics, AudioEnginePort, ConnectionPlan, GraphPlan, MixPlan, NodeKey, NodeKind,
    NodePlan, SourceKey, SourcePlan, TapConfig, TapId,
};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend, FakeStream};
use openrecord_audio::testing::sim_device::SimDevice;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_domain::audio_routing::{ProcessorId, TapPoint};
use openrecord_domain::ids::{AudioTrackId, DestinationId};
use openrecord_media_core::{ChannelLayout, ManualMediaClock, MediaClock, Timestamp};

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static DEALLOCATIONS: AtomicU64 = AtomicU64::new(0);

/// Where the first armed allocation or deallocation happened, so that a
/// failure names the code (this test runs on platforms the developer may
/// not have at hand).
static FIRST_SEEN: Mutex<Option<String>> = Mutex::new(None);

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

/// Count an armed allocation or deallocation and keep the backtrace of
/// the first one. The thread is disarmed while the backtrace is taken, so
/// its own allocations are not counted.
fn record(counter: &AtomicU64, what: &str, layout: Layout) {
    counter.fetch_add(1, Ordering::Relaxed);
    arm(false);
    if let Ok(mut first) = FIRST_SEEN.try_lock() {
        if first.is_none() {
            *first = Some(format!(
                "{what} of {} bytes (align {}) at:\n{}",
                layout.size(),
                layout.align(),
                Backtrace::force_capture()
            ));
        }
    }
    arm(true);
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting touches
// atomics and a const thread-local, which never allocate; the one
// backtrace `record` keeps is taken disarmed, and its allocations go to
// `System` through this allocator like any other.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record(&ALLOCATIONS, "allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if armed() {
            record(&ALLOCATIONS, "zeroed allocation", layout);
        }
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if armed() {
            record(&DEALLOCATIONS, "deallocation", layout);
        }
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if armed() {
            DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            record(&ALLOCATIONS, "reallocation", layout);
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
    /// Media time until which the device delivers nothing.
    idle_until: i64,
    flag_next: bool,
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
        let ppm = if format.sample_rate == 48_000 {
            300.0
        } else {
            -700.0
        };
        devices.push(Device {
            stream: stream.clone(),
            sim: SimDevice::new(
                format.sample_rate,
                format.channels,
                format.sample_rate / 100,
                now,
                440.0,
                0.25,
            )
            .with_drift_ppm(ppm)
            .with_jitter(500_000, devices.len() as u64 + 1),
            idle_until: 0,
            flag_next: false,
        });
    }
}

impl Device {
    /// Push every packet complete by `now` (device thread).
    fn deliver(&mut self, now: i64) {
        if now < self.idle_until {
            self.flag_next = true;
            // Nothing renders: the frames are never delivered.
            while self.sim.next_ready_ns() <= now {
                let _ = self.sim.next_packet(PacketFlags::NONE);
            }
            return;
        }
        while self.sim.next_ready_ns() <= now {
            let flags = if self.flag_next {
                self.flag_next = false;
                PacketFlags::DISCONTINUITY
            } else {
                PacketFlags::NONE
            };
            self.stream.push(self.sim.next_packet(flags));
        }
    }
}

/// Timing disturbances, `step` iterations after warm-up (control side).
fn disturb(devices: &mut [Device], step: u64, now: i64) {
    if step == 2000 {
        // The 48 kHz device's timeline moves 50 ms back: its packets
        // keep coming, stamped 50 ms earlier than the fitted line.
        for device in devices
            .iter_mut()
            .filter(|d| d.stream.format().sample_rate == 48_000)
        {
            device.sim.shift_time(-50_000_000);
        }
    }
    if step == 5000 {
        // The HDMI loopback renders nothing for a second.
        for device in devices
            .iter_mut()
            .filter(|d| d.stream.format().sample_rate == 44_100)
        {
            device.idle_until = now + 1_000_000_000;
        }
    }
}

fn node(key: NodeKey, kind: NodeKind, layout: ChannelLayout, gain: f32) -> NodePlan {
    NodePlan {
        key,
        kind,
        layout,
        gain,
        muted: false,
    }
}

fn link(from: NodeKey, to: NodeKey, tap: TapPoint, gain: f32) -> ConnectionPlan {
    ConnectionPlan {
        from,
        to,
        tap,
        gain,
        muted: false,
        map: None,
    }
}

/// The routing of change `step`: the default graph, then extra tracks,
/// a destination and a balance processor in turn. Steps 2 and 3 differ
/// only by gains.
fn routing(sources: &[SourcePlan], step: u64) -> GraphPlan {
    let mut graph = GraphPlan::default_for(sources);
    let desktop = NodeKey::Input(SourceKey(1));
    let hdmi = NodeKey::Input(SourceKey(2));
    let master = graph.nodes[2].key;
    let track = |id| NodeKey::Track(AudioTrackId::from_raw(id));
    match step % 4 {
        0 => {}
        1 => {
            let stream = NodeKey::Destination(DestinationId::from_raw(1));
            graph
                .nodes
                .push(node(track(2), NodeKind::Track, ChannelLayout::Stereo, 0.8));
            graph.nodes.push(node(
                stream,
                NodeKind::Destination,
                ChannelLayout::Stereo,
                1.0,
            ));
            graph
                .connections
                .push(link(hdmi, track(2), TapPoint::PreFader, 0.5));
            graph
                .connections
                .push(link(master, stream, TapPoint::PostFader, 1.0));
        }
        n => {
            let gain = if n == 2 { 1.0 } else { 0.25 };
            let balance = NodeKey::Processor(ProcessorId::from_raw(5));
            graph
                .nodes
                .push(node(track(2), NodeKind::Track, ChannelLayout::Mono, gain));
            graph.nodes.push(node(
                track(3),
                NodeKind::Track,
                ChannelLayout::FivePointOne,
                1.0,
            ));
            graph.nodes.push(node(
                balance,
                NodeKind::Balance(if n == 2 { -0.3 } else { 0.6 }),
                ChannelLayout::Stereo,
                1.0,
            ));
            graph
                .connections
                .push(link(desktop, balance, TapPoint::PostFader, gain));
            graph
                .connections
                .push(link(balance, track(2), TapPoint::PostFader, 1.0));
            graph
                .connections
                .push(link(hdmi, track(3), TapPoint::PostFader, 1.0));
        }
    }
    graph
}

#[test]
#[allow(clippy::too_many_lines)]
fn ten_thousand_blocks_allocate_and_free_nothing_on_the_real_time_path() {
    // The counter works: an armed allocation is seen.
    arm(true);
    drop(std::hint::black_box(vec![0_u8; 16]));
    arm(false);
    assert_eq!(ALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    assert_eq!(DEALLOCATIONS.swap(0, Ordering::Relaxed), 1);
    assert!(FIRST_SEEN.lock().unwrap().take().is_some());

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

    let meters = engine.meters();
    let mut readings = Vec::with_capacity(64);
    let mut meter_blocks = 0_u64;
    let mut routing_changes = 0_u64;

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
        if iteration > warm_up {
            disturb(&mut devices, iteration - warm_up, clock.now().ticks);
        }
        if iteration == warm_up + 7000 {
            backend.set_default("hdmi");
        }
        if iteration > warm_up && (iteration - warm_up).is_multiple_of(10) {
            routing_changes += 1;
            plan.graph = Some(routing(&plan.sources, routing_changes));
            engine.apply(plan.clone()).unwrap();
            meters.read(&mut readings);
            meter_blocks += readings.iter().map(|r| r.blocks).sum::<u64>();
        }

        clock.advance(Duration::from_millis(10));
        let now = clock.now().ticks;
        let measure = iteration > warm_up;

        // Device and mixer work, armed.
        arm(measure);
        for device in &mut devices {
            device.deliver(now);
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
    let first = FIRST_SEEN.lock().unwrap().take().unwrap_or_default();
    assert_eq!(
        allocations, 0,
        "allocations on the real-time path; the first {first}"
    );
    assert_eq!(
        deallocations, 0,
        "deallocations on the real-time path; the first {first}"
    );

    check_work(&metrics, received, armed_blocks);

    // The routing changes reached the mixer: three of four built a graph,
    // the fourth only moved gains.
    let graph = metrics.graph;
    println!(
        "routing changes: {routing_changes}, graph swaps: {}, parameter updates: {}, \
         graph bytes: {}, preallocated bytes: {}, meter blocks read: {meter_blocks}",
        graph.swaps, graph.parameter_updates, graph.bytes, metrics.preallocated_bytes
    );
    assert!(routing_changes >= 999);
    assert!(graph.swaps >= routing_changes * 3 / 4, "{graph:?}");
    assert!(
        graph.parameter_updates >= routing_changes / 4 - 1,
        "{graph:?}"
    );
    assert_eq!(graph.generation_applied, graph.generation_sent);
    assert!(meter_blocks > armed_blocks);
}

/// The run did real work: every block reached the tap, the default
/// switch replaced the desktop source, the drift paths ran, nothing
/// overflowed.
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
    // The moved timeline: one estimator restart, then one hard resync
    // when the new fit shows the 50 ms phase error.
    assert_eq!(desktop.resyncs, 1, "{desktop:?}");
    assert_eq!(desktop.idle_resumes, 0, "{desktop:?}");
    assert!(desktop.sync.estimator_restarts >= 1, "{desktop:?}");
    let hdmi = metrics
        .sources
        .iter()
        .find(|s| s.key == SourceKey(2))
        .unwrap();
    // The idle second: one re-anchor, not a resync.
    assert_eq!(hdmi.resyncs, 0, "{hdmi:?}");
    assert_eq!(hdmi.idle_resumes, 1, "{hdmi:?}");
    assert!(hdmi.idle_blocks >= 95, "{hdmi:?}");
    let drift = hdmi.sync.drift_ppm.unwrap();
    assert!((drift + 700.0).abs() < 10.0, "{hdmi:?}");
    for source in &metrics.sources {
        assert!(source.sync.corrected, "{source:?}");
        assert_eq!(source.overrun_frames, 0, "{source:?}");
    }
    assert_eq!(metrics.mixer.garbage_leaked, 0);
    assert_eq!(metrics.taps[0].overflow_blocks, 0);
}
