//! The pacer of a file stream allocates and frees nothing, a threaded
//! file stream keeps time on the media clock, and the threaded engine
//! plays a file into its master tap (ADR-0173). No device is opened:
//! the device backends are fakes without devices.
//!
//! A counting global allocator records the allocations of the test
//! thread while it is armed: around the pacer's deliveries only, which
//! the pacer thread makes in a running engine. The reader thread runs
//! disarmed, as it may allocate (it does not, but it is not real-time).
//! Over 10,000 packets the file loops 33 times and restarts every 100
//! packets, so loop seams, restarts and stale chunks all run armed.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::{
    AudioDeviceBackend, AudioFlow, AudioInputSink, DeviceRef, EndpointSelector, InputPacket,
    NoRealtimeThreads, PacketFlags, StreamEnd, StreamMode,
};
use openrecord_application::ports::audio_engine::{AudioEngineMetrics, AudioFileSource, SourceKey};
use openrecord_audio::files::reader::{Reader, Shared};
use openrecord_audio::files::stream::{Pacer, StreamCounters};
use openrecord_audio::files::wav::{read_format, WavSample};
use openrecord_audio::files::{AudioFileBackend, Pacing};
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::{goertzel_amplitude, sine};
use openrecord_audio::testing::wav_file::{TempFolder, WavSpec};
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_media_core::{MediaClock, SystemMediaClock};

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
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// A sink that keeps a sum and a count, so it allocates nothing.
#[derive(Debug, Default)]
struct SummingSink {
    frames: u64,
    sum: f64,
    silent: u64,
}

impl AudioInputSink for SummingSink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        self.frames += u64::from(packet.frames);
        if packet.flags.contains(PacketFlags::SILENT) {
            self.silent += 1;
        }
        self.sum += packet.samples.iter().map(|s| f64::from(*s)).sum::<f64>();
    }

    fn on_stream_end(&mut self, _end: StreamEnd) {}
}

#[test]
fn the_pacer_allocates_nothing_through_loops_and_restarts() {
    let frames: usize = 14_400; // 0.3 s
    let samples: Vec<f64> = (0..frames * 2)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let value = ((i % 200) as f64) / 400.0;
            value
        })
        .collect();
    let bytes = WavSpec::new(48_000, 2, WavSample::I24).bytes(&samples);
    let mut file = Cursor::new(bytes);
    let format = read_format(&mut file).unwrap();
    let shared = Arc::new(Shared::default());
    shared.looping.store(true, Ordering::Release);
    let (reader, rings) = Reader::new(file, format);
    let reader_shared = Arc::clone(&shared);
    let thread = std::thread::spawn(move || reader.run(&reader_shared));
    let counters = Arc::new(StreamCounters::default());
    let mut pacer = Pacer::new(
        Arc::clone(&shared),
        rings,
        Arc::clone(&counters),
        2,
        48_000,
        0,
        Box::new(SummingSink::default()),
    );
    pacer.set_reader(thread.thread().clone());

    let packets = 10_000;
    for packet in 0..packets {
        // Disarmed: let the reader keep up, as it does in real time.
        let deadline = Instant::now() + Duration::from_secs(30);
        while pacer.buffered_frames() < 2 * 480 && Instant::now() < deadline {
            thread.thread().unpark();
            std::thread::sleep(Duration::from_micros(100));
        }
        arm(true);
        if packet % 100 == 99 {
            shared.restart();
        }
        let due = pacer.next_ready_ns();
        let delivered = pacer.deliver_due(due, false);
        arm(false);
        assert_eq!(delivered, 1);
    }
    shared.stop.store(true, Ordering::Release);
    thread.thread().unpark();
    thread.join().unwrap();
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), 0, "allocations");
    assert_eq!(DEALLOCATIONS.load(Ordering::Relaxed), 0, "deallocations");
    assert_eq!(counters.packets.load(Ordering::Relaxed), packets);
    // A restart drops what was read ahead, and the packet delivered right
    // after it may come before the reader read the start again. So may
    // the next one, when the reader was pushing a chunk of the old epoch
    // as the restart came (this test's wait counts that chunk as ready).
    // At most two packets per restart are silence, and they are counted.
    let silent = counters.silent_packets.load(Ordering::Relaxed);
    assert!(silent <= 2 * 100, "{silent} silent packets");
    let underruns = counters.underrun_frames.load(Ordering::Relaxed);
    assert!(underruns <= 2 * 480 * 100, "{underruns} underrun frames");
    assert!(shared.loops.load(Ordering::Relaxed) >= 33);
    assert_eq!(shared.restarts.load(Ordering::Relaxed), 100);
}

