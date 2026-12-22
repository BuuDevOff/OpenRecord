//! Changes during a transition (spec § 6.4): each sequence posted before
//! one tick (the mailbox keeps the last) and drained between ticks.

use super::*;

fn protections(rig: &Rig) -> Vec<ProtectionChange> {
    rig.lane()
        .log
        .iter()
        .filter_map(|event| match event {
            LaneEvent::Protect(change) => Some(*change),
            _ => None,
        })
        .collect()
}

fn skips(rig: &Rig) -> usize {
    rig.events
        .iter()
        .filter(|event| matches!(event, DelayEvent::Skipped(_)))
        .count()
}

#[test]
fn zero_to_120_to_300_drained_between_keeps_the_filler_until_300_are_built() {
    let mut rig = Rig::live_for(true, 60);
    let boundary = rig.now + rig.step;
    rig.set(120);
    rig.run(10 * S);
    assert_eq!(rig.output(), OutputState::Priming);
    rig.set(300);
    assert_eq!(rig.output(), OutputState::Priming);
    assert_eq!(rig.lane_protection(), Some((boundary, 300 * S)));
    rig.run(280 * S);
    assert_eq!(rig.output(), OutputState::Priming);
    assert!(rig.run_until(15 * S, |rig| rig.output() == OutputState::Delayed));
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(300) && effective < Duration::from_secs(302));
    assert_protected(&rig.lane().delayed(), boundary, 300 * S);
    assert_eq!(
        rig.outputs,
        [
            (OutputState::Disabled, OutputState::Priming),
            (OutputState::Priming, OutputState::Delayed),
        ]
    );
}

#[test]
fn zero_to_120_to_300_posted_together_applies_300_only() {
    let mut rig = Rig::live_for(true, 60);
    rig.post(TargetCommand::to(delay(120)));
    rig.post(TargetCommand::to(delay(300)));
    rig.tick();
    let boundary = rig.now;
    assert_eq!(
        protections(&rig),
        [ProtectionChange::Activate {
            boundary_ns: boundary,
            delay: delay(300)
        }]
    );
    assert_eq!(rig.output(), OutputState::Priming);
}

fn delayed_at_300() -> Rig {
    let mut rig = Rig::new(true);
    rig.set(300);
    rig.go_live();
    rig.run(400 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig
}

#[test]
fn three_hundred_to_60_to_180_posted_together_is_one_skip_to_180() {
    let mut rig = delayed_at_300();
    rig.post(TargetCommand::to(delay(60)).confirmed());
    rig.post(TargetCommand::to(delay(180)).confirmed());
    rig.tick();
    assert_eq!(skips(&rig), 1);
    assert_eq!(
        protections(&rig).last(),
        Some(&ProtectionChange::Lower(delay(180)))
    );
    assert!(!protections(&rig).contains(&ProtectionChange::Lower(delay(60))));
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(180) && effective < Duration::from_secs(182));
    assert_eq!(rig.output(), OutputState::Delayed);
}

#[test]
fn three_hundred_to_60_to_180_drained_between_skips_then_builds() {
    let mut rig = delayed_at_300();
    rig.set(60);
    assert_eq!(skips(&rig), 1);
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(60) && effective < Duration::from_secs(62));
    let raised_at = rig.now + rig.step;
    let before = rig.lane().log.len();
    rig.set(180);
    assert_eq!(rig.output(), OutputState::IncreasingDelay);
    assert!(rig.run_until(125 * S, |rig| rig.output() == OutputState::Delayed));
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(180) && effective < Duration::from_secs(182));
    let boundary = rig.lane_protection().unwrap().0;
    for event in &rig.lane().log[before..] {
        if let LaneEvent::Send { now, packet, .. } = *event {
            assert!(now >= raised_at);
            assert!(packet.capture_ns < boundary || packet.capture_ns + 180 * S <= now);
        }
    }
}

#[test]
fn zero_to_1200_to_zero_posted_together_changes_nothing() {
    let mut rig = Rig::live_for(true, 30);
    let log = rig.lane().log.len();
    rig.post(TargetCommand::to(StreamDelay::MAX));
    rig.post(TargetCommand::return_to_live(Lowering::Skip));
    rig.tick();
    assert_eq!(rig.outputs, []);
    assert_eq!(protections(&rig), []);
    assert_eq!(rig.output(), OutputState::Disabled);
    assert!(rig.lane().log[log..]
        .iter()
        .all(|event| matches!(event, LaneEvent::Send { .. })));
}

#[test]
fn zero_to_1200_to_zero_by_a_skip_returns_to_live() {
    let mut rig = Rig::live_for(true, 60);
    rig.set(1_200);
    rig.run(100 * S);
    assert_eq!(rig.output(), OutputState::Priming);
    // A large drop: refused without the confirmation.
    assert!(rig
        .mailbox
        .post_target(TargetCommand::return_to_live(Lowering::Skip))
        .is_err());
    rig.post(TargetCommand::return_to_live(Lowering::Skip).confirmed());
    rig.tick();
    assert_eq!(rig.output(), OutputState::Disabled);
    assert!(rig.outputs.ends_with(&[
        (OutputState::Priming, OutputState::ReturningToLive),
        (OutputState::ReturningToLive, OutputState::Disabled),
    ]));
    assert_eq!(rig.ctl.state().protection, ProtectionState::Off);
    assert!(rig.status().effective.unwrap() < Duration::from_secs(2));
    assert_eq!(rig.lane_protection(), None);
}

