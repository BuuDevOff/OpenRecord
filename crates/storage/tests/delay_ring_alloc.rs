//! The packet store on the delay ring file allocates nothing once warm
//! (TASK.md 17.3a and 17.3d, spec § 15: hot-path allocations once warm,
//! 0): appending, sealing and writing blocks, reading them back through
//! the block cache and the RAM window, on a real file in a temporary
//! folder.
//!
//! A counting global allocator counts the allocations of this test's
//! thread only, so nothing else running at the same time is counted. It
//! lives in an integration test because the library forbids unsafe code.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::services::packet_store::{Cursor, PacketStore, Read, StoreSettings};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_storage::delay_ring::{FsDelayRing, HybridMedium, RingLayout};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn count() {
    // During a thread's teardown the counter may be gone: nothing to
    // count then.
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

// SAFETY: every call forwards to the system allocator with the caller's
// arguments; counting touches only a thread-local integer.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is forwarded as is.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const GOP: i64 = 60;
const FRAME_NS: i64 = 33_333_333;

/// A folder under the system temporary folder, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-storage-delay-ring-alloc-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })
}

/// Frame `index`: a 40 kB keyframe every [`GOP`] frames, 2 to 9 kB
/// otherwise, about 1.3 Mbit/s at 30 fps.
fn frame(index: i64) -> EncodedPacket {
    let keyframe = index % GOP == 0;
    let size = if keyframe {
        40_000
    } else {
        2_000 + usize::try_from(index % 8).unwrap() * 1_000
    };
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: vec![u8::try_from(index % 251).unwrap(); size].into(),
        pts: Timestamp::new(index * 3000, 90_000),
        dts: Timestamp::new(index * 3000, 90_000),
        is_keyframe: keyframe,
    }
}

#[test]
fn storing_and_reading_on_the_ring_file_allocate_nothing_once_warm() {
    let dir = TempDir::new();
    // 1 MiB of file in 64 KiB blocks holds about 6 s of this stream: it
    // wraps many times.
    let layout = RingLayout::new(64 * 1024, 16).unwrap();
    let ring = FsDelayRing::default().create(&dir.0, layout, 2).unwrap();
    let health = ring.health();
    let medium = HybridMedium::new(Box::new(ring), 64 * 1024);
    let (store, mut writer) = PacketStore::new(Box::new(medium), StoreSettings::default());
    writer.begin_epoch(vec![video_track()]).unwrap();
    // One cursor reads each packet as it comes (from the window), one
    // reads in bursts every two seconds (from the file).
    let mut live = store.open_cursor(StreamDelay::OFF).unwrap();
    let mut behind = store
        .open_cursor(StreamDelay::from_seconds(2).unwrap())
        .unwrap();
    let mut payload = Vec::new();
    let frames: Vec<EncodedPacket> = (0..30 * 60).map(frame).collect();

    let mut run = |range: std::ops::Range<usize>| {
        for index in range {
            let capture = Timestamp::from_nanos(i64::try_from(index).unwrap() * FRAME_NS);
            writer.append(0, &frames[index], capture).unwrap();
            drain(&mut live, &mut payload);
            if index % 60 == 59 {
                drain(&mut behind, &mut payload);
            }
        }
    };
    // Warm: every block buffer, the window and the payload buffer at
    // their size. The counter sees those allocations.
    let start = allocations();
    run(0..30 * 30);
    assert!(allocations() > start, "the counter counts");
    let before = allocations();
    run(30 * 30..30 * 60);
    assert_eq!(allocations() - before, 0, "allocations once warm");

    let stats = store.stats();
    assert!(stats.newest > 4 * stats.capacity, "the ring wrapped");
    let report = health.report();
    assert!(report.blocks_read > 0, "the file was read: {report:?}");
    assert_eq!(report.corrupt_blocks, 0);
}

/// Read everything `cursor` has not read yet.
fn drain(cursor: &mut Cursor, payload: &mut Vec<u8>) {
    loop {
        match cursor.next(payload).unwrap() {
            Read::Pending => break,
            Read::Packet(read) => assert_eq!(read.length as usize, payload.len()),
            Read::Epoch(_) | Read::Gap(_) => {}
        }
    }
}