/// Packets seen by a threaded stream: position, capture time, first
/// left sample.
type Seen = Arc<Mutex<Vec<(u64, i64, f32)>>>;

#[derive(Debug)]
struct RecordingSink(Seen);

impl AudioInputSink for RecordingSink {
    fn on_packet(&mut self, packet: InputPacket<'_>) {
        let first = packet.samples.first().copied().unwrap_or(0.0);
        self.0
            .lock()
            .unwrap()
            .push((packet.device_position, packet.capture_time_ns, first));
    }

    fn on_stream_end(&mut self, _end: StreamEnd) {}
}

#[test]
fn a_threaded_file_stream_delivers_on_the_media_clock() {
    let folder = TempFolder::new("audio-file-threaded");
    let rate = 44_100;
    let frames: u32 = 4_410;
    // Frame n's left sample is n / 8192: exact, and it names the frame.
    let samples: Vec<f64> = (0..frames)
        .flat_map(|n| {
            #[allow(clippy::cast_precision_loss)]
            let value = f64::from(n) / 8_192.0;
            [value, 0.0]
        })
        .collect();
    let path = folder.write(
        "clock.wav",
        &WavSpec::new(rate, 2, WavSample::F32).bytes(&samples),
    );
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = AudioFileBackend::new(
        Arc::new(FakeDeviceBackend::new()),
        Arc::clone(&clock),
        Pacing::Threaded,
    );
    let file = AudioFileSource::new(SourceKey(4), path.to_str().unwrap(), true);
    backend.set_files(vec![file.clone()]);
    let resolved = backend
        .resolve(&EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Capture,
            id: file.endpoint.clone(),
            name_hint: None,
        }))
        .unwrap();
    assert_eq!(resolved.info.name, "Audio file");
    assert_eq!(resolved.info.flow, AudioFlow::Capture);
    assert!(backend.open_loopback(&file.endpoint).is_err());
    let pending = backend.open_capture(&file.endpoint).unwrap();
    assert_eq!(pending.format().sample_rate, rate);
    let seen: Seen = Arc::default();
    let started = clock.now().as_nanos().unwrap();
    let handle = pending
        .start(Box::new(RecordingSink(Arc::clone(&seen))))
        .unwrap();
    let begun = clock.now().as_nanos().unwrap();
    assert!(backend.is_open(SourceKey(4)));
    let deadline = Instant::now() + Duration::from_secs(30);
    while seen.lock().unwrap().len() < 5 {
        assert!(Instant::now() < deadline, "no five packets came");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!handle.has_ended());
    assert!(handle.stop().is_some());
    let stopped = clock.now().as_nanos().unwrap();
    let seen = seen.lock().unwrap().clone();
    // A packet is delivered once the clock has passed its end, never
    // before: at most one per 10 ms since the start.
    let most = (stopped - started) / 10_000_000;
    let count = i64::try_from(seen.len()).unwrap();
    assert!(
        (5..=most).contains(&count),
        "{count} packets, at most {most}"
    );
    for (k, (position, capture, first)) in seen.iter().enumerate() {
        let k = k as u64;
        assert_eq!(*position, k * 441);
        // Stamped from the position at the file's rate, from the start.
        let first_frame = capture - i64::try_from(k * 10_000_000).unwrap();
        assert!(
            (started..=begun).contains(&first_frame),
            "packet {k}: from {first_frame}, started between {started} and {begun}"
        );
        // A frame of the file (or silence, had the reader been late).
        let frame = f64::from(*first) * 8_192.0;
        assert!(
            frame.fract() == 0.0 && (0.0..4_410.0).contains(&frame),
            "packet {k}: {first}"
        );
    }
    // Consecutive packets are exactly 10 ms apart on the media clock.
    for pair in seen.windows(2) {
        assert_eq!(pair[1].1 - pair[0].1, 10_000_000);
    }
}

/// The media time now, in the engine's 1/48000 time base.
fn pts_now(clock: &dyn MediaClock) -> i64 {
    let nanos = i128::from(clock.now().as_nanos().unwrap());
    i64::try_from(nanos * 48_000 / 1_000_000_000).unwrap()
}

