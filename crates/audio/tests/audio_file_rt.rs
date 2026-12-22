//! The pacer of a file stream allocates and frees nothing, and a
//! threaded file stream keeps time on the media clock (ADR-0173).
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
    PacketFlags, StreamEnd,
};
use openrecord_application::ports::audio_engine::AudioFileSource;
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_audio::files::reader::{Reader, Shared};
use openrecord_audio::files::stream::{Pacer, StreamCounters};
use openrecord_audio::files::wav::{read_format, WavSample};
use openrecord_audio::files::{AudioFileBackend, Pacing};
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::wav_file::{TempFolder, WavSpec};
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
        let deadline = Instant::now() + Duration::from_secs(5);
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
    // after it may come before the reader read the start again: at most
    // that packet is silence, and counted.
    let silent = counters.silent_packets.load(Ordering::Relaxed);
    assert!(silent <= 100, "{silent} silent packets");
    let underruns = counters.underrun_frames.load(Ordering::Relaxed);
    assert!(underruns <= 480 * 100, "{underruns} underrun frames");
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
    assert!(backend.is_open(SourceKey(4)));
    std::thread::sleep(Duration::from_millis(300));
    let metrics = handle.metrics();
    assert!(!handle.has_ended());
    assert!(handle.stop().is_some());
    let seen = seen.lock().unwrap().clone();
    // 441-frame packets every 10 ms: about 30 in 300 ms, never early.
    assert!((25..=31).contains(&seen.len()), "{} packets", seen.len());
    assert_eq!(usize::try_from(metrics.packets).unwrap(), seen.len());
    for (k, (position, capture, first)) in seen.iter().enumerate() {
        let k = k as u64;
        assert_eq!(*position, k * 441);
        let offset = capture - started;
        // Stamped from the position at the file's rate.
        let expected = i64::try_from(k * 10_000_000).unwrap();
        assert!(
            (offset - expected).abs() < 2_000_000,
            "packet {k}: {offset}"
        );
        #[allow(clippy::cast_precision_loss)]
        let frame = (k * 441 % 4_410) as f32 / 8_192.0;
        assert_eq!(*first, frame, "packet {k}");
    }
    // Consecutive packets are exactly 10 ms apart on the media clock.
    for pair in seen.windows(2) {
        assert_eq!(pair[1].1 - pair[0].1, 10_000_000);
    }
}
