//! The effects of Instant Delay in the controller (`TASK.md` 17.7a to
//! 17.7d, ADR-0301): the user's clip as filler, replays and skips chosen by
//! a director, a replay made again in slow motion, and a catch-up at a
//! higher speed. The lane's codecs are scripted: what it is asked to make,
//! when it is ready and how it ends is the test's.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::services::delay_flashback::skip::SkipJump;
use crate::services::delay_flashback::spans::MarkKind;

/// What a [`Scripted`] director was asked and answers. It is not `Send` in
/// truth: the tests run on one thread.
#[derive(Debug, Default)]
struct Script {
    /// The replays it chooses, in order; none once they are used up.
    replays: Vec<(u64, u64)>,
    asked: Vec<ReplayAsk<u32>>,
    /// Marked spans to jump over: from and to a position.
    jumps: Vec<(u64, u64)>,
    sent: Vec<i64>,
    cuts: usize,
}

#[derive(Debug, Clone)]
struct Scripted {
    script: std::sync::Arc<std::sync::Mutex<Script>>,
    /// Keyframes by position.
    keys: Vec<Keyframe<u32>>,
}

impl Scripted {
    fn key(&self, position: u64) -> Keyframe<u32> {
        *self
            .keys
            .iter()
            .find(|key| key.position == position)
            .expect("a keyframe")
    }
}

impl DelayDirector<u32> for Scripted {
    fn chooses_replays(&self) -> bool {
        true
    }

    fn replay(&mut self, ask: &ReplayAsk<u32>) -> Option<(Keyframe<u32>, Keyframe<u32>)> {
        let mut script = self.script.lock().unwrap();
        script.asked.push(*ask);
        if script.replays.is_empty() {
            return None;
        }
        let (from, to) = script.replays.remove(0);
        Some((self.key(from), self.key(to)))
    }

    fn sent(&mut self, capture_ns: i64) {
        self.script.lock().unwrap().sent.push(capture_ns);
    }

    fn cut(&mut self) {
        self.script.lock().unwrap().cuts += 1;
    }

    fn skip(&mut self, ask: &SkipAsk<u32>) -> Option<SkipJump<u32>> {
        let script = self.script.lock().unwrap();
        let (from, to) = *script
            .jumps
            .iter()
            .find(|(from, _)| *from >= ask.next_position)?;
        Some(SkipJump {
            leave: self.key(from),
            resume: self.key(to),
            kind: MarkKind::Menu,
        })
    }
}

/// The keyframes a feed that starts at `start` stores in its first
/// `count` GOPs.
fn keys_of(start: i64, count: usize) -> Vec<Keyframe<u32>> {
    let store = Rc::new(RefCell::new(StoreData::default()));
    let mut feed = Feed::new(start);
    feed.until(&store, start + i64::try_from(count).unwrap() * GOP);
    let keys = store
        .borrow()
        .recs
        .iter()
        .filter(|rec| rec.key)
        .map(key_of)
        .collect();
    keys
}

type Shared = std::sync::Arc<std::sync::Mutex<Script>>;

/// A rig whose director plays `script`, over a stream that goes live at
/// [`START`].
fn directed(settings: ControllerSettings, script: Script) -> (Rig, Shared, Vec<Keyframe<u32>>) {
    let script = std::sync::Arc::new(std::sync::Mutex::new(script));
    let keys = keys_of(START, 300);
    let mut rig = Rig::with(true, settings);
    let director = Scripted {
        script: std::sync::Arc::clone(&script),
        keys: keys.clone(),
    };
    let store = std::mem::replace(
        &mut rig.ctl,
        DelayController::new(
            FakeSource(Rc::clone(&rig.store)),
            GuardedLane::new(RecLane::default()),
            rig.mailbox.clone(),
            settings,
        )
        .unwrap(),
    );
    rig.ctl = store.with_director(Box::new(director));
    (rig, script, keys)
}

