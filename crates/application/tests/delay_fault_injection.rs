//! Fault injection between the packet store and a protected lane
//! (`TASK.md` 17.6d, in part; ADR-0224): a real store over a medium that
//! fails on demand, a cursor, the leak guard and the fallback order.
//!
//! Each test injects one fault (a gap from a full hand-off, a removed
//! disk, a failed write, a corrupt record, an overrun, a profile change,
//! a reconnect with no stored keyframe), maps what the store says to a
//! [`Fault`], and checks that the fallback plays the slate or suspends
//! the destination, never live, and that no packet reached the lane
//! before its delay. Not covered here: slow reads, a worker crash and
//! the memory cap, which need the scheduler and the store's threads
//! (17.5a, 17.3).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bytes::Bytes;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{MediumError, PacketMedium};
use openrecord_application::services::delay_protection::fallback::{
    decide, DelayedData, FallbackAction, FallbackPolicy, Fault, Flashback, SlateState,
};
use openrecord_application::services::delay_protection::guard::{
    ActiveProtection, LeakGuard, Origin,
};
use openrecord_application::services::delay_timeline::splice::{
    latest_keyframe_not_newer, release_bound_ns, KeyframeKey,
};
use openrecord_application::services::packet_store::{
    Cursor, Epoch, MemoryMedium, PacketStore, Read, StoreError, StoreSettings, StoreWriter,
    HEADER_LEN,
};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};

const FRAME_NS: i64 = 33_333_333;
const GOP: i64 = 30;
const SECOND: i64 = 1_000_000_000;

/// Faults the medium injects on demand.
#[derive(Debug, Default)]
struct Switches {
    fail_reads: AtomicBool,
    fail_writes: AtomicBool,
    flip_next_payload: AtomicBool,
}

#[derive(Debug)]
struct FaultyMedium {
    inner: MemoryMedium,
    switches: Arc<Switches>,
}

impl PacketMedium for FaultyMedium {
    fn capacity(&self) -> u64 {
        self.inner.capacity()
    }

    fn allocated(&self) -> u64 {
        self.inner.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        if self.switches.fail_writes.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("injected: no space left".into()));
        }
        self.inner.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        if self.switches.fail_reads.load(Ordering::SeqCst) {
            return Err(MediumError::Failed("injected: the disk was removed".into()));
        }
        self.inner.read_at(position, out)?;
        if out.len() != HEADER_LEN
            && self
                .switches
                .flip_next_payload
                .swap(false, Ordering::SeqCst)
        {
            if let Some(byte) = out.first_mut() {
                *byte ^= 0xff;
            }
        }
        Ok(())
    }
}

fn track(width: u32) -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::H264,
        width,
        height: 16,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    })
}

fn frame(index: i64) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::LengthPrefixed4,
        data: Bytes::from(vec![u8::try_from(index % 251).unwrap(); 600]),
        pts: Timestamp::new(index, 30),
        dts: Timestamp::new(index, 30),
        is_keyframe: index % GOP == 0,
    }
}

fn capture(index: i64) -> Timestamp {
    Timestamp::from_nanos(index * FRAME_NS)
}

const DELAY_SECONDS: u32 = 5;

/// A store over a faulty medium of `capacity` bytes, with one epoch
/// begun and a cursor at 5 s.
fn store(capacity: u64) -> (StoreWriter, Cursor, Arc<Switches>, Epoch) {
    let switches = Arc::new(Switches::default());
    let medium = FaultyMedium {
        inner: MemoryMedium::new(capacity),
        switches: Arc::clone(&switches),
    };
    let (store, mut writer) = PacketStore::new(Box::new(medium), StoreSettings::default());
    let cursor = store
        .open_cursor(StreamDelay::from_seconds(DELAY_SECONDS).unwrap())
        .unwrap();
    let epoch = writer.begin_epoch(vec![track(16)]).unwrap();
    (writer, cursor, switches, epoch)
}

/// One protected lane: the cursor's reads go through the guard, and the
/// lane keeps what was cleared with the time it left.
struct Lane {
    cursor: Cursor,
    guard: LeakGuard,
    epoch: Epoch,
    sent: Vec<(i64, i64)>,
    payload: Vec<u8>,
}

impl Lane {
    fn new(cursor: Cursor, epoch: Epoch) -> Self {
        let delay = StreamDelay::from_seconds(DELAY_SECONDS).unwrap();
        Self {
            cursor,
            guard: LeakGuard::protected(ActiveProtection::new(0, delay).unwrap()),
            epoch,
            sent: Vec::new(),
            payload: Vec::new(),
        }
    }

