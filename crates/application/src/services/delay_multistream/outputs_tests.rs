//! Several destinations over real packet stores and fake lanes: a delay
//! and a cursor each, the synchronized mode, one store per profile, and
//! isolation (a stalled, failing, newly enabled or removed destination).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;

use super::outputs::{DelayedDestinations, DestinationsError};
use super::plan::{DelayMode, DelayPlan, DestinationDelay};
use super::test_support::{FailingMedium, FakeLane, Format, Program, Received};
use crate::ports::streaming::Track as StreamTrack;
use crate::services::delay_timeline::feed::{FeedError, FeedState};
use crate::services::packet_store::{StoreError, StoreSettings};

const MIB: u64 = 1024 * 1024;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).expect("delay")
}

fn id(raw: u64) -> DestinationId {
    DestinationId::from_raw(raw)
}

fn seconds_ns(seconds: u32) -> i64 {
    i64::from(seconds) * 1_000_000_000
}

/// A store kept for the content's delay plus one second of margin.
fn tight() -> StoreSettings {
    StoreSettings::new(Duration::from_secs(1), 4096, 16, 16).expect("settings")
}

type Set = DelayedDestinations<&'static str, Arc<FakeLane>>;

/// Write one frame of each program, then pump the set at the clock then.
fn step(set: &mut Set, programs: &mut [&mut Program], lanes: &[&Arc<FakeLane>]) -> i64 {
    let mut now = 0;
    for program in programs.iter_mut() {
        now = program.step();
    }
    for lane in lanes {
        lane.set_now(now);
    }
    set.pump(Timestamp::from_nanos(now));
    now
}

fn video(received: &[Received]) -> Vec<Received> {
    received
        .iter()
        .filter(|seen| seen.track == StreamTrack::Video)
        .copied()
        .collect()
}

/// Check what a lane got: it starts at a keyframe, every packet left at
/// least `target` after its capture and video less than a GOP more, and
/// video frames follow one another but at a splice (a keyframe).
fn check_delayed(program: &Program, lane: &FakeLane, target: StreamDelay) -> usize {
    let format = program.format;
    let received = lane.received();
    assert_eq!(lane.rejected(), 0, "the DTS check holds");
    let frames = video(&received);
    assert!(!frames.is_empty(), "something was sent");
    assert!(frames[0].keyframe, "starts at a keyframe");
    let floor = seconds_ns(target.seconds());
    for seen in &received {
        let (track, index) = seen.content;
        let capture = if track == 0 {
            program.video_capture(index)
        } else {
            program.audio_capture(index)
        };
        let age = seen.at_ns - capture;
        assert!(age >= floor, "{seen:?} left {age} ns after capture");
        if track == 0 {
            assert!(age < floor + format.gop_ns(), "{seen:?}: {age} ns");
        }
    }
    for pair in frames.windows(2) {
        assert!(
            pair[1].content.1 == pair[0].content.1 + 1 || pair[1].keyframe,
            "{pair:?}"
        );
    }
    frames.len()
}

#[test]
fn each_destination_plays_its_own_delay_from_one_store() {
    let mut program = Program::new(Format::DEFAULT, 16 * MIB, StoreSettings::default());
    let mut set = Set::new();
    set.add_store("main", program.store.clone()).expect("store");
    let delays = [(1, 1), (2, 3), (3, 5)];
    let lanes: Vec<Arc<FakeLane>> = delays.iter().map(|_| Arc::default()).collect();
    for ((destination, seconds), lane) in delays.iter().zip(&lanes) {
        let layout = program.format.layout(program.epoch, 1);
        set.add_destination(
            id(*destination),
            &"main",
            program.epoch,
            layout,
            delay(*seconds),
            Arc::clone(lane),
        )
        .expect("destination");
    }
    assert_eq!(
        set.add_destination(
            id(1),
            &"main",
            program.epoch,
            program.format.layout(program.epoch, 1),
            delay(1),
            Arc::default(),
        ),
        Err(DestinationsError::DestinationTaken(id(1)))
    );
    // One cursor per destination; the store keeps the largest delay.
    assert_eq!(set.cursors(&"main").len(), 3);
    assert_eq!(
        program.store.retention(),
        Duration::from_secs(5) + StoreSettings::DEFAULT_GOP_MARGIN
    );
    let refs: Vec<&Arc<FakeLane>> = lanes.iter().collect();
    for _ in 0..(12 * 30) {
        step(&mut set, &mut [&mut program], &refs);
    }
    for ((destination, seconds), lane) in delays.iter().zip(&lanes) {
        let frames = check_delayed(&program, lane, delay(*seconds));
        // Started once its delay was stored, then kept the pace.
        let expected = (12 - i64::from(*seconds)) * 30;
        let count = i64::try_from(frames).unwrap();
        assert!(
            count > expected - 30 && count <= expected + 1,
            "{destination}: {count}"
        );
        let report = set.report(id(*destination)).expect("report");
        assert_eq!(report.state, FeedState::Feeding);
        assert_eq!(report.failures, 0);
        let effective = report.effective.expect("spliced");
        assert!(effective >= delay(*seconds).duration());
        assert!(effective < delay(*seconds).duration() + Duration::from_secs(1));
    }
}

