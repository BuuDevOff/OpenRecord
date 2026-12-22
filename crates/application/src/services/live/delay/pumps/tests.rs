//! The scheduler's step over a real store and fake lanes, on a simulated
//! media clock: nothing leaves before the delay is built, everything that
//! leaves is at least the delay old, and the readout says so.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

use super::{timeline_layout, DelayPumps, PlannedLane};
use crate::ports::encoding::AudioCodec;
use crate::ports::muxing::TrackConfig;
use crate::services::delay_multistream::test_support::{
    FailingMedium, FakeLane, Format, Program, Received,
};
use crate::services::delay_protection::fallback::Fault;
use crate::services::packet_store::StoreSettings;
use openrecord_domain::ids::DestinationId;

const DELAY_SECONDS: u32 = 3;
const CAPACITY: u64 = 16 * 1024 * 1024;

fn delay() -> StreamDelay {
    StreamDelay::from_seconds(DELAY_SECONDS).expect("delay")
}

/// `lanes` at the test's delay, destinations 1, 2, and so on.
fn planned<L>(lanes: Vec<L>) -> Vec<PlannedLane<L>> {
    lanes
        .into_iter()
        .zip(1..)
        .map(|(lane, id)| PlannedLane {
            destination: DestinationId::from_raw(id),
            delay: delay(),
            lane,
        })
        .collect()
}

/// The media clock the guards read, set by the test.
struct Clock(Arc<ManualMediaClock>);

impl Clock {
    fn new() -> Self {
        Self(Arc::new(ManualMediaClock::new()))
    }

    fn dyn_clock(&self) -> Arc<dyn MediaClock> {
        Arc::clone(&self.0) as Arc<dyn MediaClock>
    }

    /// Set the clock to `now` (ns) and return it as a time.
    fn at(&self, now: i64) -> Timestamp {
        let at = Timestamp::from_nanos(now);
        self.0.set(at).expect("time");
        at
    }
}

/// The capture time of what `packet` carries.
fn capture_of(program: &Program, packet: &Received) -> i64 {
    let (track, frame) = packet.content;
    if track == 0 {
        program.video_capture(frame)
    } else {
        program.audio_capture(frame)
    }
}

/// Every packet `lane` got left at least the delay after its capture.
fn assert_never_early(program: &Program, lane: &FakeLane) {
    for packet in lane.received() {
        let capture = capture_of(program, &packet);
        assert!(
            packet.at_ns - capture >= i64::from(DELAY_SECONDS) * 1_000_000_000,
            "{packet:?} left {} ns after its capture",
            packet.at_ns - capture
        );
    }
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
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(lanes.to_vec()),
        &clock.dyn_clock(),
    );

    // Nothing stored yet: building, nothing sent, never protected.
    let readout = pumps.step(clock.at(0));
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
        let readout = pumps.step(clock.at(now));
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
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
    let first_frame = program.video;
    let started = program.now(first_frame);
    let mut now = started;
    while now - started < i64::from(DELAY_SECONDS + 2) * 1_000_000_000 {
        now = program.step();
        lane.set_now(now);
        pumps.step(clock.at(now));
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
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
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
        readout = Some(pumps.step(clock.at(now)));
    }
    let readout = readout.expect("a step");
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.current, Duration::ZERO);
    assert_eq!(lane.received().len(), 0);
}

#[test]
fn a_scheduler_running_ahead_of_the_clock_sends_nothing_early_and_suspends_the_lane() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lane = Arc::new(FakeLane::default());
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
    // The scheduler believes the clock is ten seconds later than it is:
    // the feeds splice and release by that time, the guards by the clock.
    let ahead = 10_000_000_000;
    let mut last = None;
    for _ in 0..(3 * Format::DEFAULT.gop) {
        let now = program.step();
        lane.set_now(now);
        clock.at(now);
        last = Some(pumps.step(Timestamp::from_nanos(now + ahead)));
    }
    let readout = last.expect("a step");
    assert_never_early(&program, &lane);
    assert_eq!(lane.received().len(), 0, "a packet left early");
    assert_eq!(pumps.feeds().len(), 1);
    let guarded = pumps.feeds()[0].lane();
    assert_eq!(guarded.suspended(), Some(Fault::GuardRefused));
    assert_eq!(guarded.counts().cleared, 0);
    assert!(guarded.counts().refused > 0);
    assert!(guarded.withheld() > 0, "the feed went on pushing");
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.state.protection, ProtectionState::Active);
    assert_eq!(pumps.suspended().collect::<Vec<_>>(), [Fault::GuardRefused]);
}

