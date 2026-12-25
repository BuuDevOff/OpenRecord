//! Emergency protection (TASK.md 17.10d): from the command on nothing
//! captured later leaves, however old it gets, until the next target.

use super::*;

/// The capture times of the delayed content sent since `from` events.
fn captured_since(rig: &Rig, from: usize) -> Vec<i64> {
    rig.lane()
        .log
        .iter()
        .skip(from)
        .filter_map(|event| match event {
            LaneEvent::Send {
                content: Content::Delayed,
                packet,
                ..
            } => Some(packet.capture_ns),
            _ => None,
        })
        .collect()
}

/// Delayed by `seconds` and playing, the slate ready.
fn playing(seconds: u32) -> Rig {
    let mut rig = Rig::live_for(true, 5);
    rig.set(seconds);
    assert!(rig.run_until(i64::from(seconds + 10) * S, |rig| {
        rig.output() == OutputState::Delayed
    }));
    rig.run(10 * S);
    rig
}

#[test]
fn nothing_captured_after_the_command_leaves_until_a_delay_is_set() {
    let mut rig = playing(20);
    let (sent, pressed) = (rig.lane().log.len(), rig.now);
    rig.post(TargetCommand::hold_back(delay(20)));
    // Three times the delay: without the hold, a minute of it would play.
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert_ne!(rig.status().filler, Filler::Suspended, "the stream goes on");
    assert_eq!(captured_since(&rig, sent), Vec::<i64>::new());
    let last = rig
        .lane()
        .sends()
        .map(|(_, _, packet)| packet.capture_ns)
        .max()
        .unwrap();
    assert!(last <= pressed, "a filler showed what came later");

    // The delay in force asked again ends it: what is that old plays, from
    // a keyframe, and the span held back is skipped.
    let resumed = rig.lane().log.len();
    rig.set(20);
    assert!(rig.run_until(3 * S, |rig| rig.output() == OutputState::Delayed));
    let content = captured_since(&rig, resumed);
    assert!(content[0] >= rig.now - 24 * S, "the held span is skipped");
    assert_protected(
        &rig.lane().delayed(),
        rig.lane_protection().unwrap().0,
        20 * S,
    );
}

#[test]
fn a_live_channel_is_protected_from_the_command_and_can_go_back_to_live() {
    let mut rig = Rig::live_for(true, 30);
    let (sent, pressed) = (rig.lane().log.len(), rig.now);
    rig.post(TargetCommand::hold_back(delay(10)));
    rig.run(40 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(captured_since(&rig, sent)
        .iter()
        .all(|capture| *capture <= pressed + rig.step));
    rig.set(0);
    assert!(rig.run_until(5 * S, |rig| rig.output() == OutputState::Disabled));
    rig.run(2 * S);
    let newest = *captured_since(&rig, sent).last().unwrap();
    assert!(newest > rig.now - 3 * S, "live again");
}

#[test]
fn a_fault_or_a_finish_while_held_back_shows_nothing_of_the_span() {
    let mut rig = playing(20);
    let sent = rig.lane().log.len();
    rig.post(TargetCommand::hold_back(delay(20)));
    rig.run(5 * S);
    // The replayed content is lost: another filler takes its place.
    rig.store.borrow_mut().failed = true;
    rig.run(30 * S);
    assert_eq!(captured_since(&rig, sent), Vec::<i64>::new());
    rig.store.borrow_mut().failed = false;
    rig.run(30 * S);
    assert_eq!(captured_since(&rig, sent), Vec::<i64>::new());
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.run(S);
    assert_eq!(rig.output(), OutputState::Armed, "stopped at once");
    assert_eq!(captured_since(&rig, sent), Vec::<i64>::new());
}

#[test]
fn a_command_before_the_stream_holds_from_its_first_frame() {
    let mut rig = Rig::new(true);
    rig.post(TargetCommand::hold_back(delay(5)));
    rig.tick();
    rig.go_live();
    rig.run(30 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert_eq!(rig.lane().delayed(), []);
    rig.set(5);
    assert!(rig.run_until(3 * S, |rig| rig.output() == OutputState::Delayed));
}

#[test]
fn a_channel_stopped_and_started_again_while_held_back_is_held_still() {
    for stop in [
        StopChoice::Finish,
        StopChoice::SaveRemaining,
        StopChoice::Now,
    ] {
        let mut rig = playing(5);
        rig.post(TargetCommand::hold_back(delay(5)));
        rig.run(S);
        rig.mailbox.post_stop(stop);
        rig.run(S);
        assert_eq!(rig.output(), OutputState::Armed, "{stop:?}");
        let sent = rig.lane().log.len();
        rig.ctl.went_live_unseen(rig.now);
        // Six times the delay: what was captured since is old enough.
        rig.run(30 * S);
        assert_eq!(rig.output(), OutputState::ProtectedFallback, "{stop:?}");
        assert_eq!(captured_since(&rig, sent), Vec::<i64>::new(), "{stop:?}");
        rig.set(5);
        assert!(rig.run_until(8 * S, |rig| rig.output() == OutputState::Delayed));
    }
}

#[test]
fn a_command_while_the_output_finishes_stops_it_with_nothing_more_shown() {
    let mut rig = playing(20);
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.run(2 * S);
    assert_eq!(rig.output(), OutputState::Stopping);
    let sent = rig.lane().log.len();
    rig.post(TargetCommand::hold_back(delay(20)));
    rig.run(30 * S);
    let left = captured_since(&rig, sent);
    assert!(left.is_empty(), "{} packets left", left.len());
    assert_eq!(rig.output(), OutputState::Armed);
    assert!(!rig.events.contains(&DelayEvent::Finished), "cut short");
}

#[test]
fn what_was_stored_before_the_stream_is_never_shown() {
    let mut rig = Rig::new(true);
    rig.set(5);
    // The clips kept the store awake for a while before Go Live.
    rig.feeding = true;
    rig.run(40 * S);
    let started = rig.now;
    rig.ctl.went_live_unseen(started);
    assert!(rig.run_until(10 * S, |rig| rig.output() == OutputState::Delayed));
    rig.run(3 * S);
    // An increase plays filler, which could be content stored before.
    rig.set(20);
    rig.run(40 * S);
    // The replays count too.
    let sends = rig.lane().sends();
    let first = sends.map(|(_, _, packet)| packet.capture_ns).min();
    let first = first.expect("the stream shows something");
    assert!(first >= started - rig.step, "{} ns before", started - first);
}
