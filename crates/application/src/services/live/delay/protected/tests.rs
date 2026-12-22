//! The leak guard in front of a delayed lane, on a manual media clock:
//! what passes, what is refused, and the fallback order on this path.

use std::sync::Arc;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

use super::{fall_back, ProtectedLane};
use crate::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::streaming::StreamPacket;
use crate::services::delay_multistream::test_support::FakeLane;
use crate::services::delay_protection::fallback::{FallbackAction, Fault};
use crate::services::delay_protection::guard::GuardError;
use crate::services::delay_timeline::feed::FedLane;

const SECOND: i64 = 1_000_000_000;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

/// A video packet the fake lane reads back as `frame`.
fn packet(frame: i64) -> StreamPacket {
    let mut data = vec![0_u8];
    data.extend_from_slice(&frame.to_le_bytes());
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(data),
        pts: Timestamp::new(frame, 30),
        dts: Timestamp::new(frame, 30),
        is_keyframe: true,
    })
}

fn protected(
    seconds: u32,
) -> (
    ProtectedLane<Arc<FakeLane>>,
    Arc<FakeLane>,
    Arc<ManualMediaClock>,
) {
    let lane = Arc::new(FakeLane::default());
    let clock = Arc::new(ManualMediaClock::new());
    let guarded = ProtectedLane::new(
        Arc::clone(&lane),
        delay(seconds),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .expect("protected");
    (guarded, lane, clock)
}

#[test]
fn a_delay_of_zero_is_no_protection() {
    let clock: Arc<dyn MediaClock> = Arc::new(ManualMediaClock::new());
    let made = ProtectedLane::new(FakeLane::default(), StreamDelay::OFF, clock);
    assert_eq!(made.err(), Some(GuardError::ZeroDelay));
}

#[test]
fn content_passes_once_the_delay_old_on_the_guards_own_clock() {
    let (guarded, lane, clock) = protected(30);
    clock
        .set(Timestamp::from_nanos(100 * SECOND))
        .expect("time");
    // Exactly the delay old passes.
    guarded.push_captured(packet(1), 70 * SECOND);
    assert_eq!(lane.received().len(), 1);
    assert_eq!(guarded.suspended(), None);
    // One nanosecond younger is refused and suspends the lane.
    guarded.push_captured(packet(2), 70 * SECOND + 1);
    assert_eq!(lane.received().len(), 1);
    assert_eq!(guarded.suspended(), Some(Fault::GuardRefused));
    assert_eq!(guarded.counts().cleared, 1);
    assert_eq!(guarded.counts().refused, 1);
    // Suspended: even old content is withheld from now on.
    guarded.push_captured(packet(3), 0);
    assert_eq!(lane.received().len(), 1);
    assert_eq!(guarded.withheld(), 1);
}

#[test]
fn content_from_long_before_the_start_is_not_taken_for_already_public() {
    // The boundary sits before anything the store can hold: no content of
    // a delayed stream went out live.
    let (guarded, lane, clock) = protected(30);
    clock.set(Timestamp::from_nanos(10 * SECOND)).expect("time");
    guarded.push_captured(packet(1), -1_000 * SECOND);
    assert_eq!(lane.received().len(), 1);
    guarded.push_captured(packet(2), i64::MIN + 1);
    assert_eq!(lane.received().len(), 2);
    guarded.push_captured(packet(3), 10 * SECOND);
    assert_eq!(lane.received().len(), 2);
    assert_eq!(guarded.suspended(), Some(Fault::GuardRefused));
}

#[test]
fn a_packet_without_a_capture_time_is_refused() {
    let (guarded, lane, clock) = protected(5);
    clock
        .set(Timestamp::from_nanos(1_000 * SECOND))
        .expect("time");
    guarded.push(packet(1));
    assert_eq!(lane.received().len(), 0);
    assert_eq!(guarded.suspended(), Some(Fault::GuardRefused));
    assert_eq!(guarded.withheld(), 1);
}

#[test]
fn every_fault_ends_in_a_suspended_lane_on_this_path_and_never_in_live() {
    for fault in Fault::ALL {
        assert_eq!(fall_back(fault), FallbackAction::Suspend, "{fault:?}");
        let (guarded, lane, clock) = protected(5);
        clock
            .set(Timestamp::from_nanos(1_000 * SECOND))
            .expect("time");
        assert_eq!(guarded.fault(fault), FallbackAction::Suspend);
        assert_eq!(guarded.suspended(), Some(fault));
        guarded.push_captured(packet(1), 0);
        assert_eq!(lane.received().len(), 0);
        // A later fault keeps the first one named.
        guarded.fault(Fault::DiskFull);
        assert_eq!(guarded.suspended(), Some(fault));
    }
}

#[test]
fn a_seek_the_lane_asks_for_reaches_the_feed() {
    let (guarded, lane, _clock) = protected(5);
    assert!(!guarded.wants_seek());
    lane.ask_seek();
    assert!(guarded.wants_seek());
    assert!(!guarded.wants_seek());
}