#[test]
fn a_scheduler_in_step_with_the_clock_is_never_refused() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lanes = [Arc::new(FakeLane::default()), Arc::new(FakeLane::default())];
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(lanes.to_vec()),
        &clock.dyn_clock(),
    );
    for _ in 0..(i64::from(DELAY_SECONDS + 4) * Format::DEFAULT.gop) {
        let now = program.step();
        for lane in &lanes {
            lane.set_now(now);
        }
        pumps.step(clock.at(now));
    }
    for (feed, lane) in pumps.feeds().iter().zip(&lanes) {
        let counts = feed.lane().counts();
        assert_eq!(counts.refused, 0);
        assert_eq!(feed.lane().suspended(), None);
        assert_eq!(
            counts.cleared,
            u64::try_from(lane.received().len()).expect("count")
        );
        assert_ne!(counts.cleared, 0);
        assert_never_early(&program, lane);
    }
}

#[test]
fn a_new_encoder_session_behind_the_delay_suspends_the_lane_and_sends_none_of_it() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lane = Arc::new(FakeLane::default());
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
    let run = |program: &mut Program, pumps: &mut DelayPumps<Arc<FakeLane>>, frames| {
        let mut readout = None;
        for _ in 0..frames {
            let now = program.step();
            lane.set_now(now);
            readout = Some(pumps.step(clock.at(now)));
        }
        readout.expect("a step")
    };
    let readout = run(
        &mut program,
        &mut pumps,
        i64::from(DELAY_SECONDS + 2) * Format::DEFAULT.gop,
    );
    assert_eq!(readout.state.output, OutputState::Delayed);
    let first_epoch = lane.received().len();
    assert_ne!(first_epoch, 0);
    // The encoder restarts: a new epoch, with its own sequence headers.
    let switched_at = program.video;
    program.epoch = program
        .writer
        .begin_epoch(Format::DEFAULT.tracks())
        .expect("epoch");
    let readout = run(
        &mut program,
        &mut pumps,
        i64::from(DELAY_SECONDS + 3) * Format::DEFAULT.gop,
    );
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(
        pumps.suspended().collect::<Vec<_>>(),
        [Fault::ProfileChanged]
    );
    assert_never_early(&program, &lane);
    for packet in lane.received() {
        let (track, frame) = packet.content;
        if track == 0 {
            assert!(frame < switched_at, "frame {frame} of the new session left");
        }
    }
}

#[test]
fn a_store_that_cannot_be_read_suspends_the_lane_for_good() {
    let (medium, fail) = FailingMedium::new(CAPACITY);
    let mut program = Program::over(Format::DEFAULT, Box::new(medium), StoreSettings::default());
    let lane = Arc::new(FakeLane::default());
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
    for _ in 0..(i64::from(DELAY_SECONDS + 2) * Format::DEFAULT.gop) {
        let now = program.step();
        lane.set_now(now);
        pumps.step(clock.at(now));
    }
    assert_ne!(lane.received().len(), 0);
    fail.store(true, Ordering::SeqCst);
    let mut readout = None;
    for _ in 0..Format::DEFAULT.gop {
        let now = program.step();
        lane.set_now(now);
        readout = Some(pumps.step(clock.at(now)));
    }
    assert_eq!(pumps.suspended().collect::<Vec<_>>(), [Fault::DiskLost]);
    // The disk answers again: the lane stays suspended until the stream
    // stops.
    fail.store(false, Ordering::SeqCst);
    let before = lane.received().len();
    for _ in 0..(2 * Format::DEFAULT.gop) {
        let now = program.step();
        lane.set_now(now);
        readout = Some(pumps.step(clock.at(now)));
    }
    assert_eq!(lane.received().len(), before);
    assert_eq!(readout.expect("a step").state.output, OutputState::Failed);
    assert_never_early(&program, &lane);
}

