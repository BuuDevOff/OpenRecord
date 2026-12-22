//! The packet store's hot path allocates nothing once warm (TASK.md
//! 17.2a, ADR-0089 §4): offering a packet to the hand-off, pumping it
//! into the store, evicting, indexing and reading it back with a cursor.
//!
//! A counting global allocator counts the allocations of this test's
//! thread only, so nothing else running at the same time is counted. It
//! lives in an integration test because the library forbids unsafe code.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::services::packet_store::hand_off::{hand_off, HandOffSettings, Offer};
use openrecord_application::services::packet_store::{
    MemoryMedium, PacketStore, Read, StoreSettings,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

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
/// otherwise, as a 6 Mbit/s stream at 30 fps gives.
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
        data: Bytes::from(vec![u8::try_from(index % 251).unwrap(); size]),
        pts: Timestamp::new(index * 3000, 90_000),
        dts: Timestamp::new(index * 3000, 90_000),
        is_keyframe: keyframe,
    }
}

#[test]
fn offering_pumping_storing_and_reading_allocate_nothing_once_warm() {
    // 2 MiB of medium hold about 6 s of this stream; the cursor's 2 s
    // delay plus the 4 s margin keep retention within it, and the medium
    // wraps many times over the run.
    let (store, mut writer) = PacketStore::new(
        Box::new(MemoryMedium::new(2 * 1024 * 1024)),
        StoreSettings::default(),
    );
    let (mut feed, mut intake) = hand_off(HandOffSettings::default());
    let mut cursor = store
        .open_cursor(StreamDelay::from_seconds(2).unwrap())
        .unwrap();
    let mut payload = Vec::new();
    assert_eq!(feed.begin_epoch(vec![video_track()]), Offer::Queued);
    let frames: Vec<EncodedPacket> = (0..30 * 60).map(frame).collect();

    let mut run = |range: std::ops::Range<usize>| {
        for index in range {
            let capture = Timestamp::from_nanos(i64::try_from(index).unwrap() * FRAME_NS);
            assert_eq!(feed.offer(0, &frames[index], capture), Offer::Queued);
            intake.pump(&mut writer, Duration::ZERO).unwrap();
            loop {
                match cursor.next(&mut payload).unwrap() {
                    Read::Pending => break,
                    Read::Packet(read) => assert_eq!(read.length as usize, payload.len()),
                    Read::Epoch(_) | Read::Gap(_) => {}
                }
            }
        }
    };
    // Warm: every medium segment written, every pool chunk and the
    // payload buffer at their size. The counter sees those allocations.
    let start = allocations();
    run(0..30 * 30);
    assert!(allocations() > start, "the counter counts");
    let before = allocations();
    run(30 * 30..30 * 60);
    assert_eq!(allocations() - before, 0, "allocations once warm");

    let stats = store.stats();
    assert!(stats.newest > 4 * stats.capacity, "the medium wrapped");
    assert!(stats.expired_bytes > 0);
    assert_eq!(stats.dropped, 0);
}