    /// Read until nothing is pending or a fault: the scheduler of this
    /// test offers every record at `now`, early or not, and leaves the
    /// guard to hold back what is not due.
    fn run(&mut self, now: i64) -> DelayedData {
        loop {
            let fault = match self.cursor.next(&mut self.payload) {
                Ok(Read::Pending) => return DelayedData::Valid,
                Ok(Read::Epoch(epoch)) if epoch == self.epoch => continue,
                Ok(Read::Epoch(_)) => Fault::ProfileChanged,
                Ok(Read::Gap(_)) => Fault::HandOffFull,
                Ok(Read::Packet(packet)) => {
                    let capture_ns = packet.capture.as_nanos().unwrap();
                    match self.guard.clear((), Origin::Captured { capture_ns }, now) {
                        Ok(_) => {
                            self.sent.push((capture_ns, now));
                            continue;
                        }
                        Err(refused) => Fault::of_refusal(refused.reason),
                    }
                }
                Err(error) => Fault::of_store_error(&error),
            };
            return DelayedData::Unusable(fault);
        }
    }

    /// Nothing that reached the lane left before its delay.
    fn check(&self) {
        let delay = i64::from(DELAY_SECONDS) * SECOND;
        assert!(
            self.sent
                .iter()
                .all(|&(capture, left)| capture + delay <= left),
            "a packet left early"
        );
    }
}

/// The fallback for `delayed` with no flashback, with a matching slate
/// and with none.
fn fallbacks(delayed: DelayedData) -> (FallbackAction, FallbackAction) {
    let policy = FallbackPolicy::default();
    (
        decide(delayed, Flashback::NotAllowed, SlateState::Matching, policy).action,
        decide(
            delayed,
            Flashback::NotAllowed,
            SlateState::NotPrepared,
            policy,
        )
        .action,
    )
}

const SLATE: FallbackAction = FallbackAction::PlaySlate {
    send_sequence_header: false,
};

fn write(writer: &mut StoreWriter, frames: std::ops::Range<i64>) {
    for index in frames {
        writer.append(0, &frame(index), capture(index)).unwrap();
    }
}

/// `now` at which every frame before `frames` is due.
fn due(frames: i64) -> i64 {
    frames * FRAME_NS + i64::from(DELAY_SECONDS) * SECOND
}

#[test]
fn a_gap_from_a_full_hand_off_falls_to_the_slate() {
    let (mut writer, cursor, _, epoch) = store(4 << 20);
    write(&mut writer, 0..100);
    writer.append_gap(3, capture(100)).unwrap();
    write(&mut writer, 103..200);
    let mut lane = Lane::new(cursor, epoch);
    let delayed = lane.run(due(200));
    assert_eq!(delayed, DelayedData::Unusable(Fault::HandOffFull));
    assert_eq!(lane.sent.len(), 100);
    assert_eq!(fallbacks(delayed), (SLATE, FallbackAction::Suspend));
    lane.check();
}

#[test]
fn a_removed_disk_falls_to_the_slate_and_sends_nothing_more() {
    let (mut writer, cursor, switches, epoch) = store(4 << 20);
    write(&mut writer, 0..200);
    let mut lane = Lane::new(cursor, epoch);
    assert_eq!(
        lane.run(due(60)),
        DelayedData::Unusable(Fault::GuardRefused)
    );
    let sent = lane.sent.len();
    switches.fail_reads.store(true, Ordering::SeqCst);
    let delayed = lane.run(due(200));
    assert_eq!(delayed, DelayedData::Unusable(Fault::DiskLost));
    assert_eq!(lane.sent.len(), sent);
    assert_eq!(fallbacks(delayed), (SLATE, FallbackAction::Suspend));
    lane.check();
}

#[test]
fn a_failed_write_is_refused_and_the_cursor_reads_what_was_held() {
    let (mut writer, cursor, switches, epoch) = store(4 << 20);
    write(&mut writer, 0..90);
    switches.fail_writes.store(true, Ordering::SeqCst);
    let error = writer.append(0, &frame(90), capture(90)).unwrap_err();
    assert_eq!(Fault::of_store_error(&error), Fault::DiskLost);
    assert_eq!(fallbacks(DelayedData::Unusable(Fault::DiskLost)).0, SLATE);
    let mut lane = Lane::new(cursor, epoch);
    assert_eq!(lane.run(due(1_000)), DelayedData::Valid);
    assert_eq!(lane.sent.len(), 90);
    lane.check();
}

#[test]
fn a_corrupt_record_falls_to_the_slate_until_the_next_keyframe() {
    let (mut writer, cursor, switches, epoch) = store(4 << 20);
    write(&mut writer, 0..120);
    let mut lane = Lane::new(cursor, epoch);
    switches.flip_next_payload.store(true, Ordering::SeqCst);
    let delayed = lane.run(due(120));
    assert!(matches!(
        delayed,
        DelayedData::Unusable(Fault::CorruptRecord)
    ));
    assert_eq!(fallbacks(delayed), (SLATE, FallbackAction::Suspend));
    // Valid again from the next stored keyframe: the slate gives way to
    // delayed content, which never skips past the delay.
    let at = lane.cursor.position() + 1;
    let keyframe = lane.cursor.seek_keyframe_from(at, Some(epoch)).unwrap();
    assert_eq!(keyframe.capture, capture(GOP));
    assert_eq!(lane.run(due(120)), DelayedData::Valid);
    assert_eq!(lane.sent.len(), 120 - usize::try_from(GOP).unwrap());
    lane.check();
}