#[test]
fn each_lane_plays_its_own_delay_from_one_store() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let short = Arc::new(FakeLane::default());
    let long = Arc::new(FakeLane::default());
    let clock = Clock::new();
    let seconds = |s| StreamDelay::from_seconds(s).expect("delay");
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        vec![
            PlannedLane {
                destination: DestinationId::from_raw(1),
                delay: seconds(2),
                lane: Arc::clone(&short),
            },
            PlannedLane {
                destination: DestinationId::from_raw(2),
                delay: seconds(5),
                lane: Arc::clone(&long),
            },
        ],
        &clock.dyn_clock(),
    );
    let mut each = Vec::new();
    let mut short_first = false;
    let mut readout = None;
    for _ in 0..(8 * Format::DEFAULT.gop) {
        let now = program.step();
        short.set_now(now);
        long.set_now(now);
        readout = Some(pumps.step(clock.at(now)));
        pumps.destinations(clock.at(now), &mut each);
        assert_eq!(each.len(), 2);
        if !short.received().is_empty() && long.received().is_empty() {
            short_first = true;
            let waiting = each
                .iter()
                .find(|lane| lane.destination == DestinationId::from_raw(2))
                .expect("the long lane");
            assert_eq!(waiting.output, OutputState::Priming);
            assert!(waiting.current < seconds(5).duration());
        }
    }
    assert!(short_first, "the shorter delay was built first");
    let readout = readout.expect("a step");
    assert_eq!(readout.target, seconds(5), "the stream reads its longest");
    assert_eq!(readout.state.output, OutputState::Delayed);
    for (lane, delay) in [(&short, 2_i64), (&long, 5)] {
        assert_ne!(lane.received().len(), 0);
        for packet in lane.received() {
            let capture = capture_of(&program, &packet);
            assert!(
                packet.at_ns - capture >= delay * 1_000_000_000,
                "{packet:?}"
            );
        }
    }
    for lane in &each {
        assert_eq!(lane.output, OutputState::Delayed);
        assert!(lane.current >= lane.target.duration());
        assert_eq!(lane.below_minimum, None);
    }
}

#[test]
fn every_one_of_many_channels_is_fed_at_the_same_delay() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lanes: Vec<_> = (0..40).map(|_| Arc::new(FakeLane::default())).collect();
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(lanes.clone()),
        &clock.dyn_clock(),
    );
    let mut readout = None;
    for _ in 0..(i64::from(DELAY_SECONDS + 2) * Format::DEFAULT.gop) {
        let now = program.step();
        for lane in &lanes {
            lane.set_now(now);
        }
        readout = Some(pumps.step(clock.at(now)));
    }
    let readout = readout.expect("a step");
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_eq!(pumps.feeds().len(), lanes.len());
    for lane in &lanes {
        assert_ne!(lane.received().len(), 0, "a channel got nothing");
    }
}

#[test]
fn a_store_that_stops_receiving_plays_what_it_holds_then_says_nothing_is_sent() {
    const SECOND: i64 = 1_000_000_000;
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let lane = Arc::new(FakeLane::default());
    let clock = Clock::new();
    let mut pumps = DelayPumps::new(
        program.store.clone(),
        planned(vec![Arc::clone(&lane)]),
        &clock.dyn_clock(),
    );
    let mut now = 0;
    for _ in 0..(i64::from(DELAY_SECONDS + 2) * Format::DEFAULT.gop) {
        now = program.step();
        lane.set_now(now);
        pumps.step(clock.at(now));
    }
    // The writer stops for good; only the clock goes on.
    let newest = program.video - 1;
    let lag = pumps.feeds()[0].effective_delay().expect("spliced");
    let dry = program.video_capture(newest) + i64::try_from(lag.as_nanos()).expect("lag");
    let mut failed_at = None;
    while now < dry + 4 * SECOND {
        now += 20_000_000;
        lane.set_now(now);
        let readout = pumps.step(clock.at(now));
        match readout.state.output {
            OutputState::Delayed => {
                assert_eq!(readout.state.storage, StorageHealth::Healthy);
                assert!(failed_at.is_none(), "protected again without content");
            }
            OutputState::Failed => {
                assert_eq!(readout.state.storage, StorageHealth::Degraded);
                assert_eq!(readout.current, Duration::ZERO);
                failed_at.get_or_insert(now);
            }
            other => panic!("unexpected output {other:?}"),
        }
    }
    let failed_at = failed_at.expect("the readout never said that nothing is sent");
    assert!(failed_at >= dry + SECOND, "said before the content ran out");
    assert_eq!(
        pumps.suspended().collect::<Vec<_>>(),
        [Fault::WorkerCrashed]
    );
    // Everything stored was played first, none of it early.
    assert!(lane
        .received()
        .iter()
        .any(|packet| packet.content == (0, newest)));
    assert_never_early(&program, &lane);
}