#[test]
fn zero_to_1200_to_zero_gradually_resumes_at_the_hold_then_catches_up() {
    let mut rig = Rig::live_for(true, 60);
    let last_sent = rig.lane().delayed().last().unwrap().1;
    let before = rig.lane().delayed().len();
    rig.set(1_200);
    rig.run(20 * S);
    rig.post(TargetCommand::return_to_live(Lowering::Gradual).confirmed());
    rig.tick();
    assert_eq!(rig.output(), OutputState::ReturningToLive);
    // The filler stopped; the output resumed where it held.
    let hold = rig.last_key_at_or_before(last_sent.capture_ns);
    assert_eq!(rig.lane().delayed()[before].1.position, hold.position);
    let built = rig.status().built;
    assert!(built >= Duration::from_secs(20) && built < Duration::from_secs(23));
    let estimate = rig.status().catch_up_left.unwrap();
    assert!(estimate >= Duration::from_mins(3));
    assert!(rig.run_until(260 * S, |rig| rig.output() == OutputState::Disabled));
    assert!(rig.status().effective.unwrap() < Duration::from_secs(2));
}

#[test]
fn zero_to_1200_builds_twenty_minutes_and_returns_to_live() {
    let mut rig = Rig::live_for(true, 30);
    let boundary = rig.now + rig.step;
    rig.set(1_200);
    assert!(rig.run_until(1_205 * S, |rig| rig.output() == OutputState::Delayed));
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_mins(20) && effective < Duration::from_secs(1_202));
    assert_eq!(rig.store.borrow().retained, Some(StreamDelay::MAX));
    rig.run(10 * S);
    assert_protected(&rig.lane().delayed(), boundary, 1_200 * S);
    rig.post(TargetCommand::return_to_live(Lowering::Skip).confirmed());
    rig.tick();
    assert_eq!(rig.output(), OutputState::Disabled);
    assert!(rig.status().effective.unwrap() < Duration::from_secs(2));
}

#[test]
fn repeated_on_and_off_replaces_the_pending_command_and_never_queues() {
    let mut rig = Rig::live_for(true, 30);
    // Posted together, each pair leaves the last: off, which is in force.
    for _ in 0..100 {
        rig.post(TargetCommand::to(delay(30)));
        rig.post(TargetCommand::return_to_live(Lowering::Skip).confirmed());
    }
    rig.tick();
    assert_eq!(rig.outputs, []);
    assert!(!rig.mailbox.pending());
    // Drained between: each on primes, each off returns to live at once.
    for round in 0..20 {
        rig.set(30);
        assert_eq!(rig.output(), OutputState::Priming, "round {round}");
        rig.run(S);
        rig.set(0);
        assert_eq!(rig.output(), OutputState::Disabled, "round {round}");
        rig.run(S);
    }
    let activations = protections(&rig)
        .iter()
        .filter(|change| matches!(change, ProtectionChange::Activate { .. }))
        .count();
    assert_eq!(activations, 20);
    // The same command twice changes nothing.
    rig.set(30);
    let outputs = rig.outputs.len();
    let changes = protections(&rig).len();
    rig.set(30);
    rig.set(30);
    assert_eq!(rig.outputs.len(), outputs);
    assert_eq!(protections(&rig).len(), changes);
}

/// Delayed by 14 s, on its way down to `to` little by little.
fn going_down_from_14(to: u32) -> Rig {
    let mut rig = Rig::live_for(true, 30);
    rig.set(14);
    assert!(rig.run_until(17 * S, |rig| rig.output() == OutputState::Delayed));
    rig.post(
        TargetCommand::to(delay(to))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    rig.run(3 * S);
    assert!(rig.status().built > Duration::from_secs(12));
    rig
}

/// A new target above the one a decrease goes to and below the lag it is
/// at is still a decrease: the output ends at that target, not at the lag
/// it had when it was asked.
#[test]
fn a_target_raised_while_going_down_is_reached_from_above() {
    for lowering in [Lowering::Gradual, Lowering::Skip] {
        // Below it from a shorter delay, and from a return to live.
        for from in [4, 0] {
            let mut rig = going_down_from_14(from);
            rig.post(TargetCommand::to(delay(8)).by(lowering));
            let reached = rig.run_until(90 * S, |rig| {
                let status = rig.status();
                assert!(status.built >= Duration::from_secs(8), "{status:?}");
                rig.output() == OutputState::Delayed
            });
            assert!(reached, "{lowering:?} from {from}: {:?}", rig.status());
            let status = rig.status();
            assert!(
                status.built <= Duration::from_secs(10) + Duration::from_millis(100),
                "{lowering:?} from {from}: {status:?}"
            );
            assert_eq!(status.state.protection, ProtectionState::Active);
            assert_eq!(status.target, delay(8));
        }
    }
}
