//! The scheduler's step over a real store and fake lanes, on a simulated
//! media clock: nothing leaves before the delay is built, everything that
//! leaves is at least the delay in force old, the times of a connection
//! only grow, and the readout says what plays, through every change the
//! user makes while the stream runs.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

use super::{DelayPumps, LaneEffects, PlannedLane, Start};
use crate::ports::encoding::AudioCodec;
use crate::ports::instant_delay::DelayReadout;
use crate::ports::muxing::TrackConfig;
use crate::ports::preferences::{DelayEffectsPreferences, DelayProfile};
use crate::ports::streaming::StreamPacket;
use crate::services::delay_controller::{DelayMailbox, Lowering, StopChoice, TargetCommand};
use crate::services::delay_flashback::director::DelayMarks;
use crate::services::delay_multistream::test_support::{
    FailingMedium, FakeLane, Format, Program, Received,
};
use crate::services::delay_timeline::feed::FedLane;
use crate::services::delay_timeline::{GivenBefore, TrackEnd};
use crate::services::live::delay::clip::ClipEnd;
use crate::services::packet_store::StoreSettings;
use openrecord_domain::ids::DestinationId;

const DELAY_SECONDS: u32 = 3;
const CAPACITY: u64 = 16 * 1024 * 1024;
const SECOND: i64 = 1_000_000_000;

fn seconds(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

fn delay() -> StreamDelay {
    seconds(DELAY_SECONDS)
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

/// Every packet `lane` got from `since` on left at least `delay` after its
/// capture.
fn assert_never_early(program: &Program, lane: &FakeLane, delay: StreamDelay, since: i64) {
    for packet in lane.received() {
        if packet.at_ns < since {
            continue;
        }
        let capture = capture_of(program, &packet);
        assert!(
            packet.at_ns - capture >= i64::from(delay.seconds()) * SECOND,
            "{packet:?} left {} ns after its capture",
            packet.at_ns - capture
        );
    }
}

/// A program, its clock and pumps, stepped together.
struct Rig<L> {
    program: Program,
    clock: Clock,
    pumps: DelayPumps<L>,
    now: i64,
}

impl Rig<Arc<FakeLane>> {
    /// A program that starts with `lanes` delayed.
    fn new(lanes: &[Arc<FakeLane>]) -> Self {
        let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
        Self::over(program, planned(lanes.to_vec()))
    }
}

impl<L: FedLane> Rig<L> {
    fn over(program: Program, lanes: Vec<PlannedLane<L>>) -> Self {
        let clock = Clock::new();
        let pumps = DelayPumps::new(program.store.clone(), lanes, &clock.dyn_clock());
        Self {
            program,
            clock,
            pumps,
            now: 0,
        }
    }

    /// Encode and store `frames`, stepping after each.
    fn run(&mut self, lanes: &[Arc<FakeLane>], frames: i64) -> DelayReadout {
        let mut readout = DelayReadout::OFF;
        for _ in 0..frames {
            self.now = self.program.step();
            for lane in lanes {
                lane.set_now(self.now);
            }
            readout = self.pumps.step(self.clock.at(self.now));
        }
        readout
    }

    fn seconds(&mut self, lanes: &[Arc<FakeLane>], seconds: i64) -> DelayReadout {
        self.run(lanes, seconds * Format::DEFAULT.gop)
    }

    fn mailbox(&self, at: usize) -> DelayMailbox {
        self.pumps.lanes[at].mailbox.clone()
    }

    fn target(&self, command: TargetCommand) {
        for lane in &self.pumps.lanes {
            lane.mailbox
                .post_target(command.confirmed())
                .expect("posted");
        }
    }
}

fn lane() -> Arc<FakeLane> {
    Arc::new(FakeLane::default())
}

/// What the scheduler may wait for: the packet itself, never past it, and
/// nothing while a lane does anything but play at its delay.
#[test]
fn the_next_packet_is_known_while_every_lane_plays_at_its_delay() {
    let lanes = [lane(), lane()];
    let mut rig = Rig::new(&lanes);
    assert_eq!(rig.pumps.next_due_ns(), None);
    rig.seconds(&lanes, 1);
    assert_eq!(rig.pumps.next_due_ns(), None, "it fills");
    rig.seconds(&lanes, 12);
    let sent = |lanes: &[Arc<FakeLane>]| lanes[0].received().len();
    for _ in 0..200 {
        rig.run(&lanes, 1);
        let due = rig.pumps.next_due_ns().expect("it plays");
        assert!(due > rig.now);
        let before = sent(&lanes);
        for (at, more) in [(due - 1, false), (due, true)] {
            for lane in &lanes {
                lane.set_now(at);
            }
            rig.pumps.step(rig.clock.at(at));
            assert_eq!(sent(&lanes) > before, more);
        }
    }
    // One lane alone builds more delay.
    rig.mailbox(1)
        .post_target(TargetCommand::to(StreamDelay::MAX).confirmed())
        .expect("posted");
    rig.run(&lanes, 1);
    assert_eq!(rig.pumps.next_due_ns(), None);
}

#[test]
fn every_lane_waits_for_the_delay_then_gets_only_content_at_least_the_delay_old() {
    let lanes = [lane(), lane()];
    let mut rig = Rig::new(&lanes);

    // Nothing stored yet: building, nothing sent, never protected.
    let readout = rig.pumps.step(rig.clock.at(0));
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(readout.state.protection, ProtectionState::Requested);
    assert_eq!(readout.build_left, Some(delay().duration()));

    let mut built_at = None;
    let mut last_left = None;
    for _ in 0..i64::from(DELAY_SECONDS + 3) * Format::DEFAULT.gop {
        let readout = rig.run(&lanes, 1);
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
                built_at.get_or_insert(rig.now);
            }
            other => panic!("unexpected output {other:?}"),
        }
    }
    let built_at = built_at.expect("the delay was built");
    let origin = rig.program.video_capture(0);
    assert!(built_at - origin >= i64::from(DELAY_SECONDS) * SECOND);
    for (lane, guarded) in lanes.iter().zip(rig.pumps.lanes()) {
        assert_ne!(lane.received().len(), 0);
        assert_eq!(lane.rejected(), 0);
        assert_never_early(&rig.program, lane, delay(), 0);
        let counts = guarded.counts();
        assert_eq!(counts.refused, 0);
        assert!(counts.cleared >= lane.received().len() as u64);
    }
}

