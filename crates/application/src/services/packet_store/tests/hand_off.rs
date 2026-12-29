//! The hand-off: packets reach the store in order; a full pool or queue
//! drops at once and leaves one gap record before the next packet; an
//! epoch is never lost and no packet lands in the wrong one; a packet
//! larger than the pool, a packet the store refuses and a writer that is
//! gone each end as a gap or a drop, never a wait; a gap the store
//! refuses too is kept until it is written, before any later packet.

use std::sync::atomic::{AtomicU32, Ordering};

use super::super::hand_off::{hand_off, Closed, HandOffSettings, Offer, Pumped, StoreFeed};
use super::*;

const NO_WAIT: Duration = Duration::ZERO;

fn small(slots: usize, max_bytes: usize, chunk: usize) -> HandOffSettings {
    HandOffSettings::new(slots, max_bytes, chunk).expect("settings")
}

/// Every record a fresh cursor reads from the oldest, as
/// `(kind, capture index or dropped count)`.
fn records(store: &PacketStore) -> Vec<Read> {
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    cursor.seek_oldest();
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match cursor.next(&mut buf).expect("read") {
            Read::Pending => return out,
            read => out.push(read),
        }
    }
}

fn capture_of(read: &Read) -> Option<Timestamp> {
    match read {
        Read::Packet(packet) => Some(packet.capture),
        Read::Gap(gap) => Some(gap.capture),
        _ => None,
    }
}

#[test]
fn settings_are_whole_chunks_and_never_zero() {
    let settings = small(4, 1000, 300);
    assert_eq!(settings.max_bytes(), 1200);
    assert_eq!((settings.slots(), settings.chunk()), (4, 300));
    assert!(HandOffSettings::new(0, 1, 1).is_none());
    assert!(HandOffSettings::new(1, 0, 1).is_none());
    assert!(HandOffSettings::new(1, 1, 0).is_none());
    let defaults = HandOffSettings::default();
    assert_eq!(defaults.max_bytes(), HandOffSettings::DEFAULT_MAX_BYTES);
    assert_eq!(defaults.slots(), HandOffSettings::DEFAULT_SLOTS);
}

/// A disk busy for a moment made a hole in the delayed content, and its
/// channel fell back: each packet of the seven audio tracks took 16 KiB.
#[test]
fn a_disk_busy_for_two_seconds_leaves_no_gap_with_every_audio_track() {
    let (mut feed, _intake) = hand_off(HandOffSettings::default());
    let mut tracks = vec![video_track()];
    tracks.extend((0..7).map(|_| audio_track()));
    assert_eq!(feed.begin_epoch(tracks), Offer::Queued);
    // 6 Mbit/s at 60 fps, with a keyframe each second, and 48 kHz AAC.
    for index in 0..120 {
        let bytes = if index % 60 == 0 { 100_000 } else { 11_000 };
        feed.offer(0, &frame(index, bytes), captured(index));
    }
    for index in 0..94 {
        for track in 1..=7 {
            feed.offer(track, &aac(index), captured(index));
        }
    }
    assert_eq!(feed.dropped(), 0);
}

#[test]
fn packets_and_epochs_reach_the_store_in_order() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(small(16, 64 * 1024, 1000));
    assert_eq!(
        feed.begin_epoch(vec![video_track(), audio_track()]),
        Offer::Queued
    );
    for index in 0..5 {
        // Payloads over several chunks come back whole.
        assert_eq!(
            feed.offer(0, &frame(index, 2500), captured(index)),
            Offer::Queued
        );
        assert_eq!(feed.offer(1, &aac(index), captured(index)), Offer::Queued);
    }
    assert_eq!(
        intake.pump(&mut writer, NO_WAIT),
        Ok(Pumped {
            items: 11,
            failed: 0
        })
    );
    let mut cursor = store.open_cursor(StreamDelay::OFF).expect("cursor");
    cursor.seek_oldest();
    let mut buf = Vec::new();
    assert!(matches!(cursor.next(&mut buf), Ok(Read::Epoch(_))));
    for index in 0..5 {
        let Ok(Read::Packet(video)) = cursor.next(&mut buf) else {
            panic!("video {index}");
        };
        assert_eq!((video.track, video.capture), (0, captured(index)));
        assert_eq!(buf, payload(index, 2500));
        assert_eq!(video.pts, frame(index, 0).pts);
        let Ok(Read::Packet(audio)) = cursor.next(&mut buf) else {
            panic!("audio {index}");
        };
        assert_eq!(audio.track, 1);
        assert_eq!(buf, aac(index).data.to_vec());
    }
    assert_eq!(feed.dropped(), 0);
    assert_eq!(intake.pump(&mut writer, NO_WAIT), Ok(Pumped::default()));
}