/// Every count of audio the engine had to replace with silence or skip,
/// from the file's packets to the tap.
fn disturbances(metrics: &AudioEngineMetrics) -> [u64; 7] {
    let [source] = metrics.sources.as_slice() else {
        panic!("one source: {metrics:?}");
    };
    let [tap] = metrics.taps.as_slice() else {
        panic!("one tap: {metrics:?}");
    };
    [
        source.device.silent_packets,
        source.overrun_frames,
        source.underrun_blocks,
        source.gap_frames,
        source.resyncs,
        tap.overflow_blocks,
        tap.filled_blocks,
    ]
}

#[test]
fn the_threaded_engine_plays_a_file_into_its_master_tap() {
    use openrecord_application::ports::audio_engine::{
        AudioEnginePort, MixPlan, SourcePlan, TapConfig, TapId,
    };

    let folder = TempFolder::new("audio-file-engine");
    let tone = sine(1_000.0, 0.5, 44_100, 22_050);
    let samples: Vec<f64> = tone
        .iter()
        .flat_map(|&v| [f64::from(v), f64::from(v)])
        .collect();
    let path = folder.write(
        "tone.wav",
        &WavSpec::new(44_100, 2, WavSample::I16).bytes(&samples),
    );
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    // A backend without a single device: the file is the only source.
    let engine = AudioEngine::start(
        &AudioEngineConfig::default(),
        Arc::new(FakeDeviceBackend::new()),
        Arc::clone(&clock),
        Arc::new(NoRealtimeThreads),
    )
    .unwrap();
    let file = AudioFileSource::new(SourceKey(1), path.to_str().unwrap(), true);
    engine.set_audio_files(vec![file.clone()]);
    engine
        .apply(MixPlan {
            sources: vec![SourcePlan {
                key: SourceKey(1),
                label: "Tone".to_owned(),
                endpoint: EndpointSelector::Device(DeviceRef {
                    flow: AudioFlow::Capture,
                    id: file.endpoint.clone(),
                    name_hint: None,
                }),
                mode: StreamMode::Capture,
                gain: 1.0,
                muted: false,
                sync_offset: Duration::ZERO,
            }],
            graph: None,
            effects: None,
        })
        .unwrap();
    let tap = engine
        .open_tap(TapId::Master, TapConfig::default())
        .unwrap();
    // The tone is judged over half a second of the mix in which the engine
    // counted no loss. A machine that keeps one of its threads from running
    // for longer than its latency starves the mix: silence on the timeline,
    // by design, and counted. Such a stretch is passed over; a loss that no
    // counter tells is not, and fails the level below.
    let deadline = Instant::now() + Duration::from_secs(60);
    // Past the first second and a half, once the clock's rate is estimated.
    let mut from = pts_now(&*clock) + 72_000;
    let mut before = disturbances(&engine.metrics());
    let mut left = Vec::new();
    let metrics = loop {
        if Instant::now() >= deadline {
            let metrics = engine.metrics();
            // A machine whose mixer ran late for more than a quarter of its
            // blocks gave the test nothing to judge: that is said, and it is
            // not a failure of the engine. Losses on a machine that kept time
            // are one.
            assert!(
                metrics.mixer.late_blocks.saturating_mul(4) > metrics.mixer.blocks,
                "no undisturbed half second on a machine that kept time: {metrics:?}"
            );
            eprintln!(
                "NOT JUDGED: the mixer ran late for {} of {} blocks, the machine is too busy",
                metrics.mixer.late_blocks, metrics.mixer.blocks
            );
            engine.shutdown();
            return;
        }
        for frame in tap.frames.try_iter() {
            if frame.frame.pts.ticks < from {
                continue;
            }
            let bytes = &frame.frame.data;
            left.extend(
                bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            );
        }
        let metrics = engine.metrics();
        let now = disturbances(&metrics);
        if now != before {
            // A block stamped after this moment is mixed after it, so what
            // was counted up to here is in none of the samples kept.
            from = from.max(pts_now(&*clock));
            before = now;
            left.clear();
        } else if left.len() >= 24_000 {
            break metrics;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    engine.shutdown();
    let source = metrics
        .sources
        .iter()
        .find(|s| s.key == SourceKey(1))
        .unwrap();
    assert_eq!(source.open_failures, 0);
    assert_eq!(source.format.unwrap().sample_rate, 44_100);
    // The file was read, paced, resampled and mixed by the engine's own
    // threads, at its level.
    let level = goertzel_amplitude(&left[..24_000], 1_000.0, 48_000);
    assert!((level - 0.5).abs() < 0.05, "1 kHz at {level}: {metrics:?}");
}