#[test]
fn content_stored_before_the_delay_started_is_never_read() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    // Ten seconds stored before the delay started.
    for _ in 0..(10 * Format::DEFAULT.gop) {
        program.step();
    }
    let lanes = [lane()];
    let first_frame = program.video;
    let first_after = program.video_capture(first_frame);
    let mut rig = Rig::over(program, planned(lanes.to_vec()));
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    let received = lanes[0].received();
    assert_ne!(received.len(), 0);
    for packet in received {
        // Audio up to one frame before the first keyframe covers it.
        assert!(
            capture_of(&rig.program, &packet) + Format::DEFAULT.audio_frame_ns() >= first_after,
            "{packet:?} was stored before the delay started"
        );
    }
}

#[test]
fn tracks_a_lane_cannot_carry_say_the_delay_failed_and_nothing_leaves() {
    let format = Format::DEFAULT;
    let mut program = Program::new(format, CAPACITY, StoreSettings::default());
    let mut tracks = format.tracks();
    if let TrackConfig::Audio(audio) = &mut tracks[1] {
        audio.codec = AudioCodec::Flac;
    }
    program.epoch = program.writer.begin_epoch(tracks).expect("epoch");
    let lanes = [lane()];
    let mut rig = Rig::over(program, planned(lanes.to_vec()));
    let readout = rig.seconds(&lanes, 5);
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.current, Duration::ZERO);
    assert_eq!(lanes[0].received().len(), 0);
}

#[test]
fn the_recording_s_own_tracks_never_reach_a_channel() {
    // Two audio tracks stored, the stream carries the first alone.
    let format = Format {
        audio_tracks: 2,
        ..Format::DEFAULT
    };
    let program = Program::new(format, CAPACITY, StoreSettings::default());
    let lanes = [lane()];
    let clock = Clock::new();
    let mut pumps =
        DelayPumps::new(program.store.clone(), Vec::new(), &clock.dyn_clock()).with_stream_audio(1);
    for planned in planned(lanes.to_vec()) {
        pumps.add(planned, Start::WithStream, DelayMailbox::new(false));
    }
    let mut rig = Rig {
        program,
        clock,
        pumps,
        now: 0,
    };
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    let tracks: Vec<u8> = lanes[0]
        .received()
        .iter()
        .map(|got| got.content.0)
        .collect();
    assert!(tracks.contains(&0) && tracks.contains(&1));
    assert!(!tracks.contains(&2), "a track of the recording left");
}

#[test]
fn a_scheduler_running_ahead_of_the_clock_sends_nothing_early_and_the_output_fails() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    // The scheduler believes the clock is ten seconds later than it is:
    // the controllers release by that time, the guards by the clock.
    let ahead = 10 * SECOND;
    let mut last = None;
    for _ in 0..(3 * Format::DEFAULT.gop) {
        let now = rig.program.step();
        lanes[0].set_now(now);
        rig.clock.at(now);
        last = Some(rig.pumps.step(Timestamp::from_nanos(now + ahead)));
    }
    let readout = last.expect("a step");
    assert_eq!(lanes[0].received().len(), 0, "a packet left early");
    let guarded = rig.pumps.lanes().next().expect("a lane");
    assert_eq!(guarded.counts().cleared, 0);
    assert!(guarded.counts().refused > 0);
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.state.protection, ProtectionState::Violated);
}