#[test]
fn a_full_pool_drops_at_once_and_leaves_one_gap() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    // Four chunks of 100 bytes: two packets of 150 bytes fill the pool.
    let (mut feed, mut intake) = hand_off(small(16, 400, 100));
    feed.begin_epoch(vec![video_track()]);
    assert_eq!(feed.offer(0, &frame(0, 150), captured(0)), Offer::Queued);
    assert_eq!(feed.offer(0, &frame(1, 150), captured(1)), Offer::Queued);
    for index in 2..5 {
        assert_eq!(
            feed.offer(0, &frame(index, 150), captured(index)),
            Offer::Dropped
        );
    }
    // A packet that fits what is left still goes.
    assert_eq!(feed.offer(0, &frame(5, 0), captured(5)), Offer::Queued);
    assert_eq!(feed.dropped(), 3);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    assert_eq!(feed.offer(0, &frame(6, 150), captured(6)), Offer::Queued);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    assert_eq!(intake.dropped(), 3);

    let reads = records(&store);
    let captures: Vec<_> = reads.iter().filter_map(capture_of).collect();
    assert_eq!(
        captures,
        [
            captured(0),
            captured(1),
            captured(2),
            captured(5),
            captured(6)
        ]
    );
    assert!(matches!(reads[3], Read::Gap(StoredGap { dropped: 3, .. })));
    assert_eq!(store.stats().dropped, 3);
}

#[test]
fn a_full_queue_drops_at_once() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(small(3, 64 * 1024, 1024));
    assert_eq!(feed.begin_epoch(vec![video_track()]), Offer::Queued);
    assert_eq!(feed.offer(0, &frame(0, 10), captured(0)), Offer::Queued);
    assert_eq!(feed.offer(0, &frame(1, 10), captured(1)), Offer::Queued);
    assert_eq!(feed.offer(0, &frame(2, 10), captured(2)), Offer::Dropped);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    assert_eq!(feed.offer(0, &frame(3, 10), captured(3)), Offer::Queued);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    let captures: Vec<_> = records(&store).iter().filter_map(capture_of).collect();
    assert_eq!(
        captures,
        [captured(0), captured(1), captured(2), captured(3)],
        "the gap stands where frame 2 was"
    );
}

#[test]
fn a_packet_larger_than_the_pool_is_dropped() {
    let (_store, _writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, _intake) = hand_off(small(4, 1000, 100));
    feed.begin_epoch(vec![video_track()]);
    assert_eq!(feed.offer(0, &frame(0, 1001), captured(0)), Offer::Dropped);
    assert_eq!(feed.offer(0, &frame(1, 1000), captured(1)), Offer::Queued);
}

#[test]
fn an_epoch_waits_in_the_feed_and_packets_never_cross_it() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(small(2, 64 * 1024, 1024));
    assert_eq!(feed.begin_epoch(vec![video_track()]), Offer::Queued);
    assert_eq!(feed.offer(0, &frame(0, 10), captured(0)), Offer::Queued);
    // The queue is full: the new epoch waits, and so must its packets.
    assert_eq!(
        feed.begin_epoch(vec![video_track(), audio_track()]),
        Offer::Dropped
    );
    assert_eq!(feed.offer(1, &aac(1), captured(1)), Offer::Dropped);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    // The epoch goes first, then the packet.
    assert_eq!(feed.offer(1, &aac(2), captured(2)), Offer::Queued);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    let reads = records(&store);
    let epochs: Vec<_> = reads
        .iter()
        .filter_map(|read| match read {
            Read::Epoch(epoch) => Some(epoch.get()),
            _ => None,
        })
        .collect();
    assert_eq!(epochs, [1, 2]);
    let Read::Packet(last) = reads.last().copied().expect("records") else {
        panic!("a packet last");
    };
    assert_eq!((last.epoch.get(), last.track), (2, 1));
    let Some(Read::Gap(gap)) = reads.iter().find(|read| matches!(read, Read::Gap(_))) else {
        panic!("a gap");
    };
    assert_eq!(
        (gap.dropped, gap.capture, gap.epoch.get()),
        (1, captured(1), 1)
    );
}

#[test]
fn a_packet_the_store_refuses_becomes_a_gap_of_one() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(small(8, 64 * 1024, 1024));
    feed.begin_epoch(vec![video_track()]);
    // Track 3 does not exist in the epoch.
    assert_eq!(feed.offer(3, &aac(0), captured(0)), Offer::Queued);
    assert_eq!(
        intake.pump(&mut writer, NO_WAIT),
        Ok(Pumped {
            items: 2,
            failed: 1
        })
    );
    assert_eq!(intake.failed(), 1);
    let reads = records(&store);
    assert!(matches!(
        reads.last(),
        Some(Read::Gap(StoredGap { dropped: 1, .. }))
    ));
}

/// Memory that refuses the next writes it is told to: a full disk.
#[derive(Debug)]
struct Refusing {
    inner: MemoryMedium,
    refuse: Arc<AtomicU32>,
}

