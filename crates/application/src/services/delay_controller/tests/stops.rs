//! Stopping with delayed content pending (spec § 13, `TASK.md` 17.5e).

use super::*;

fn delayed_30() -> Rig {
    let mut rig = Rig::new(true);
    rig.set(30);
    rig.go_live();
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig
}

fn sends_after(rig: &Rig, index: usize) -> usize {
    rig.lane().log[index..]
        .iter()
        .filter(|event| matches!(event, LaneEvent::Send { .. }))
        .count()
}

fn stopped_tail() -> [(OutputState, OutputState); 2] {
    [
        (OutputState::Stopping, OutputState::Disabled),
        (OutputState::Disabled, OutputState::Armed),
    ]
}

#[test]
fn a_new_stream_gets_the_protection_it_is_given_not_the_last_one() {
    // 300 s on one stream, stopped, 30 s on the next: the guard of the
    // lane must hold 30 s from the new boundary, not 300 s.
    let mut rig = Rig::new(true);
    rig.set(300);
    rig.go_live();
    rig.run(310 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig.mailbox.post_stop(StopChoice::Now);
    rig.tick();
    assert_eq!(rig.ctl.lane().guard().protection(), None);
    rig.set(30);
    assert_eq!(rig.output(), OutputState::Armed);
    let live_at = rig.now;
    rig.go_live();
    let before = rig.lane().delayed().len();
    rig.run(40 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let protection = rig.ctl.lane().guard().protection().unwrap();
    assert_eq!(protection.boundary_ns(), live_at);
    assert_eq!(protection.delay(), delay(30));
    let sent = &rig.lane().delayed()[before..];
    assert!(sent.len() > 200);
    assert_protected(sent, live_at, 30 * S);
}

#[test]
fn stopping_now_drops_the_pending_content_and_keeps_the_delay_armed() {
    let mut rig = delayed_30();
    rig.mailbox.post_stop(StopChoice::Now);
    rig.tick();
    let log = rig.lane().log.len();
    assert_eq!(rig.lane().log.last(), Some(&LaneEvent::End));
    assert!(rig.outputs.ends_with(&[
        (OutputState::Delayed, OutputState::Stopping),
        (OutputState::Stopping, OutputState::Disabled),
        (OutputState::Disabled, OutputState::Armed),
    ]));
    assert!(rig.events.ends_with(&[
        DelayEvent::Stopped,
        DelayEvent::Output {
            from: OutputState::Delayed,
            to: OutputState::Stopping
        },
        DelayEvent::Output {
            from: OutputState::Stopping,
            to: OutputState::Disabled
        },
        DelayEvent::Output {
            from: OutputState::Disabled,
            to: OutputState::Armed
        },
    ]));
    assert_eq!(rig.ctl.state().protection, ProtectionState::Requested);
    rig.run(10 * S);
    assert_eq!(rig.lane().log.len(), log, "nothing after the stop");
    assert_eq!(rig.status().built, Duration::ZERO);
}

#[test]
fn finishing_plays_out_what_was_captured_until_the_command_with_a_countdown() {
    let mut rig = delayed_30();
    let lag = rig.status().effective.unwrap();
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.tick();
    let end = rig.now;
    assert_eq!(rig.output(), OutputState::Stopping);
    let countdown = rig.status().countdown.unwrap();
    assert!(countdown <= lag && countdown + Duration::from_millis(40) > lag);
    // A target while finishing is not applied.
    rig.post(TargetCommand::to(delay(60)));
    rig.tick();
    assert!(rig
        .events
        .contains(&DelayEvent::Ignored(TargetCommand::to(delay(60)))));
    assert_eq!(rig.ctl.target(), delay(30));
    rig.run(10 * S);
    let left = rig.status().countdown.unwrap();
    assert!(left + Duration::from_secs(9) < countdown);
    assert!(rig.run_until(25 * S, |rig| rig.events.contains(&DelayEvent::Finished)));
    let last = rig.lane().delayed().last().unwrap().1;
    assert!(last.capture_ns <= end && last.capture_ns > end - 40 * MS);
    assert!(rig.events.ends_with(&[
        DelayEvent::Finished,
        DelayEvent::Stopped,
        DelayEvent::Output {
            from: OutputState::Stopping,
            to: OutputState::Disabled
        },
        DelayEvent::Output {
            from: OutputState::Disabled,
            to: OutputState::Armed
        },
    ]));
    assert_eq!(rig.lane().log.last(), Some(&LaneEvent::End));
    assert_protected(
        &rig.lane().delayed(),
        rig.lane_protection_at_start(),
        30 * S,
    );
}

#[test]
fn finishing_ends_at_the_press_even_when_the_command_is_taken_later() {
    let mut rig = delayed_30();
    let pressed = rig.now;
    rig.mailbox.post_finish(pressed);
    // The scheduler is late: frames captured since the press are stored
    // before it takes the command.
    rig.now += 200 * MS;
    rig.tick();
    assert_eq!(rig.output(), OutputState::Stopping);
    assert!(rig.run_until(35 * S, |rig| rig.events.contains(&DelayEvent::Finished)));
    let last = rig.lane().delayed().last().unwrap().1;
    assert!(
        last.capture_ns <= pressed && last.capture_ns > pressed - 40 * MS,
        "played until {}, pressed at {pressed}",
        last.capture_ns
    );
}

impl Rig {
    fn lane_protection_at_start(&self) -> i64 {
        self.lane()
            .log
            .iter()
            .find_map(|event| match event {
                LaneEvent::Protect(ProtectionChange::Activate { boundary_ns, .. }) => {
                    Some(*boundary_ns)
                }
                _ => None,
            })
            .unwrap()
    }
}

#[test]
fn cancelling_a_finish_stops_now_and_may_save_what_is_left() {
    let mut rig = delayed_30();
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.tick();
    let end = rig.now;
    rig.run(10 * S);
    let next = rig.lane().delayed().last().unwrap().1.position + 1;
    rig.mailbox
        .post_stop(StopChoice::CancelFinish { save: true });
    rig.tick();
    assert!(rig.events.contains(&DelayEvent::SaveRemaining {
        from_position: next,
        until_ns: end
    }));
    assert!(rig.outputs.ends_with(&stopped_tail()));
    assert!(!rig.events.contains(&DelayEvent::Finished));
    // Cancelling with nothing finishing does nothing.
    let events = rig.events.len();
    rig.mailbox
        .post_stop(StopChoice::CancelFinish { save: false });
    rig.tick();
    assert_eq!(rig.events.len(), events);
}

#[test]
fn saving_what_is_left_stops_now_and_names_the_span() {
    let mut rig = delayed_30();
    let next = rig.lane().delayed().last().unwrap().1.position + 1;
    rig.mailbox.post_stop(StopChoice::SaveRemaining);
    let log = rig.lane().log.len();
    rig.tick();
    let saved = rig.events.iter().find_map(|event| match event {
        DelayEvent::SaveRemaining {
            from_position,
            until_ns,
        } => Some((*from_position, *until_ns)),
        _ => None,
    });
    assert_eq!(saved, Some((next, rig.now)));
    assert_eq!(sends_after(&rig, log), 0);
}

#[test]
fn an_emergency_stop_goes_before_a_pending_target_and_sends_nothing_more() {
    let mut rig = delayed_30();
    rig.post(TargetCommand::to(delay(120)));
    rig.mailbox.post_stop(StopChoice::Emergency);
    rig.mailbox.post_stop(StopChoice::Finish);
    let log = rig.lane().log.len();
    rig.tick();
    assert_eq!(rig.lane().log[log..], [LaneEvent::End]);
    assert_eq!(rig.ctl.target(), delay(30));
    assert!(rig.outputs.ends_with(&stopped_tail()));
    assert!(!rig.mailbox.pending());
}

#[test]
fn finishing_while_the_delay_builds_plays_the_filler_then_the_content() {
    let mut rig = Rig::live_for(true, 30);
    rig.set(20);
    rig.run(5 * S);
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.tick();
    let end = rig.now;
    assert_eq!(rig.output(), OutputState::Stopping);
    let countdown = rig.status().countdown.unwrap();
    assert!(countdown <= Duration::from_secs(20));
    assert!(rig.run_until(25 * S, |rig| rig.events.contains(&DelayEvent::Finished)));
    let last = rig.lane().delayed().last().unwrap().1;
    assert!(last.capture_ns <= end && last.capture_ns > end - 40 * MS);
    assert!(rig
        .outputs
        .contains(&(OutputState::Priming, OutputState::Stopping)));
}

#[test]
fn stopping_while_live_at_no_delay_stops_at_once() {
    let mut rig = Rig::live_for(true, 10);
    rig.mailbox.post_stop(StopChoice::Finish);
    rig.tick();
    assert!(rig.run_until(S, |rig| rig.events.contains(&DelayEvent::Finished)));
    assert_eq!(rig.output(), OutputState::Disabled);
    assert_eq!(
        rig.outputs,
        [
            (OutputState::Disabled, OutputState::Stopping),
            (OutputState::Stopping, OutputState::Disabled)
        ]
    );
    // Not live: a stop has nothing to stop.
    rig.mailbox.post_stop(StopChoice::Now);
    rig.tick();
    assert_eq!(rig.outputs.len(), 2);
}

#[test]
fn each_destination_stops_on_its_own() {
    let mut one = delayed_30();
    let store = FakeSource(Rc::clone(&one.store));
    let other_mailbox = DelayMailbox::new(true);
    let mut other = DelayController::new(
        store,
        RecLane {
            slate_ready: true,
            ..RecLane::default()
        },
        other_mailbox.clone(),
        ControllerSettings::default(),
    )
    .unwrap();
    other.went_live(one.now);
    one.mailbox.post_stop(StopChoice::Now);
    for _ in 0..100 {
        one.tick();
        other.tick(one.now);
    }
    assert_eq!(one.output(), OutputState::Armed);
    assert_eq!(other.state().output, OutputState::Disabled);
    assert!(other.lane().delayed().len() > 100);
    assert!(!other.lane().log.contains(&LaneEvent::End));
}