#[test]
fn a_new_encoder_session_behind_the_delay_never_leaves() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_ne!(lanes[0].received().len(), 0);
    // The encoder restarts: a new epoch, with its own sequence headers.
    let switched_at = rig.program.video;
    rig.program.epoch = rig
        .program
        .writer
        .begin_epoch(Format::DEFAULT.tracks())
        .expect("epoch");
    // What the viewers saw already plays while the store holds it, then
    // nothing: never the new session.
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::ProtectedFallback);
    let readout = rig.seconds(&lanes, 15);
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(lanes[0].rejected(), 0);
    assert_never_early(&rig.program, &lanes[0], delay(), 0);
    for packet in lanes[0].received() {
        let (track, frame) = packet.content;
        if track == 0 {
            assert!(frame < switched_at, "frame {frame} of the new session left");
        }
    }
}

#[test]
fn a_store_that_cannot_be_read_stops_the_output_for_good() {
    let (medium, fail) = FailingMedium::new(CAPACITY);
    let program = Program::over(Format::DEFAULT, Box::new(medium), StoreSettings::default());
    let lanes = [lane()];
    let mut rig = Rig::over(program, planned(lanes.to_vec()));
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_ne!(lanes[0].received().len(), 0);
    fail.store(true, Ordering::SeqCst);
    let readout = rig.seconds(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_eq!(readout.state.storage, StorageHealth::Failed);
    // The disk answers again: nothing more is sent until the stream stops.
    fail.store(false, Ordering::SeqCst);
    let before = lanes[0].received().len();
    let readout = rig.seconds(&lanes, 2);
    assert_eq!(lanes[0].received().len(), before);
    assert_eq!(readout.state.output, OutputState::Failed);
    assert_never_early(&rig.program, &lanes[0], delay(), 0);
}

#[test]
fn each_lane_plays_its_own_delay_from_one_store() {
    let (short, long) = (lane(), lane());
    let lanes = [Arc::clone(&short), Arc::clone(&long)];
    let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let mut plan = planned(lanes.to_vec());
    plan[0].delay = seconds(2);
    plan[1].delay = seconds(5);
    let mut rig = Rig::over(program, plan);
    let mut each = Vec::new();
    let mut short_first = false;
    let mut readout = DelayReadout::OFF;
    for _ in 0..(8 * Format::DEFAULT.gop) {
        readout = rig.run(&lanes, 1);
        rig.pumps
            .destinations(Timestamp::from_nanos(rig.now), &mut each);
        assert_eq!(each.len(), 2);
        if !short.received().is_empty() && long.received().is_empty() {
            short_first = true;
            assert_eq!(each[1].destination, DestinationId::from_raw(2));
            assert_eq!(each[1].output, OutputState::Priming);
            assert!(each[1].current < seconds(5).duration());
        }
    }
    assert!(short_first, "the shorter delay was built first");
    assert_eq!(readout.target, seconds(5), "the stream reads its longest");
    assert_eq!(readout.state.output, OutputState::Delayed);
    for (lane, delay) in [(&short, 2), (&long, 5)] {
        assert_ne!(lane.received().len(), 0);
        assert_never_early(&rig.program, lane, seconds(delay), 0);
    }
    for lane in &each {
        assert_eq!(lane.output, OutputState::Delayed);
        assert!(lane.current >= lane.target.duration());
        assert_eq!(lane.below_minimum, None);
    }
}

/// What the user reads against what a viewer gets: the age of the pictures
/// that leave, channel by channel, before and after a change.
#[test]
fn the_delay_shown_is_the_age_of_what_each_channel_gets() {
    let lanes = [lane(), lane()];
    let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let mut plan = planned(lanes.to_vec());
    plan[0].delay = seconds(2);
    plan[1].delay = seconds(5);
    let mut rig = Rig::over(program, plan);
    rig.seconds(&lanes, 8);
    // A frame, whose length is rounded to the nanosecond.
    let frame = Duration::from_nanos(Format::DEFAULT.video_ns(1).unsigned_abs() + 1);
    for changed in [false, true] {
        if changed {
            rig.target(TargetCommand::to(seconds(3)));
            rig.seconds(&lanes, 8);
        }
        let mut each = Vec::new();
        let mut checked = 0;
        for _ in 0..(2 * Format::DEFAULT.gop) {
            let readout = rig.run(&lanes, 1);
            rig.pumps
                .destinations(Timestamp::from_nanos(rig.now), &mut each);
            for (lane, shown) in lanes.iter().zip(&each) {
                assert_eq!(shown.output, OutputState::Delayed);
                let received = lane.received();
                let newest = received.iter().rev().find(|packet| packet.content.0 == 0);
                let newest = newest.expect("a picture");
                let age = newest.at_ns - capture_of(&rig.program, newest);
                let age = Duration::from_nanos(age.unsigned_abs());
                // Never more than there is.
                assert!(
                    shown.current <= age && age <= shown.current + frame,
                    "{age:?} old, {:?} shown",
                    shown.current
                );
                checked += 1;
            }
            // The stream reads the shortest delay any channel plays.
            assert_eq!(
                Some(readout.current),
                each.iter().map(|shown| shown.current).min()
            );
        }
        assert_eq!(checked, 4 * Format::DEFAULT.gop);
    }
}

#[test]
fn every_one_of_many_channels_is_fed_at_the_same_delay() {
    let lanes: Vec<_> = (0..40).map(|_| lane()).collect();
    let mut rig = Rig::new(&lanes);
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    for lane in &lanes {
        assert_ne!(lane.received().len(), 0, "a channel got nothing");
    }
}

#[test]
fn a_store_that_stops_receiving_plays_what_it_holds_then_only_what_was_seen() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    // The writer stops for good; only the clock goes on.
    let newest = rig.program.video - 1;
    let lag = i64::try_from(readout.current.as_nanos()).expect("lag");
    let dry = rig.program.video_capture(newest) + lag;
    let mut now = rig.now;
    let mut fell_back = None;
    while now < dry + 4 * SECOND {
        now += 20_000_000;
        lanes[0].set_now(now);
        let readout = rig.pumps.step(rig.clock.at(now));
        match readout.state.output {
            OutputState::Delayed => {
                assert!(fell_back.is_none(), "protected again without content");
            }
            OutputState::ProtectedFallback => {
                assert_eq!(readout.state.storage, StorageHealth::Degraded);
                fell_back.get_or_insert(now);
            }
            other => panic!("unexpected output {other:?}"),
        }
    }
    let fell_back = fell_back.expect("the readout never said the store is dry");
    assert!(fell_back >= dry + SECOND, "said before the content ran out");
    // Everything stored was played first, none of it early.
    assert!(lanes[0]
        .received()
        .iter()
        .any(|packet| packet.content == (0, newest)));
    assert_eq!(lanes[0].rejected(), 0);
    assert_never_early(&rig.program, &lanes[0], delay(), 0);
}