#[test]
fn the_synchronized_mode_sends_the_same_content_at_the_same_time() {
    let mut program = Program::new(Format::DEFAULT, 16 * MIB, StoreSettings::default());
    let plan = DelayPlan {
        mode: DelayMode::Global(delay(3)),
        minimum: Some(delay(2)),
        destinations: vec![
            DestinationDelay::new(id(1), &PlatformId::new("twitch"), delay(0)),
            DestinationDelay::new(id(2), &PlatformId::new("youtube"), delay(0)),
        ],
    }
    .resolve();
    assert!(plan.synchronized());
    let mut set = Set::new();
    set.add_store("main", program.store.clone()).expect("store");
    let lanes = [Arc::<FakeLane>::default(), Arc::<FakeLane>::default()];
    for (resolved, lane) in plan.delays.iter().zip(&lanes) {
        set.add_destination(
            resolved.destination,
            &"main",
            program.epoch,
            program.format.layout(program.epoch, 1),
            resolved.target,
            Arc::clone(lane),
        )
        .expect("destination");
    }
    let refs: Vec<&Arc<FakeLane>> = lanes.iter().collect();
    for _ in 0..(8 * 30) {
        step(&mut set, &mut [&mut program], &refs);
    }
    // Same keyframe, same packets, same times: in step.
    assert_eq!(lanes[0].received(), lanes[1].received());
    check_delayed(&program, &lanes[0], delay(3));

    // One reconnects 20 frames into a GOP: it seeks on its own, so the
    // two may differ by less than one GOP from then on.
    for _ in 0..20 {
        step(&mut set, &mut [&mut program], &refs);
    }
    lanes[1].ask_seek();
    for _ in 0..(4 * 30) {
        step(&mut set, &mut [&mut program], &refs);
    }
    let first = set.report(id(1)).and_then(|r| r.effective).expect("one");
    let second = set.report(id(2)).and_then(|r| r.effective).expect("two");
    let apart = first.abs_diff(second);
    assert!(apart < Duration::from_secs(1), "{apart:?} apart");
    for lane in &lanes {
        check_delayed(&program, lane, delay(3));
    }
}

#[test]
fn each_profile_has_its_own_store_and_retention() {
    let mut landscape = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut portrait = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut set = Set::new();
    set.add_store("landscape", landscape.store.clone())
        .expect("store");
    set.add_store("portrait", portrait.store.clone())
        .expect("store");
    assert_eq!(
        set.add_store("portrait", portrait.store.clone()),
        Err(DestinationsError::ProfileTaken)
    );
    let long = Arc::<FakeLane>::default();
    let short = Arc::<FakeLane>::default();
    set.add_destination(
        id(1),
        &"landscape",
        landscape.epoch,
        landscape.format.layout(landscape.epoch, 1),
        delay(20),
        Arc::clone(&long),
    )
    .expect("long");
    set.add_destination(
        id(2),
        &"portrait",
        portrait.epoch,
        portrait.format.layout(portrait.epoch, 1),
        delay(2),
        Arc::clone(&short),
    )
    .expect("short");
    assert_eq!(
        set.add_destination(
            id(3),
            &"square",
            portrait.epoch,
            portrait.format.layout(portrait.epoch, 1),
            delay(2),
            Arc::default(),
        ),
        Err(DestinationsError::UnknownProfile)
    );
    for _ in 0..(30 * 30) {
        step(
            &mut set,
            &mut [&mut landscape, &mut portrait],
            &[&long, &short],
        );
    }
    // The 20 s destination does not make the other profile keep 20 s.
    assert_eq!(landscape.store.retention(), Duration::from_secs(21));
    assert_eq!(portrait.store.retention(), Duration::from_secs(3));
    let span = portrait.store.stats().span;
    assert!(span < Duration::from_secs(5), "{span:?}");
    check_delayed(&landscape, &long, delay(20));
    check_delayed(&portrait, &short, delay(2));
    assert!(matches!(
        set.remove_store(&"portrait"),
        Err(DestinationsError::ProfileInUse)
    ));
    assert!(set.remove_destination(id(2)));
    assert!(set.remove_store(&"portrait").is_ok());
}