fn retiming(percent: u16) -> Retiming {
    Retiming {
        speed: Speed::from_percent(percent).unwrap(),
        marked: percent < 100,
    }
}

/// The segments spliced from log index `from` on.
fn segments(rig: &Rig, from: usize) -> Vec<Segment> {
    rig.lane().log[from..]
        .iter()
        .filter_map(|event| match event {
            LaneEvent::Splice(segment) => Some(*segment),
            _ => None,
        })
        .collect()
}

#[test]
fn the_users_clip_fills_a_delay_being_built_from_when_it_is_ready() {
    let mut rig = Rig::live_for(true, 20);
    let from = rig.lane().log.len();
    rig.set(30);
    assert_eq!(rig.status().filler, Filler::Replay, "not prepared yet");
    rig.run(5 * S);
    rig.ctl.lane_mut().inner_mut().clip_ready = true;
    rig.tick();
    assert_eq!(rig.status().filler, Filler::Clip);
    let slates = rig
        .lane()
        .count(|event| matches!(event, LaneEvent::Slate(_)));
    rig.run(5 * S);
    assert!(
        rig.lane()
            .count(|event| matches!(event, LaneEvent::Slate(_)))
            > slates + 40
    );
    rig.run(25 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert_eq!(
        segments(&rig, from),
        [Segment::Replay, Segment::Clip, Segment::Delayed]
    );
}

#[test]
fn a_fault_replays_first_and_the_clip_stands_in_for_the_slate() {
    // History to replay: it comes before the clip.
    let mut rig = Rig::live_for(true, 60);
    rig.set(10);
    rig.run(15 * S);
    rig.ctl.lane_mut().inner_mut().clip_ready = true;
    let next = rig.lane().delayed().last().unwrap().1.position + 3;
    rig.store.borrow_mut().corrupt.insert(next);
    assert!(rig.run_until(2 * S, |rig| rig.output() == OutputState::ProtectedFallback));
    assert_eq!(rig.status().filler, Filler::Replay);

    // None: the clip, not the slate.
    let mut rig = Rig::with(
        true,
        ControllerSettings {
            min_replay: Duration::from_secs(3_600),
            ..ControllerSettings::default()
        },
    );
    rig.set(10);
    rig.go_live();
    rig.run(15 * S);
    rig.ctl.lane_mut().inner_mut().clip_ready = true;
    let next = rig.lane().delayed().last().unwrap().1.position + 3;
    rig.store.borrow_mut().corrupt.insert(next);
    assert!(rig.run_until(2 * S, |rig| rig.output() == OutputState::ProtectedFallback));
    assert_eq!(rig.status().filler, Filler::Clip);
}

#[test]
fn a_director_chooses_each_replay_and_without_one_the_slate_plays() {
    let keys = keys_of(START, 40);
    let (mut rig, script, _) = directed(
        ControllerSettings::default(),
        Script {
            // GOPs 3 and 4, then GOP 10.
            replays: vec![
                (keys[3].position, keys[5].position),
                (keys[10].position, keys[11].position),
            ],
            ..Script::default()
        },
    );
    rig.go_live();
    rig.run(60 * S);
    let sent = script.lock().unwrap().sent.len();
    assert!(sent > 1_700, "every video frame sent is told: {sent}");
    rig.set(90);
    let boundary = rig.now;
    let begun = rig.now;
    assert!(rig.run_until(20 * S, |rig| rig.status().filler == Filler::Slate));
    // 4 s, then 2 s of content.
    let took = rig.now - begun;
    assert!((5 * S..=7 * S).contains(&took), "{} ms", took / MS);
    let replayed: Vec<_> = rig
        .lane()
        .sends()
        .filter(|(_, content, _)| *content == Content::Replay)
        .map(|(_, _, packet)| packet)
        .collect();
    assert_eq!(replayed[0].position, keys[3].position);
    assert!(replayed.iter().all(|packet| {
        (keys[3].position..keys[5].position).contains(&packet.position)
            || (keys[10].position..keys[11].position).contains(&packet.position)
    }));
    let asked = script.lock().unwrap().asked.clone();
    assert!(asked.len() >= 3);
    assert_eq!(asked[0].protection.unwrap().boundary_ns(), boundary);
    assert_eq!(asked[0].protection.unwrap().delay(), delay(90));
    assert!(asked[0].hold_ns <= boundary, "nothing not played yet");
}

#[test]
fn a_gradual_decrease_jumps_over_a_marked_span_and_reports_it() {
    let keys = keys_of(START, 120);
    let (mut rig, script, _) = directed(ControllerSettings::default(), Script::default());
    rig.set(120);
    rig.go_live();
    rig.run(160 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    // The cursor is 120 s behind, at 40 s: GOP 20. A menu from GOP 30 to
    // GOP 45 lies ahead.
    script.lock().unwrap().jumps = vec![(keys[30].position, keys[45].position)];
    let before = rig.lane().delayed().len();
    rig.post(
        TargetCommand::to(delay(60))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    assert!(rig.run_until(60 * S, |rig| {
        rig.events
            .iter()
            .any(|event| matches!(event, DelayEvent::Skipped(_)))
    }));
    let span = rig
        .events
        .iter()
        .find_map(|event| match event {
            DelayEvent::Skipped(span) => Some(*span),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (span.from_position, span.to_position),
        (keys[30].position, keys[45].position)
    );
    rig.run(10 * S);
    let after: Vec<_> = rig.lane().delayed()[before..].to_vec();
    assert!(after
        .iter()
        .all(|(_, packet)| !(keys[30].position..keys[45].position).contains(&packet.position)));
    assert!(after
        .iter()
        .any(|(_, packet)| packet.position == keys[45].position));
    // 30 s went at once; the rest goes by the tails, never below 60 s.
    let built = rig.status().built;
    assert!(built < Duration::from_secs(90) && built >= Duration::from_secs(60));
    assert_protected(&after, 0, 60 * S);
}

#[test]
fn a_jump_that_would_go_below_the_target_is_not_made() {
    let keys = keys_of(START, 120);
    let (mut rig, script, _) = directed(ControllerSettings::default(), Script::default());
    rig.set(60);
    rig.go_live();
    rig.run(100 * S);
    // 40 s of menu, for a decrease of 10 s: the director is wrong here.
    script.lock().unwrap().jumps = vec![(keys[22].position, keys[42].position)];
    rig.post(
        TargetCommand::to(delay(50))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    rig.run(30 * S);
    assert!(!rig
        .events
        .iter()
        .any(|event| matches!(event, DelayEvent::Skipped(_))));
    assert!(rig.status().built >= Duration::from_secs(50));
}

#[test]
fn a_replay_is_made_again_while_its_stored_packets_play() {
    let mut rig = Rig::with(
        true,
        ControllerSettings {
            replay: Some(retiming(50)),
            replay_window: Duration::from_secs(4),
            ..ControllerSettings::default()
        },
    );
    rig.ctl.lane_mut().inner_mut().runs = Some(Runs::default());
    rig.go_live();
    rig.run(20 * S);
    let from = rig.lane().log.len();
    rig.set(60);
    rig.run(S);
    let asked = rig.lane().runs.as_ref().unwrap().asked.clone();
    assert_eq!(asked.len(), 1);
    let (start, until, how) = asked[0];
    assert_eq!(how, retiming(50));
    let RetimeUntil::Position(end) = until else {
        panic!("a replay ends at a keyframe: {until:?}")
    };
    assert!(rig.rec(start).key && rig.rec(end).key && end > start);
    assert_eq!(segments(&rig, from), [Segment::Replay], "not ready yet");
    let stored = rig.lane().sends().count();

    rig.ctl.lane_mut().inner_mut().runs.as_mut().unwrap().ready = Some(true);
    rig.run(3 * S);
    assert_eq!(segments(&rig, from), [Segment::Replay, Segment::Retimed]);
    assert_eq!(rig.lane().sends().count(), stored, "in its place");
    assert_eq!(rig.status().filler, Filler::Replay);

    // It ends: the next replay begins the same way.
    let runs = rig.ctl.lane_mut().inner_mut().runs.as_mut().unwrap();
    runs.ready = Some(false);
    runs.ends = Some((0, end));
    rig.run(S);
    assert_eq!(
        segments(&rig, from),
        [Segment::Replay, Segment::Retimed, Segment::Replay]
    );
    assert_eq!(rig.lane().runs.as_ref().unwrap().asked.len(), 2);
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert!(!rig.lane().runs.as_ref().unwrap().open, "let go of");
}

#[test]
fn a_replay_that_cannot_be_made_again_goes_on_from_its_stored_packets() {
    let mut rig = Rig::with(
        true,
        ControllerSettings {
            replay: Some(retiming(50)),
            ..ControllerSettings::default()
        },
    );
    rig.ctl.lane_mut().inner_mut().runs = Some(Runs {
        ready: Some(true),
        fails: true,
        ..Runs::default()
    });
    rig.go_live();
    rig.run(20 * S);
    let from = rig.lane().log.len();
    rig.set(60);
    rig.run(5 * S);
    assert_eq!(
        segments(&rig, from),
        [Segment::Replay, Segment::Retimed, Segment::Replay]
    );
    let replayed = rig
        .lane()
        .sends()
        .filter(|(_, content, _)| *content == Content::Replay)
        .count();
    assert!(replayed > 100, "{replayed} stored packets");
}

/// A rig 60 s behind that catches up at twice the speed.
fn speeding() -> Rig {
    let mut rig = Rig::with(
        true,
        ControllerSettings {
            catch_up: Speed::from_percent(200),
            ..ControllerSettings::default()
        },
    );
    rig.ctl.lane_mut().inner_mut().runs = Some(Runs {
        ready: Some(true),
        ..Runs::default()
    });
    rig.set(60);
    rig.go_live();
    rig.run(100 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig
}

#[test]
fn a_catch_up_plays_faster_down_to_the_target_and_goes_on_untouched() {
    let mut rig = speeding();
    let from = rig.lane().log.len();
    rig.post(
        TargetCommand::to(delay(30))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    rig.tick();
    assert_eq!(rig.output(), OutputState::CatchingUp);
    let left = rig.status().catch_up_left.unwrap();
    assert!((29..=31).contains(&left.as_secs()), "30 s at 2x: {left:?}");
    assert!(rig.run_until(10 * S, |rig| {
        segments(rig, from).contains(&Segment::Retimed)
    }));
    let (start, until, how) = rig.lane().runs.as_ref().unwrap().asked[0];
    assert_eq!(how, retiming(200));
    let RetimeUntil::Lag { lag_ns, target_ns } = until else {
        panic!("a catch-up ends by its delay: {until:?}")
    };
    assert_eq!(target_ns, 30 * S);
    assert!((60 * S..62 * S).contains(&lag_ns));
    let start = rig.rec(start);
    let begun = rig.now;
    // It began when its first keyframe was due.
    assert!((begun - start.capture_ns - lag_ns).abs() <= rig.step);
    rig.run(10 * S);
    let built = rig.status().built;
    assert!(
        (50..=51).contains(&built.as_secs()),
        "10 s at 2x take 10 s off: {built:?}"
    );
    assert_eq!(rig.output(), OutputState::CatchingUp);

    // The lane's run ends 28 s in, 56 s of content after its start.
    let resume = rig.last_key_at_or_before(start.capture_ns + 56 * S);
    let runs = rig.ctl.lane_mut().inner_mut().runs.as_mut().unwrap();
    runs.ends = Some((28 * S, resume.position));
    assert!(rig.run_until(30 * S, |rig| rig.output() == OutputState::Delayed));
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(30) && effective < Duration::from_secs(34));
    rig.run(10 * S);
    let delayed = rig.lane().delayed();
    let last = delayed
        .iter()
        .rposition(|(_, packet)| packet.position == resume.position)
        .expect("it goes on at the keyframe the run ended at");
    for pair in positions(&delayed[last..]).windows(2) {
        assert_eq!(pair[1], pair[0] + 1);
    }
    assert_protected(&delayed[last..], 0, 30 * S);
    // Nothing stored played while the lane played its own.
    assert_eq!(segments(&rig, from), [Segment::Retimed, Segment::Delayed]);
}

#[test]
fn a_catch_up_that_is_not_ready_or_fails_drops_packets_instead() {
    for fails in [false, true] {
        let mut rig = speeding();
        let runs = rig.ctl.lane_mut().inner_mut().runs.as_mut().unwrap();
        runs.fails = fails;
        runs.ready = Some(fails);
        rig.post(
            TargetCommand::to(delay(50))
                .by(Lowering::Gradual)
                .confirmed(),
        );
        assert!(rig.run_until(150 * S, |rig| rig.output() == OutputState::Delayed));
        assert_eq!(rig.status().effective, Some(Duration::from_secs(50)));
        assert_eq!(rig.lane().runs.as_ref().unwrap().asked.len(), 1, "once");
        assert_protected(&rig.lane().delayed(), 0, 50 * S);
    }
}

#[test]
fn a_raise_a_stop_or_a_lost_connection_leaves_a_catch_up_where_it_plays() {
    for step in 0..3 {
        let mut rig = speeding();
        let from = rig.lane().log.len();
        rig.post(
            TargetCommand::to(delay(20))
                .by(Lowering::Gradual)
                .confirmed(),
        );
        assert!(rig.run_until(10 * S, |rig| {
            segments(rig, from).contains(&Segment::Retimed)
        }));
        rig.run(10 * S);
        let played = rig.now - i64::try_from(rig.status().built.as_nanos()).unwrap();
        let before = rig.lane().delayed().len();
        match step {
            0 => {
                rig.set(90);
                assert_eq!(rig.output(), OutputState::IncreasingDelay);
                rig.run(60 * S);
                assert_eq!(rig.output(), OutputState::Delayed);
                let resumed = rig.lane().delayed()[before].1;
                // What was played last comes again at most by its GOP.
                assert!(resumed.key && resumed.capture_ns <= played + 40 * MS);
                assert!(resumed.capture_ns > played - 2 * GOP);
            }
            1 => {
                rig.ctl.connection_lost(rig.now);
                rig.run(S);
                rig.ctl.reconnected(rig.now);
                rig.collect_events();
                rig.run(S);
                assert_protected(&rig.lane().delayed()[before..], 0, 20 * S);
            }
            _ => {
                rig.mailbox.post_stop(StopChoice::Finish);
                rig.tick();
                assert_eq!(rig.output(), OutputState::Stopping);
                let finished =
                    rig.run_until(80 * S, |rig| rig.events.contains(&DelayEvent::Finished));
                assert!(finished, "everything captured was played");
            }
        }
        // After the lost connection the decrease goes on, with a run of its
        // own; nothing of the first one is left in any case.
        let runs = rig.lane().runs.as_ref().unwrap();
        assert!(
            !runs.open || (step == 1 && runs.asked.len() > 1),
            "step {step}: {:?}",
            runs.asked
        );
    }
}

#[test]
fn emergency_protection_ends_a_faster_catch_up() {
    let mut rig = speeding();
    let from = rig.lane().log.len();
    rig.post(
        TargetCommand::to(delay(30))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    assert!(rig.run_until(10 * S, |rig| {
        segments(rig, from).contains(&Segment::Retimed)
    }));
    let pressed = rig.lane().log.len();
    rig.post(TargetCommand::hold_back(delay(30)));
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(!rig.lane().runs.as_ref().unwrap().open, "let go of");
    let after = segments(&rig, pressed);
    assert!(
        !after.contains(&Segment::Retimed) && !after.contains(&Segment::Delayed),
        "{after:?}"
    );
}
