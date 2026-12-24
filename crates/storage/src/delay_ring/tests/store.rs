//! The packet store over the ring file: the same records as over memory
//! through many wraps, a corrupt block skipped by a cursor and by the
//! writer, a disk that refuses writes, and readers on other threads while
//! the writer wraps a real file behind a RAM window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use openrecord_application::services::packet_store::{
    MemoryMedium, PacketStore, Read, StoreError, StoreSettings,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

use super::super::{FsDelayRing, HybridMedium, RingLayout};
use super::{damage, test_ring, Rng};
use crate::test_support::TempDir;

/// A keyframe every 10 frames.
const GOP: i64 = 10;
/// One frame at 30 fps, in nanoseconds.
const FRAME_NS: i64 = 33_333_333;
/// Frames the threaded run writes.
const FRAMES: i64 = 3000;

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 16,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 90_000,
        codec_config: Some(vec![1, 0x64, 0, 0x1f].into()),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// The payload of frame `index`: bytes that name it.
fn payload(index: i64, size: usize) -> Vec<u8> {
    let seed = index.to_le_bytes();
    (0..size)
        .map(|at| seed[at % 8] ^ u8::try_from(at % 251).unwrap_or(0))
        .collect()
}

/// Frame `index` with `size` bytes.
fn frame(index: i64, size: usize) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: payload(index, size).into(),
        pts: Timestamp::new(index * 3000, 90_000),
        dts: Timestamp::new(index * 3000, 90_000),
        is_keyframe: index % GOP == 0,
    }
}

fn captured(index: i64) -> Timestamp {
    Timestamp::from_nanos(5_000_000_000 + index * FRAME_NS)
}

/// The frame a stored packet is, from its dts.
fn index_of(dts: Timestamp) -> i64 {
    dts.ticks / 3000
}

/// The size of frame `index` in the threaded run.
fn size_of(index: i64) -> usize {
    100 + usize::try_from(index * 7919 % 3900).unwrap_or(0)
}

/// Appends and reads of three cursors at seeded random moments, written
/// down as text.
fn seeded_run(medium: Box<dyn PacketMedium>, seed: u64) -> Vec<String> {
    let (store, mut writer) = PacketStore::new(medium, StoreSettings::default());
    writer.begin_epoch(vec![video_track()]).unwrap();
    let mut cursors: Vec<_> = [0, 1, 3]
        .into_iter()
        .map(|seconds| {
            store
                .open_cursor(StreamDelay::from_seconds(seconds).unwrap())
                .unwrap()
        })
        .collect();
    let mut rng = Rng::new(seed);
    let mut log = Vec::new();
    let mut buf = Vec::new();
    for index in 0..1500 {
        let size = rng.length(2500) + 50;
        let at = writer.append(0, &frame(index, size), captured(index));
        log.push(format!("append {index}: {at:?}"));
        for (number, cursor) in cursors.iter_mut().enumerate() {
            for _ in 0..rng.below(3) {
                let read = cursor.next(&mut buf);
                if let Ok(Read::Packet(packet)) = &read {
                    assert_eq!(buf, payload(index_of(packet.dts), buf.len()));
                }
                log.push(format!("cursor {number}: {read:?}"));
                if matches!(read, Err(StoreError::Overrun { .. })) {
                    cursor.seek_oldest();
                }
            }
        }
    }
    log.push(format!("{:?}", store.stats().damaged));
    log
}

#[test]
fn a_store_on_the_ring_reads_what_a_store_in_memory_reads() {
    for seed in [11, 12] {
        let dir = TempDir::new("delay-ring-store-same");
        let (ring, _, _) = test_ring(&dir, 8192, 8, 2);
        let capacity = ring.capacity();
        let health = ring.health();
        let on_ring = seeded_run(Box::new(ring), seed);
        let in_memory = seeded_run(Box::new(MemoryMedium::new(capacity)), seed);
        assert_eq!(on_ring, in_memory, "seed {seed}");
        // Many laps of the ring.
        assert!(health.report().blocks_written > 20 * 8);
        assert_eq!(health.report().corrupt_blocks, 0);

        let dir = TempDir::new("delay-ring-store-window");
        let (ring, _, _) = test_ring(&dir, 8192, 8, 1);
        let windowed = seeded_run(Box::new(HybridMedium::new(Box::new(ring), 20_000)), seed);
        assert_eq!(windowed, in_memory, "seed {seed} behind a window");
    }
}

