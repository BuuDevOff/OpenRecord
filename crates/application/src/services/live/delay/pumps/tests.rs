//! The scheduler's step over a real store and fake lanes, on a simulated
//! media clock: nothing leaves before the delay is built, everything that
//! leaves is at least the delay old, and the readout says so.

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;

use super::{timeline_layout, DelayPumps};
use crate::ports::encoding::AudioCodec;
use crate::ports::muxing::TrackConfig;
use crate::services::delay_multistream::test_support::{FakeLane, Format, Program};
use crate::services::packet_store::StoreSettings;

const DELAY_SECONDS: u32 = 3;
const CAPACITY: u64 = 16 * 1024 * 1024;

fn delay() -> StreamDelay {
    StreamDelay::from_seconds(DELAY_SECONDS).expect("delay")
}

#[test]
fn the_layout_counts_the_video_in_its_stored_time_base_and_the_audio_in_its_timescale() {
    let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let layout = timeline_layout(program.epoch, 30, &Format::DEFAULT.tracks()).expect("layout");
    assert_eq!(layout, Format::DEFAULT.layout(program.epoch, 1));
}

#[test]
fn a_stream_whose_audio_is_not_aac_or_has_no_video_first_cannot_be_timed() {
    let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let mut tracks = Format::DEFAULT.tracks();
    if let TrackConfig::Audio(audio) = &mut tracks[1] {
        audio.codec = AudioCodec::Opus;
    }
    assert!(timeline_layout(program.epoch, 30, &tracks).is_none());
    let mut reversed = Format::DEFAULT.tracks();
    reversed.reverse();
    assert!(timeline_layout(program.epoch, 30, &reversed).is_none());
}

#[test]
fn every_lane_waits_for_the_delay_then_gets_only_content_at_least_the_delay_old() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lanes = [Arc::new(FakeLane::default()), Arc::new(FakeLane::default())];
    let mut pumps = DelayPumps::new(program.store.clone(), delay(), lanes.to_vec());

    // Nothing stored yet: building, nothing sent, never protected.
    let readout = pumps.step(Timestamp::from_nanos(0));
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(readout.state.protection, ProtectionState::Requested);
    assert_eq!(readout.build_left, Some(delay().duration()));
    assert!(pumps.feeds().is_empty());

    let gop = i64::from(DELAY_SECONDS + 3) * Format::DEFAULT.gop;
    let mut built_at = None;
    let mut last_left = None;
    for _ in 0..gop {
        let now = program.step();
        for lane in &lanes {
            lane.set_now(now);
        }
        let readout = pumps.step(Timestamp::from_nanos(now));
        assert_eq!(readout.target, delay());
        assert_eq!(readout.state.storage, StorageHealth::Healthy);
        match readout.state.output {
            OutputState::Priming => {
                assert!(built_at.is_none(), "{readout:?}");
                assert_eq!(readout.state.protection, ProtectionState::Requested);
                let left = readout.build_left.expect("time left");
                assert!(last_left.is_none_or(|last| left <= last), "{readout:?}");
                last_left = Some(left);
                for lane in &lanes {
                    assert!(lane.received().is_empty(), "sent before the delay");
                }
            }
            OutputState::Delayed => {
                assert_eq!(readout.state.protection, ProtectionState::Active);
                assert!(readout.current >= delay().duration(), "{readout:?}");
                assert!(readout.build_left.is_none());
                built_at.get_or_insert(now);
            }
            other => panic!("unexpected output {other:?}"),
        }
    }
    let built_at = built_at.expect("the delay was built");
    let origin = program.video_capture(0);
    assert!(built_at - origin >= i64::from(DELAY_SECONDS) * 1_000_000_000);
    assert_eq!(pumps.feeds().len(), 2);
    for lane in &lanes {
        let received = lane.received();
        assert_ne!(received.len(), 0);
        assert_eq!(lane.rejected(), 0);
        for packet in received {
            let (track, frame) = packet.content;
            let capture = if track == 0 {
                program.video_capture(frame)
            } else {
                program.audio_capture(frame)
            };
            assert!(
                packet.at_ns - capture >= i64::from(DELAY_SECONDS) * 1_000_000_000,
                "{packet:?} left {} ns after its capture",
                packet.at_ns - capture
            );
        }
    }
}

#[test]
fn content_stored_before_the_delay_started_is_never_read() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    // Ten seconds stored before the delay started.
    for _ in 0..(10 * Format::DEFAULT.gop) {
        program.step();
    }
    let lane = Arc::new(FakeLane::default());
    let mut pumps = DelayPumps::new(program.store.clone(), delay(), vec![Arc::clone(&lane)]);
    let first_frame = program.video;
    let started = program.now(first_frame);
    let mut now = started;
    while now - started < i64::from(DELAY_SECONDS + 2) * 1_000_000_000 {
        now = program.step();
        lane.set_now(now);
        pumps.step(Timestamp::from_nanos(now));
    }
    let received = lane.received();
    assert_ne!(received.len(), 0);
    let first_after = program.video_capture(first_frame);
    for packet in received {
        let (track, frame) = packet.content;
        let capture = if track == 0 {
            program.video_capture(frame)
        } else {
            program.audio_capture(frame)
        };
        // Audio up to one frame before the first keyframe covers it.
        assert!(
            capture + Format::DEFAULT.audio_frame_ns() >= first_after,
            "{packet:?} was stored before the delay started"
        );
    }
}

#[test]
fn tracks_a_lane_cannot_carry_say_the_delay_failed_and_nothing_leaves() {
    let format = Format::DEFAULT;
    let mut tracks = format.tracks();
    if let TrackConfig::Audio(audio) = &mut tracks[1] {
        audio.codec = AudioCodec::Flac;
    }
    let (store, mut writer) = crate::services::packet_store::PacketStore::new(
        Box::new(crate::services::packet_store::MemoryMedium::new(CAPACITY)),
        StoreSettings::default(),
    );
    let lane = Arc::new(FakeLane::default());
    let mut pumps = DelayPumps::new(store.clone(), delay(), vec![Arc::clone(&lane)]);
    let mut program = Program {
        epoch: writer.begin_epoch(tracks).expect("epoch"),
        format,
        store,
        writer,
        video: 0,
        audio: 0,
    };
    let mut readout = None;
    for _ in 0..(5 * format.gop) {
        let now = program.step();
        readout = Some(pumps.step(Timestamp::from_nanos(now)));
    }
    let readout = readout.expect("a step");
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.current, Duration::ZERO);
    assert_eq!(lane.received().len(), 0);
}