#[test]
fn a_cursor_the_writer_overran_falls_to_the_slate() {
    // 64 kB hold about 100 frames of 600 bytes: a stalled cursor is
    // overrun long before 1000 frames.
    let (mut writer, cursor, _, epoch) = store(64 * 1024);
    write(&mut writer, 0..1_000);
    let mut lane = Lane::new(cursor, epoch);
    let delayed = lane.run(due(1_000));
    assert_eq!(delayed, DelayedData::Unusable(Fault::Overrun));
    assert_eq!(lane.sent, []);
    assert_eq!(fallbacks(delayed), (SLATE, FallbackAction::Suspend));
}

#[test]
fn a_profile_change_behind_the_cursor_needs_a_slate_of_the_new_profile() {
    let (mut writer, cursor, _, epoch) = store(4 << 20);
    write(&mut writer, 0..60);
    writer.begin_epoch(vec![track(32)]).unwrap();
    write(&mut writer, 60..120);
    let mut lane = Lane::new(cursor, epoch);
    let delayed = lane.run(due(120));
    assert_eq!(delayed, DelayedData::Unusable(Fault::ProfileChanged));
    assert_eq!(lane.sent.len(), 60);
    // The slate prepared for the old profile does not fit the new one;
    // with its own sequence header it plays only if 17.1a allows it.
    let policy = FallbackPolicy::default();
    for slate in [SlateState::Mismatch, SlateState::OwnSequenceHeader] {
        assert_eq!(
            decide(delayed, Flashback::OtherEpochOnly, slate, policy).action,
            FallbackAction::Suspend
        );
    }
    let allowed = FallbackPolicy {
        own_sequence_header_allowed: true,
    };
    assert_eq!(
        decide(
            delayed,
            Flashback::OtherEpochOnly,
            SlateState::OwnSequenceHeader,
            allowed
        )
        .action,
        FallbackAction::PlaySlate {
            send_sequence_header: true
        }
    );
    lane.check();
}

#[test]
fn a_reconnect_with_no_stored_keyframe_falls_to_the_slate() {
    let (mut writer, cursor, _, epoch) = store(4 << 20);
    write(&mut writer, 0..120);
    let delay = StreamDelay::from_seconds(DELAY_SECONDS).unwrap();
    let keys: Vec<KeyframeKey> = (0..120)
        .step_by(usize::try_from(GOP).unwrap())
        .map(|index| KeyframeKey {
            epoch: epoch.get(),
            capture_ns: capture(index).as_nanos().unwrap(),
        })
        .collect();
    // Reconnecting 4 s into the stream with a 5 s delay: nothing was
    // captured at or before now - 5 s.
    let now = 4 * SECOND;
    let bound = release_bound_ns(now, delay).unwrap();
    let choice = latest_keyframe_not_newer(keys.iter().copied(), epoch.get(), bound);
    let fault = Fault::of_keyframe_choice(choice).unwrap();
    assert_eq!(fault, Fault::NoStoredKeyframe);
    let mut lane = Lane::new(cursor, epoch);
    assert!(lane
        .cursor
        .seek_keyframe(Timestamp::from_nanos(bound), Some(epoch))
        .is_none());
    assert_eq!(
        fallbacks(DelayedData::Unusable(fault)),
        (SLATE, FallbackAction::Suspend)
    );
    // Once enough is stored, the reconnect finds its keyframe and the
    // lane sends only what is due.
    let now = due(GOP);
    let bound = release_bound_ns(now, delay).unwrap();
    assert!(Fault::of_keyframe_choice(latest_keyframe_not_newer(
        keys.iter().copied(),
        epoch.get(),
        bound
    ))
    .is_none());
    let keyframe = lane
        .cursor
        .seek_keyframe(Timestamp::from_nanos(bound), Some(epoch))
        .unwrap();
    assert_eq!(keyframe.capture, capture(GOP));
    assert_eq!(
        lane.run(now),
        DelayedData::Unusable(Fault::GuardRefused),
        "frames after the keyframe are not due yet"
    );
    assert_eq!(lane.sent.len(), 1);
    lane.check();
}

#[test]
fn store_errors_a_cursor_can_get_all_have_a_fault() {
    for error in [
        StoreError::Overrun {
            position: 1,
            oldest: 2,
        },
        StoreError::Corrupt { position: 1 },
        StoreError::Medium(MediumError::Failed("gone".into())),
    ] {
        let fault = Fault::of_store_error(&error);
        assert_ne!(
            decide(
                DelayedData::Unusable(fault),
                Flashback::NotAllowed,
                SlateState::NotPrepared,
                FallbackPolicy::default()
            )
            .action,
            FallbackAction::ContinueDelayed
        );
    }
}