#[test]
fn a_raise_while_live_fills_with_what_was_seen_and_goes_on_where_it_stopped() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 3);
    let last_seen = lanes[0]
        .received()
        .iter()
        .filter(|got| got.content.0 == 0)
        .map(|got| got.content.1)
        .max()
        .expect("video");
    let asked_at = rig.now;
    rig.target(TargetCommand::to(seconds(6)));
    let readout = rig.run(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::IncreasingDelay);
    assert_eq!(readout.target, seconds(6));
    assert!(readout.build_left.is_some());
    let readout = rig.seconds(&lanes, 5);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_eq!(readout.state.protection, ProtectionState::Active);
    assert!(readout.current >= seconds(6).duration());
    assert!(readout.current < Duration::from_secs(8));
    // From the command on, nothing younger than the new delay.
    assert_never_early(&rig.program, &lanes[0], seconds(6), asked_at + 1);
    let after: Vec<i64> = lanes[0]
        .received()
        .iter()
        .filter(|got| got.at_ns > asked_at && got.content.0 == 0)
        .map(|got| got.content.1)
        .collect();
    assert!(
        after.iter().any(|frame| *frame <= last_seen),
        "the viewers saw nothing while it was built"
    );
    // What had not been seen was not lost: every frame after the last one
    // seen plays, in order.
    let fresh: Vec<i64> = after
        .into_iter()
        .filter(|frame| *frame > last_seen)
        .collect();
    assert_ne!(fresh.len(), 0);
    let expected: Vec<i64> = (last_seen + 1..).take(fresh.len()).collect();
    assert_eq!(fresh, expected);
    assert_eq!(lanes[0].rejected(), 0, "the connection's times only grow");
}