#[test]
fn a_stalled_destination_never_holds_the_store_the_writer_or_the_others() {
    let mut program = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut healthy_set = Set::new();
    let mut stalled_set = Set::new();
    healthy_set
        .add_store("main", program.store.clone())
        .expect("store");
    stalled_set
        .add_store("main", program.store.clone())
        .expect("store");
    let healthy = Arc::<FakeLane>::default();
    let dropping = Arc::<FakeLane>::default();
    let stalled = Arc::<FakeLane>::default();
    let layout = program.format.layout(program.epoch, 1);
    healthy_set
        .add_destination(
            id(1),
            &"main",
            program.epoch,
            layout.clone(),
            delay(2),
            Arc::clone(&healthy),
        )
        .expect("healthy");
    // Its worker is stuck: the lane drops what it gets.
    healthy_set
        .add_destination(
            id(2),
            &"main",
            program.epoch,
            layout.clone(),
            delay(2),
            Arc::clone(&dropping),
        )
        .expect("dropping");
    dropping.stall(true);
    // Its scheduler stopped pumping it after the first seconds.
    stalled_set
        .add_destination(
            id(3),
            &"main",
            program.epoch,
            layout,
            delay(20),
            Arc::clone(&stalled),
        )
        .expect("stalled");
    for frame in 0..(60 * 30) {
        let now = step(
            &mut healthy_set,
            &mut [&mut program],
            &[&healthy, &dropping],
        );
        if frame < 25 * 30 {
            stalled.set_now(now);
            stalled_set.pump(Timestamp::from_nanos(now));
        } else {
            // The cursor left behind keeps nothing: the store holds its
            // retention (the 20 s delay and the margin) and one GOP more.
            let span = program.store.stats().span;
            assert!(span <= Duration::from_secs(22), "{span:?} at {frame}");
        }
    }
    // Every packet was stored; the writer never waited nor dropped.
    let stats = program.store.stats();
    assert_eq!(stats.gaps, 0);
    assert_eq!(
        stats.packets,
        u64::try_from(program.video + program.audio).unwrap()
    );
    assert!(stats.held_bytes <= stats.capacity);
    // The healthy destination kept its pace; the dropping one cost it
    // nothing.
    let frames = check_delayed(&program, &healthy, delay(2));
    assert!(frames >= 57 * 30, "{frames}");
    assert!(dropping.dropped() > 0);
    // The stalled cursor was left behind; pumped again, it is told so and
    // seeks a keyframe still held, at least its delay old.
    let behind = stalled_set.cursors(&"main");
    assert!(behind.iter().any(|cursor| cursor.overrun), "{behind:?}");
    let now = program.step();
    stalled.set_now(now);
    stalled_set.pump(Timestamp::from_nanos(now));
    let report = stalled_set.report(id(3)).expect("report");
    assert!(report.stats.overruns >= 1, "{report:?}");
    assert_eq!(report.failures, 0);
    check_delayed(&program, &stalled, delay(20));
}