impl PacketMedium for Refusing {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }

    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        let refused = self
            .refuse
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok();
        if refused {
            return Err(MediumError::Failed("injected: no space left".into()));
        }
        self.inner.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        self.inner.read_at(position, out)
    }
}

#[test]
fn a_gap_the_store_refuses_is_kept_until_it_is_written() {
    let refuse = Arc::new(AtomicU32::new(0));
    let (store, mut writer) = PacketStore::new(
        Box::new(Refusing {
            inner: MemoryMedium::new(1024 * 1024),
            refuse: Arc::clone(&refuse),
        }),
        StoreSettings::default(),
    );
    let (mut feed, mut intake) = hand_off(small(8, 64 * 1024, 1024));
    feed.begin_epoch(vec![video_track()]);
    let mut offer = |feed: &mut StoreFeed, index: i64| {
        feed.offer(0, &frame(index, 10), captured(index));
        intake.pump(&mut writer, NO_WAIT).unwrap()
    };
    offer(&mut feed, 0);
    offer(&mut feed, 1);
    // Frame 2 and its gap are refused, then the gap again with frame 3,
    // which is lost with it; the store takes the gap of both before
    // frame 4.
    refuse.store(3, Ordering::SeqCst);
    assert_eq!(offer(&mut feed, 2).failed, 1);
    assert_eq!(offer(&mut feed, 3).failed, 1);
    assert_eq!(refuse.load(Ordering::SeqCst), 0);
    assert_eq!(offer(&mut feed, 4).failed, 0);
    let reads = records(&store);
    let kinds: Vec<_> = reads
        .iter()
        .filter_map(|read| match read {
            Read::Packet(packet) => Some((0, packet.capture)),
            Read::Gap(gap) => Some((gap.dropped, gap.capture)),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            (0, captured(0)),
            (0, captured(1)),
            (2, captured(2)),
            (0, captured(4)),
        ]
    );
}

#[test]
fn a_gone_writer_drops_and_a_gone_feed_closes() {
    let (_store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, intake) = hand_off(small(8, 64 * 1024, 1024));
    drop(intake);
    assert_eq!(feed.begin_epoch(vec![video_track()]), Offer::Dropped);
    assert_eq!(feed.offer(0, &frame(0, 10), captured(0)), Offer::Dropped);
    assert_eq!(feed.dropped(), 1);

    let (mut feed, mut intake) = hand_off(small(8, 64 * 1024, 1024));
    feed.begin_epoch(vec![video_track()]);
    feed.offer(0, &frame(0, 10), captured(0));
    drop(feed);
    assert_eq!(
        intake.pump(&mut writer, NO_WAIT).map(|pumped| pumped.items),
        Ok(2),
        "what was queued is still written"
    );
    assert_eq!(intake.pump(&mut writer, NO_WAIT), Err(Closed));
}

#[test]
fn the_pool_is_reused_round_after_round() {
    let (store, mut writer) = store(4 * 1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(small(4, 4096, 1024));
    feed.begin_epoch(vec![video_track()]);
    for index in 0..1000 {
        assert_eq!(
            feed.offer(0, &frame(index, 3000), captured(index)),
            Offer::Queued,
            "frame {index}"
        );
        intake.pump(&mut writer, NO_WAIT).expect("pump");
    }
    assert_eq!(feed.dropped(), 0);
    assert_eq!(store.stats().packets, 1000);
}

#[test]
fn the_pool_takes_what_is_queued_at_once_and_no_more() {
    let (store, mut writer) = store(1024 * 1024, DEFAULT_SEGMENT);
    let (mut feed, mut intake) = hand_off(HandOffSettings::default());
    feed.begin_epoch(vec![video_track(), audio_track()]);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    let size = |index: i64| if index % 60 == 0 { 40_000 } else { 5_000 };
    for index in 0..5_000 {
        let queued = feed.offer(0, &frame(index, size(index)), captured(index));
        assert_eq!(queued, Offer::Queued);
        intake.pump(&mut writer, NO_WAIT).expect("pump");
    }
    // The chunks of the largest packet, in one queue entry.
    assert_eq!(feed.used(), (40_000_usize.div_ceil(2 * 1024), 1));

    // A writer that waits still leaves the whole pool to the feed.
    let before = store.stats().packets;
    let held = i64::try_from(HandOffSettings::DEFAULT_MAX_BYTES / 40_960).unwrap();
    for index in 0..held {
        let queued = feed.offer(0, &frame(index, 40_960), captured(5_000 + index));
        assert_eq!(queued, Offer::Queued);
    }
    let over = feed.offer(0, &frame(0, 40_960), captured(5_000 + held));
    assert_eq!(over, Offer::Dropped);
    intake.pump(&mut writer, NO_WAIT).expect("pump");
    let stored = store.stats().packets - before;
    assert_eq!(stored, u64::try_from(held).unwrap());
}