#[test]
fn a_skip_to_a_shorter_delay_lands_within_one_gop_and_gives_what_it_jumped_over() {
    let lanes = [lane(), lane()];
    let mut rig = Rig::new(&lanes);
    rig.target(TargetCommand::to(seconds(8)));
    rig.seconds(&lanes, 12);
    assert!(rig.pumps.take_clips().is_empty());
    let asked_at = rig.now;
    rig.target(TargetCommand::to(seconds(2)).saving_skipped());
    let readout = rig.run(&lanes, 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert!(readout.current >= seconds(2).duration());
    assert!(
        readout.current <= seconds(2).duration() + Duration::from_secs(1),
        "{readout:?}"
    );
    rig.seconds(&lanes, 2);
    assert_never_early(&rig.program, &lanes[0], seconds(2), asked_at);
    assert_eq!(lanes[0].rejected(), 0);

    // The two channels skipped the same content: one span is saved.
    let clips = rig.pumps.take_clips();
    assert_eq!(clips.len(), 1);
    let clip = clips.into_iter().next().expect("a span").clip();
    let clip = clip.expect("the span is still held");
    assert_eq!(clip.tracks().len(), 2);
    assert!(clip.estimate() > 0);
}

#[test]
fn a_gradual_decrease_drops_the_end_of_groups_until_the_delay_is_reached() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 3);
    let asked_at = rig.now;
    rig.target(TargetCommand::to(seconds(1)).by(Lowering::Gradual));
    let readout = rig.run(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::CatchingUp);
    let left = readout.catch_up_left.expect("an estimate");
    // About 2 s of delay to remove, 10 % of each second at a time.
    assert!(left >= Duration::from_secs(17), "{left:?}");
    assert!(left <= Duration::from_secs(28), "{left:?}");
    let mut readout = readout;
    let mut spent = 0;
    while readout.state.output == OutputState::CatchingUp {
        assert!(readout.current >= seconds(1).duration());
        readout = rig.run(&lanes, 1);
        spent += 1;
        assert!(spent < 40 * Format::DEFAULT.gop, "it never caught up");
    }
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert!(readout.current < seconds(2).duration() + Duration::from_millis(1));
    assert_never_early(&rig.program, &lanes[0], seconds(1), asked_at);
    assert_eq!(lanes[0].rejected(), 0);
}

#[test]
fn a_return_to_live_ends_the_protection_and_the_stream_goes_on() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    rig.target(TargetCommand::return_to_live(Lowering::Skip));
    let readout = rig.seconds(&lanes, 1);
    assert_eq!(readout, DelayReadout::OFF);
    let mut each = Vec::new();
    rig.pumps
        .destinations(Timestamp::from_nanos(rig.now), &mut each);
    assert_eq!(each[0].output, OutputState::Disabled);
    assert!(
        each[0].current <= Duration::from_secs(1),
        "at most one group of frames behind: {:?}",
        each[0].current
    );
    let before = lanes[0].received().len();
    rig.seconds(&lanes, 1);
    assert!(lanes[0].received().len() > before);
    assert_eq!(lanes[0].rejected(), 0);

    // Protected again while live: what is captured from now on waits.
    let boundary = rig.now;
    rig.target(TargetCommand::to(seconds(4)));
    let readout = rig.seconds(&lanes, 8);
    assert_eq!(readout.state.output, OutputState::Delayed);
    for packet in lanes[0].received() {
        let capture = capture_of(&rig.program, &packet);
        if capture > boundary {
            assert!(packet.at_ns - capture >= 4 * SECOND, "{packet:?}");
        }
    }
}

#[test]
fn reconnections_resume_at_a_stored_keyframe_and_never_add_up_to_a_longer_delay() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    for at in 0..20_i64 {
        lanes[0].ask_seek();
        let before = lanes[0].received().len();
        // A different place in the group each time.
        let readout = rig.run(&lanes, 3 + at);
        let first = lanes[0].received()[before];
        assert!(first.keyframe, "{first:?}");
        assert_eq!(readout.state.output, OutputState::Delayed);
        assert!(readout.current >= delay().duration());
        assert!(
            readout.current <= delay().duration() + Duration::from_millis(1_001),
            "after {at} reconnections: {readout:?}"
        );
    }
    assert_eq!(lanes[0].rejected(), 0);
    assert_never_early(&rig.program, &lanes[0], delay(), 0);
}

/// A lane the producers fed before.
struct Taken {
    lane: Arc<FakeLane>,
    before: GivenBefore,
}

impl FedLane for Taken {
    fn push(&self, packet: StreamPacket) {
        self.lane.push(packet);
    }

    fn given_before(&self) -> GivenBefore {
        self.before.clone()
    }

    fn wants_seek(&self) -> bool {
        self.lane.wants_seek()
    }
}

/// Everything `program` stored so far, pushed to `lane` as the producers
/// do.
fn stream_live(program: &Program, lane: &FakeLane) -> GivenBefore {
    let mut cursor = program.store.open_cursor(StreamDelay::OFF).expect("cursor");
    cursor.seek_oldest();
    let mut before = GivenBefore {
        video: None,
        audio: vec![None],
    };
    let mut payload = Vec::new();
    loop {
        let read = cursor.next(&mut payload).expect("held");
        let crate::services::packet_store::Read::Packet(record) = read else {
            if read == crate::services::packet_store::Read::Pending {
                return before;
            }
            continue;
        };
        let packet = record.packet(bytes::Bytes::copy_from_slice(&payload));
        let end = Some(TrackEnd {
            pts: packet.pts,
            dts: packet.dts,
        });
        lane.set_now(record.capture.ticks);
        if record.track == 0 {
            before.video = end;
            lane.push(StreamPacket::video(packet));
        } else {
            before.audio[0] = end;
            lane.push(StreamPacket::audio(0, packet));
        }
    }
}