#[test]
fn a_failing_store_stops_only_its_own_destinations() {
    let (medium, fail) = FailingMedium::new(16 * MIB);
    let mut broken = Program::over(Format::DEFAULT, Box::new(medium), tight());
    let mut fine = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut set = Set::new();
    set.add_store("broken", broken.store.clone())
        .expect("store");
    set.add_store("fine", fine.store.clone()).expect("store");
    let lost = Arc::<FakeLane>::default();
    let kept = Arc::<FakeLane>::default();
    set.add_destination(
        id(1),
        &"broken",
        broken.epoch,
        broken.format.layout(broken.epoch, 1),
        delay(2),
        Arc::clone(&lost),
    )
    .expect("lost");
    set.add_destination(
        id(2),
        &"fine",
        fine.epoch,
        fine.format.layout(fine.epoch, 1),
        delay(2),
        Arc::clone(&kept),
    )
    .expect("kept");
    for frame in 0..(10 * 30) {
        if frame == 5 * 30 {
            fail.store(true, Ordering::SeqCst);
        }
        step(&mut set, &mut [&mut broken, &mut fine], &[&lost, &kept]);
    }
    let report = set.report(id(1)).expect("report");
    assert!(report.failures > 100, "{report:?}");
    assert!(matches!(
        report.last,
        Some(Err(FeedError::Store(StoreError::Medium(_))))
    ));
    let ok = set.report(id(2)).expect("report");
    assert_eq!(ok.failures, 0);
    let frames = check_delayed(&fine, &kept, delay(2));
    assert!(frames >= 7 * 30, "{frames}");
}

#[test]
fn a_destination_enabled_while_live_starts_behind_its_cursor() {
    let mut program = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut set = Set::new();
    set.add_store("main", program.store.clone()).expect("store");
    let first = Arc::<FakeLane>::default();
    set.add_destination(
        id(1),
        &"main",
        program.epoch,
        program.format.layout(program.epoch, 1),
        delay(2),
        Arc::clone(&first),
    )
    .expect("first");
    for _ in 0..(10 * 30) {
        step(&mut set, &mut [&mut program], &[&first]);
    }
    // The store keeps 3 s; a destination at 8 s is enabled.
    assert_eq!(program.store.retention(), Duration::from_secs(3));
    let enabled_at = program.now(program.video - 1);
    let late = Arc::<FakeLane>::default();
    set.add_destination(
        id(2),
        &"main",
        program.epoch,
        program.format.layout(program.epoch, 1),
        delay(8),
        Arc::clone(&late),
    )
    .expect("late");
    assert_eq!(program.store.retention(), Duration::from_secs(9));
    let mut first_sent = None;
    for _ in 0..(15 * 30) {
        let now = step(&mut set, &mut [&mut program], &[&first, &late]);
        if first_sent.is_none() && !late.received().is_empty() {
            first_sent = Some(now);
        }
        if first_sent.is_none() {
            let report = set.report(id(2)).expect("report");
            assert_eq!(report.state, FeedState::NoKeyframe, "nothing old enough");
        }
    }
    // Nothing until content 8 s old that was still held: what the store
    // kept for 3 s at the enabling, plus the 5 s more to wait.
    let started = first_sent.expect("it started");
    assert!(
        started - enabled_at >= seconds_ns(8) - seconds_ns(3) - Format::DEFAULT.gop_ns(),
        "started {} ns after it was enabled",
        started - enabled_at
    );
    check_delayed(&program, &late, delay(8));
    check_delayed(&program, &first, delay(2));
}

#[test]
fn removing_a_destination_lets_go_of_its_retention() {
    let mut program = Program::new(Format::DEFAULT, 16 * MIB, tight());
    let mut set = Set::new();
    set.add_store("main", program.store.clone()).expect("store");
    let long = Arc::<FakeLane>::default();
    let short = Arc::<FakeLane>::default();
    for (destination, seconds, lane) in [(1, 10, &long), (2, 2, &short)] {
        set.add_destination(
            id(destination),
            &"main",
            program.epoch,
            program.format.layout(program.epoch, 1),
            delay(seconds),
            Arc::clone(lane),
        )
        .expect("destination");
    }
    for _ in 0..(15 * 30) {
        step(&mut set, &mut [&mut program], &[&long, &short]);
    }
    assert!(program.store.stats().span >= Duration::from_secs(11));
    // The 10 s destination failed for good: its cursor closes.
    assert!(set.remove_destination(id(1)));
    assert!(!set.remove_destination(id(1)));
    assert_eq!(program.store.retention(), Duration::from_secs(3));
    assert_eq!(set.destinations(), [id(2)]);
    step(&mut set, &mut [&mut program], &[&short]);
    let span = program.store.stats().span;
    assert!(span < Duration::from_secs(5), "{span:?}");
    for _ in 0..(5 * 30) {
        step(&mut set, &mut [&mut program], &[&short]);
    }
    check_delayed(&program, &short, delay(2));
}