#[test]
fn a_corrupt_block_is_skipped_by_a_cursor_and_by_the_writer() {
    let dir = TempDir::new("delay-ring-store-corrupt");
    let (ring, file, _) = test_ring(&dir, 8192, 8, 1);
    let health = ring.health();
    let (store, mut writer) = PacketStore::new(Box::new(ring), StoreSettings::default());
    writer.begin_epoch(vec![video_track()]).unwrap();
    // The largest delay keeps everything until the capacity pushes it out.
    let _keep = store.open_cursor(StreamDelay::MAX).unwrap();
    let mut cursor = store.open_cursor(StreamDelay::OFF).unwrap();
    for index in 0..40 {
        writer
            .append(0, &frame(index, 1000), captured(index))
            .unwrap();
    }
    // 40 records of 1064 bytes: blocks 0 to 5, block 5 still in memory.
    damage(&file, 2 * 8192 + 3000);
    cursor.seek_oldest();
    let mut buf = Vec::new();
    let mut read = Vec::new();
    let failure = loop {
        match cursor.next(&mut buf) {
            Ok(Read::Packet(packet)) => {
                assert_eq!(buf, payload(index_of(packet.dts), 1000));
                read.push(index_of(packet.dts));
            }
            Ok(Read::Epoch(_)) => {}
            other => break other,
        }
    };
    assert!(
        matches!(failure, Err(StoreError::Medium(MediumError::Failed(_)))),
        "{failure:?}"
    );
    // Every frame before the damaged block came back, none after it.
    assert_eq!(
        read,
        (0..i64::try_from(read.len()).unwrap()).collect::<Vec<_>>()
    );
    assert!(read.len() >= 15 && read.len() < 24, "{read:?}");
    let report = health.report();
    assert_eq!((report.corrupt_blocks, report.last_corrupt), (1, Some(2)));
    // The cursor skips to the next keyframe past the damage.
    cursor
        .seek_keyframe(captured(30), None)
        .expect("a keyframe at frame 30");
    let mut after = Vec::new();
    loop {
        match cursor.next(&mut buf) {
            Ok(Read::Packet(packet)) => after.push(index_of(packet.dts)),
            Ok(Read::Epoch(_)) => {}
            Ok(Read::Pending) => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(after, (30..40).collect::<Vec<_>>());
    // The writer pushes the damaged records out and goes on.
    for index in 40..120 {
        writer
            .append(0, &frame(index, 1000), captured(index))
            .unwrap();
    }
    assert!(store.stats().damaged >= 1, "{:?}", store.stats());
    cursor.seek_oldest();
    let mut last = None;
    while let Ok(read) = cursor.next(&mut buf) {
        match read {
            Read::Packet(packet) => last = Some(index_of(packet.dts)),
            Read::Epoch(_) => {}
            _ => break,
        }
    }
    assert_eq!(last, Some(119));
}

#[test]
fn a_disk_that_refuses_writes_loses_only_the_refused_records() {
    let dir = TempDir::new("delay-ring-store-full");
    let (ring, _, faults) = test_ring(&dir, 8192, 8, 2);
    let health = ring.health();
    let (store, mut writer) = PacketStore::new(Box::new(ring), StoreSettings::default());
    writer.begin_epoch(vec![video_track()]).unwrap();
    let _keep = store.open_cursor(StreamDelay::MAX).unwrap();
    let mut cursor = store.open_cursor(StreamDelay::OFF).unwrap();
    let mut stored = Vec::new();
    let mut refused = Vec::new();
    let mut index = 0;
    let mut append =
        |index: i64, size: usize, stored: &mut Vec<i64>, refused: &mut Vec<i64>| match writer
            .append(0, &frame(index, size), captured(index))
        {
            Ok(_) => stored.push(index),
            Err(StoreError::Medium(MediumError::Failed(_))) => refused.push(index),
            Err(other) => panic!("{other}"),
        };
    while index < 10 {
        append(index, 1500, &mut stored, &mut refused);
        index += 1;
    }
    // The next block write fails: the record that needs it is refused.
    faults.fail_writes(0, 1);
    while refused.is_empty() {
        append(index, 1500, &mut stored, &mut refused);
        index += 1;
    }
    // A record larger than a block, whose second block write fails: the
    // ring goes back to the first block when the store writes again.
    faults.fail_writes(1, 1);
    append(index, 12_000, &mut stored, &mut refused);
    index += 1;
    assert_eq!(refused.len(), 2, "{refused:?}");
    for _ in 0..30 {
        append(index, 1500, &mut stored, &mut refused);
        index += 1;
    }
    assert_eq!(refused.len(), 2);
    assert_eq!(health.report().write_failures, 2);
    let mut buf = Vec::new();
    let mut read = Vec::new();
    cursor.seek_oldest();
    loop {
        match cursor.next(&mut buf).expect("every stored record reads") {
            Read::Packet(packet) => {
                let index = index_of(packet.dts);
                assert_eq!(buf, payload(index, buf.len()));
                read.push(index);
            }
            Read::Epoch(_) => {}
            Read::Pending => break,
            Read::Gap(gap) => panic!("{gap:?}"),
        }
    }
    let oldest = read[0];
    let expected: Vec<i64> = stored
        .into_iter()
        .filter(|&index| index >= oldest)
        .collect();
    assert_eq!(read, expected);
    assert_eq!(health.report().corrupt_blocks, 0);
}

#[test]
fn readers_on_other_threads_never_see_a_torn_or_corrupt_block() {
    let dir = TempDir::new("delay-ring-store-threads");
    let layout = RingLayout::new(8192, 16).unwrap();
    let ring = FsDelayRing::default()
        .create(dir.path(), layout, 2)
        .unwrap();
    let health = ring.health();
    let medium = HybridMedium::new(Box::new(ring), 24_000);
    let (store, mut writer) = PacketStore::new(Box::new(medium), StoreSettings::default());
    writer.begin_epoch(vec![video_track()]).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let mut cursor = store.open_cursor(StreamDelay::OFF).unwrap();
            let done = Arc::clone(&done);
            thread::spawn(move || {
                let mut buf = Vec::new();
                let (mut packets, mut overruns) = (0_u64, 0_u64);
                let mut last = -1;
                loop {
                    // Asked before the read: once the last frame is written,
                    // nothing pending means that everything was read.
                    let written = done.load(Ordering::Acquire);
                    match cursor.next(&mut buf) {
                        Ok(Read::Packet(packet)) => {
                            let index = index_of(packet.dts);
                            assert_eq!(buf, payload(index, size_of(index)), "frame {index}");
                            assert!(index > last, "{index} after {last}");
                            last = index;
                            packets += 1;
                        }
                        Ok(Read::Epoch(_)) => {}
                        Ok(Read::Pending) if written => break,
                        Ok(Read::Pending) => thread::yield_now(),
                        Err(StoreError::Overrun { .. }) => {
                            overruns += 1;
                            cursor.seek_oldest();
                            last = -1;
                        }
                        Ok(Read::Gap(gap)) => panic!("{gap:?}"),
                        Err(other) => panic!("{other}"),
                    }
                }
                (packets, overruns, last)
            })
        })
        .collect();
    for index in 0..FRAMES {
        writer
            .append(0, &frame(index, size_of(index)), captured(index))
            .unwrap();
    }
    done.store(true, Ordering::Release);
    for reader in readers {
        let (packets, _, last) = reader.join().unwrap();
        assert!(packets > 0);
        assert_eq!(last, FRAMES - 1);
    }
    let report = health.report();
    assert_eq!(report.corrupt_blocks, 0, "{report:?}");
    assert!(report.blocks_written > 3 * 16, "{report:?}");
    drop(store);
    drop(writer);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