#[test]
fn a_channel_taken_over_while_live_repeats_what_was_seen_until_its_delay_is_built() {
    // The replay buffer kept the last seconds in the store.
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    let mut now = 0;
    for _ in 0..(4 * Format::DEFAULT.gop + 7) {
        now = program.step();
    }
    let shown = lane();
    let before = stream_live(&program, &shown);
    let lanes = [Arc::clone(&shown)];
    let live = shown.received().len();
    let mut rig = Rig::over(program, Vec::new());
    rig.now = now;
    rig.clock.at(now);
    rig.pumps.add(
        PlannedLane {
            destination: DestinationId::from_raw(1),
            delay: delay(),
            lane: Taken {
                lane: Arc::clone(&shown),
                before,
            },
        },
        Start::TakenOver {
            since_ns: 0,
            until_ns: now,
        },
        DelayMailbox::new(false),
    );
    let boundary = now;
    let readout = rig.run(&lanes, 2);
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(readout.state.protection, ProtectionState::Requested);
    assert!(
        shown.received().len() > live,
        "nothing was sent while the delay is built"
    );
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_eq!(readout.state.protection, ProtectionState::Active);
    assert_eq!(shown.rejected(), 0, "the connection's times only grow");
    let mut fresh = 0;
    for packet in &shown.received()[live..] {
        let capture = capture_of(&rig.program, packet);
        if capture >= boundary {
            fresh += 1;
            assert!(
                packet.at_ns - capture >= i64::from(DELAY_SECONDS) * SECOND,
                "{packet:?} was captured after the delay was asked"
            );
        }
    }
    assert!(fresh > 0);
}

#[test]
fn a_replay_never_shows_what_was_captured_before_the_stream_started() {
    // The replay buffer ran with a recording: the store holds content from
    // before the stream. Chosen by the controller, then by its director.
    for chosen in [None, Some(DelayEffectsPreferences::DEFAULT)] {
        let smart = chosen.is_some();
        let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
        for _ in 0..(3 * Format::DEFAULT.gop) {
            program.step();
        }
        let since = program.now(program.video - Format::DEFAULT.gop / 2);
        let mut now = 0;
        for _ in 0..(4 * Format::DEFAULT.gop) {
            now = program.step();
        }
        let shown = lane();
        let before = stream_live(&program, &shown);
        let lanes = [Arc::clone(&shown)];
        let live = shown.received().len();
        let mut rig = Rig::over(program, Vec::new());
        rig.pumps = rig.pumps.with_effects(LaneEffects {
            chosen,
            ..LaneEffects::default()
        });
        rig.now = now;
        rig.clock.at(now);
        rig.pumps.add(
            PlannedLane {
                destination: DestinationId::from_raw(1),
                delay: delay(),
                lane: Taken {
                    lane: Arc::clone(&shown),
                    before,
                },
            },
            Start::TakenOver {
                since_ns: since,
                until_ns: now,
            },
            DelayMailbox::new(false),
        );
        rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
        let replayed: Vec<i64> = shown.received()[live..]
            .iter()
            .filter(|packet| packet.content.0 == 0)
            .map(|packet| capture_of(&rig.program, packet))
            .filter(|capture| *capture < now)
            .collect();
        assert!(!replayed.is_empty(), "smart {smart}: nothing was replayed");
        let oldest = replayed.iter().min().unwrap();
        assert!(*oldest >= since, "smart {smart}: {oldest} before {since}");
    }
}

/// "Never replay" holds in every profile: the one that opens no codec
/// replays the last moments itself, less what the user marked.
#[test]
fn a_moment_marked_never_to_be_replayed_is_not_replayed_in_any_profile() {
    for profile in [
        DelayProfile::Competitive,
        DelayProfile::Balanced,
        DelayProfile::Cinematic,
    ] {
        let lanes = [lane()];
        let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
        let marks = DelayMarks::default();
        let mut rig = Rig::over(program, Vec::new());
        rig.pumps = rig.pumps.with_effects(LaneEffects {
            marks: marks.clone(),
            chosen: Some(DelayEffectsPreferences::DEFAULT.within(profile)),
            ..LaneEffects::default()
        });
        for planned in planned(lanes.to_vec()) {
            rig.pumps
                .add(planned, Start::WithStream, DelayMailbox::new(false));
        }
        // The replay buffer keeps what the viewers saw.
        let _kept = rig.program.store.open_cursor(seconds(60)).expect("cursor");
        // Viewers saw nine seconds. Marked: from 0.5 s to 1.5 s, and from
        // 3.5 s to 7.5 s, past what a raise by two seconds lets out.
        rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 9);
        let private = [(15, 45), (105, 225)].map(|(from, to)| {
            (
                rig.program.video_capture(from),
                rig.program.video_capture(to),
            )
        });
        for (from, to) in private {
            marks.exclude(from, to);
        }
        let asked_at = rig.now;
        rig.target(TargetCommand::to(seconds(DELAY_SECONDS + 2)));
        rig.run(&lanes, 2 * Format::DEFAULT.gop - 5);
        let replayed: Vec<Received> = lanes[0]
            .received()
            .into_iter()
            .filter(|got| got.at_ns > asked_at)
            .collect();
        assert!(!replayed.is_empty(), "{profile:?}: nothing was replayed");
        for packet in replayed.iter().filter(|got| got.content.0 == 0) {
            let capture = capture_of(&rig.program, packet);
            assert!(
                !private
                    .iter()
                    .any(|(from, to)| (*from..*to).contains(&capture)),
                "{profile:?}: {packet:?} was marked never to be replayed"
            );
        }
        assert_eq!(lanes[0].rejected(), 0);
    }
}

#[test]
fn a_channel_taken_over_with_nothing_stored_waits_silently_and_starts_at_a_keyframe() {
    let mut program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
    // It streamed 100 frames that no store holds.
    program.video = 3 * Format::DEFAULT.gop + 10;
    program.audio = 170;
    let shown = lane();
    let hz = Format::DEFAULT.rate.num;
    let last = TrackEnd {
        pts: Timestamp::new((program.video - 1) * Format::DEFAULT.frame_ticks(), hz),
        dts: Timestamp::new((program.video - 1) * Format::DEFAULT.frame_ticks(), hz),
    };
    let boundary = program.now(program.video);
    let lanes = [Arc::clone(&shown)];
    let mut rig = Rig::over(program, Vec::new());
    rig.now = boundary;
    rig.clock.at(boundary);
    rig.pumps.add(
        PlannedLane {
            destination: DestinationId::from_raw(1),
            delay: delay(),
            lane: Taken {
                lane: Arc::clone(&shown),
                before: GivenBefore {
                    video: Some(last),
                    audio: vec![None],
                },
            },
        },
        Start::TakenOver {
            since_ns: 0,
            until_ns: boundary,
        },
        DelayMailbox::new(false),
    );
    let readout = rig.seconds(&lanes, 2);
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(shown.received().len(), 0);
    let readout = rig.seconds(&lanes, 5);
    assert_eq!(readout.state.output, OutputState::Delayed);
    let first = shown.received()[0];
    assert!(first.keyframe);
    assert!(
        first.dts.as_nanos().unwrap() > last.dts.as_nanos().unwrap(),
        "{first:?} goes back before what the channel was given"
    );
    assert_never_early(&rig.program, &shown, delay(), 0);
}

#[test]
fn finishing_plays_everything_captured_before_the_command_and_nothing_after() {
    let lanes = [lane(), lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    let until = rig.now;
    for lane in 0..2 {
        rig.mailbox(lane).post_stop(StopChoice::Finish);
    }
    let readout = rig.run(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Stopping);
    let countdown = readout.countdown.expect("a countdown");
    assert!(countdown > Duration::from_secs(2), "{countdown:?}");
    assert!(!rig.pumps.all_ended());
    assert_eq!(rig.pumps.take_ended(), []);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert!(rig.pumps.all_ended());
    assert_eq!(
        rig.pumps.take_ended(),
        [DestinationId::from_raw(1), DestinationId::from_raw(2)]
    );
    for lane in &lanes {
        let newest = lane
            .received()
            .iter()
            .filter(|got| got.content.0 == 0)
            .map(|got| capture_of(&rig.program, got))
            .max()
            .expect("video");
        assert_eq!(newest, until, "to the last frame before the command");
    }
    let sent = lanes[0].received().len();
    rig.seconds(&lanes, 1);
    assert_eq!(lanes[0].received().len(), sent, "nothing after its end");
}

#[test]
fn a_stop_that_saves_what_is_left_gives_it_from_the_last_packet_played() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    let asked_at = rig.now;
    rig.mailbox(0).post_stop(StopChoice::SaveRemaining);
    rig.pumps.step(rig.clock.at(asked_at));
    assert!(rig.pumps.all_ended());
    let clips = rig.pumps.take_clips();
    assert_eq!(clips.len(), 1);
    let clip = clips.into_iter().next().expect("a span");
    assert_eq!(clip.end(), ClipEnd::Captured(asked_at));
    // The store let go of nothing meanwhile.
    rig.seconds(&lanes, 10);
    assert!(clip.clip().is_ok());
}

#[test]
fn a_channel_that_finished_and_starts_again_is_behind_its_delay_again() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    rig.mailbox(0).post_stop(StopChoice::Finish);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert!(rig.pumps.all_ended());
    let sent = lanes[0].received().len();
    let again = rig.now;
    lanes[0].ask_seek();
    let readout = rig.seconds(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Priming);
    assert_eq!(lanes[0].received().len(), sent);
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert!(lanes[0].received().len() > sent);
    assert_eq!(lanes[0].rejected(), 0);
    assert_never_early(&rig.program, &lanes[0], delay(), again);
}

#[test]
fn a_channel_that_ended_alone_says_nothing_of_the_protection_of_the_others() {
    let lanes = [lane(), lane()];
    let mut rig = Rig::new(&lanes);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    rig.mailbox(0).post_stop(StopChoice::Finish);
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(rig.pumps.take_ended(), [DestinationId::from_raw(1)]);
    let readout = rig.seconds(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_eq!(readout.state.protection, ProtectionState::Active);
    assert!(readout.current >= delay().duration(), "{readout:?}");
    // The last one ends too: what is told is a delay that waits.
    rig.mailbox(1).post_stop(StopChoice::SaveRemaining);
    let readout = rig.run(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Armed);
}

/// The user stops a channel in the moment before the scheduler takes its
/// lane in: the channel is behind its delay all the same, and the stop is
/// not lost.
#[test]
fn a_stop_asked_before_a_lane_is_taken_in_ends_it_and_sends_nothing_early() {
    for stop in [StopChoice::Finish, StopChoice::SaveRemaining] {
        let lanes = [lane()];
        let program = Program::new(Format::DEFAULT, CAPACITY, StoreSettings::default());
        let mut rig = Rig::over(program, Vec::new());
        rig.seconds(&[], 1);
        let boundary = rig.now;
        lanes[0].set_now(boundary);
        let mailbox = DelayMailbox::new(false);
        mailbox.post_stop(stop);
        rig.pumps.add(
            PlannedLane {
                destination: DestinationId::from_raw(1),
                delay: delay(),
                lane: Arc::clone(&lanes[0]),
            },
            Start::TakenOver {
                since_ns: 0,
                until_ns: boundary,
            },
            mailbox,
        );
        rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 3);
        for packet in lanes[0].received() {
            let capture = capture_of(&rig.program, &packet);
            assert!(
                capture < boundary || packet.at_ns - capture >= i64::from(DELAY_SECONDS) * SECOND,
                "{stop:?}: {packet:?} left early"
            );
        }
        assert!(rig.pumps.all_ended(), "{stop:?} was lost");
        assert_eq!(rig.pumps.take_ended(), [DestinationId::from_raw(1)]);
    }
}

/// What the slate's video packets carry in place of a track.
const SLATE: u8 = 90;

#[test]
fn the_slate_plays_while_a_delay_is_built_and_no_content_may() {
    let lanes = [lane()];
    let mut rig = Rig::new(&lanes);
    let slate = crate::services::live::delay::lane::tests::slate(30, None);
    // Ready a moment after the stream started, as in the app.
    rig.run(&lanes, 10);
    assert_eq!(lanes[0].received().len(), 0);
    rig.pumps.set_slate(&slate);
    let readout = rig.seconds(&lanes, 1);
    assert_eq!(readout.state.output, OutputState::Priming);
    let received = lanes[0].received();
    assert!(
        received.len() > 30,
        "{} packets of the slate",
        received.len()
    );
    assert!(received.iter().all(|got| got.content.0 >= SLATE));
    rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 1);
    let first = |lane: &FakeLane| {
        lane.received()
            .into_iter()
            .find(|got| got.content.0 == 0)
            .expect("the delayed stream")
    };
    assert!(first(&lanes[0]).keyframe);

    // Raised: nothing the viewers saw is old enough yet, so the slate
    // fills in again, and the stream goes on where it stopped.
    let asked_at = rig.now;
    rig.target(TargetCommand::to(seconds(2 * DELAY_SECONDS)));
    rig.seconds(&lanes, 1);
    let filled: Vec<Received> = lanes[0]
        .received()
        .into_iter()
        .filter(|got| got.at_ns > asked_at)
        .collect();
    assert!(filled.iter().any(|got| got.content.0 == SLATE));
    let readout = rig.seconds(&lanes, i64::from(DELAY_SECONDS) + 2);
    assert_eq!(readout.state.output, OutputState::Delayed);
    assert_eq!(lanes[0].rejected(), 0, "the connection's times only grow");
    for packet in lanes[0].received() {
        if packet.content.0 < SLATE && packet.at_ns > asked_at {
            let capture = capture_of(&rig.program, &packet);
            let delay = 2 * i64::from(DELAY_SECONDS) * SECOND;
            assert!(packet.at_ns - capture >= delay, "{packet:?}");
        }
    }
}
