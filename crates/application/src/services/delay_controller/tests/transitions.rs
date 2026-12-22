//! Every transition the controller makes, made by a script with a manual
//! clock and the fake lane. The domain's table
//! ([`OutputState::allows`]) is checked on each one as it happens; this
//! test checks that each transition the controller is built to make was
//! made at least once.

use std::collections::HashSet;

use super::*;
use OutputState as O;

/// Every transition the controller makes. The domain allows a few more
/// that it does not (a lost connection or a fault while filler plays
/// keeps the filler).
const MADE: [(O, O); 42] = [
    (O::Disabled, O::Armed),
    (O::Disabled, O::Priming),
    (O::Disabled, O::Stopping),
    (O::Armed, O::Disabled),
    (O::Armed, O::Priming),
    (O::Priming, O::Delayed),
    (O::Priming, O::DecreasingDelay),
    (O::Priming, O::CatchingUp),
    (O::Priming, O::ReturningToLive),
    (O::Priming, O::Stopping),
    (O::Delayed, O::IncreasingDelay),
    (O::Delayed, O::DecreasingDelay),
    (O::Delayed, O::CatchingUp),
    (O::Delayed, O::ReturningToLive),
    (O::Delayed, O::Reconnecting),
    (O::Delayed, O::ProtectedFallback),
    (O::Delayed, O::Stopping),
    (O::IncreasingDelay, O::Delayed),
    (O::IncreasingDelay, O::DecreasingDelay),
    (O::IncreasingDelay, O::CatchingUp),
    (O::IncreasingDelay, O::ReturningToLive),
    (O::IncreasingDelay, O::Stopping),
    (O::DecreasingDelay, O::Delayed),
    (O::CatchingUp, O::Delayed),
    (O::CatchingUp, O::IncreasingDelay),
    (O::CatchingUp, O::DecreasingDelay),
    (O::CatchingUp, O::ReturningToLive),
    (O::CatchingUp, O::Reconnecting),
    (O::CatchingUp, O::ProtectedFallback),
    (O::CatchingUp, O::Stopping),
    (O::ReturningToLive, O::Disabled),
    (O::ReturningToLive, O::Priming),
    (O::ReturningToLive, O::Stopping),
    (O::Reconnecting, O::Delayed),
    (O::Reconnecting, O::ProtectedFallback),
    (O::Reconnecting, O::Stopping),
    (O::ProtectedFallback, O::Delayed),
    (O::ProtectedFallback, O::ReturningToLive),
    (O::ProtectedFallback, O::Failed),
    (O::ProtectedFallback, O::Stopping),
    (O::Failed, O::Stopping),
    (O::Stopping, O::Disabled),
];

/// Live at no delay for 30 s, then delayed by `seconds` once built.
fn delayed(seconds: u32) -> Rig {
    let mut rig = Rig::live_for(true, 30);
    rig.set(seconds);
    assert!(
        rig.run_until((i64::from(seconds) + 3) * S, |rig| rig.output()
            == O::Delayed)
    );
    rig
}

fn gradual(rig: &mut Rig, seconds: u32) {
    rig.post(
        TargetCommand::to(delay(seconds))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    rig.tick();
}

fn back_to_live(rig: &mut Rig, lowering: Lowering) {
    rig.post(TargetCommand::return_to_live(lowering).confirmed());
    rig.tick();
}

fn stop(rig: &mut Rig, choice: StopChoice) {
    rig.mailbox.post_stop(choice);
    rig.tick();
}

fn corrupt_next(rig: &mut Rig) {
    let next = rig.lane().delayed().last().unwrap().1.position + 2;
    rig.store.borrow_mut().corrupt.insert(next);
    rig.run(S);
}

fn priming_and_building(rigs: &mut Vec<Rig>) {
    // Armed, priming, increase, stop.
    let mut rig = Rig::new(true);
    rig.set(10);
    rig.set(0);
    rig.set(10);
    rig.go_live();
    rig.run(12 * S);
    rig.set(20);
    rig.run(12 * S);
    stop(&mut rig, StopChoice::Now);
    rigs.push(rig);

    // Skip, catch-up, raise while catching up, lower while building.
    let mut rig = delayed(10);
    rig.set(5);
    gradual(&mut rig, 2);
    rig.run(3 * S);
    rig.set(20);
    rig.run(8 * S);
    rig.set(8);
    rig.run(3 * S);
    rigs.push(rig);

    // While building after a raise: gradual, return, stop.
    for step in 0..3 {
        let mut rig = delayed(5);
        rig.set(20);
        rig.run(10 * S);
        match step {
            0 => gradual(&mut rig, 6),
            1 => back_to_live(&mut rig, Lowering::Gradual),
            _ => stop(&mut rig, StopChoice::Finish),
        }
        rig.run(2 * S);
        rigs.push(rig);
    }

    // While priming: skip, gradual, return, stop.
    for step in 0..4 {
        let mut rig = Rig::live_for(true, 30);
        rig.set(30);
        rig.run(15 * S);
        match step {
            0 => rig.set(10),
            1 => gradual(&mut rig, 10),
            2 => back_to_live(&mut rig, Lowering::Skip),
            _ => stop(&mut rig, StopChoice::Finish),
        }
        rig.run(S);
        rigs.push(rig);
    }
}

fn decreasing(rigs: &mut Vec<Rig>) {
    // While catching up: done, skip, return, reconnect, fault, stop.
    for step in 0..6 {
        let mut rig = delayed(10);
        gradual(&mut rig, 5);
        rig.run(2 * S);
        match step {
            0 => {
                rig.run(60 * S);
            }
            1 => rig.set(4),
            2 => back_to_live(&mut rig, Lowering::Skip),
            3 => {
                rig.ctl.connection_lost(rig.now);
                rig.collect_events();
                rig.run(S);
                rig.ctl.reconnected(rig.now);
                rig.collect_events();
            }
            4 => corrupt_next(&mut rig),
            _ => stop(&mut rig, StopChoice::Now),
        }
        rig.run(S);
        rigs.push(rig);
    }

    // A gradual return, then a raise or a stop.
    for raise in [true, false] {
        let mut rig = delayed(10);
        back_to_live(&mut rig, Lowering::Gradual);
        rig.run(S);
        if raise {
            rig.set(10);
        } else {
            stop(&mut rig, StopChoice::Finish);
        }
        rig.run(S);
        rigs.push(rig);
    }
}

fn faults_and_stops(rigs: &mut Vec<Rig>) {
    // Delayed: return, reconnect without a keyframe, stop while
    // reconnecting.
    let mut rig = delayed(10);
    back_to_live(&mut rig, Lowering::Skip);
    rigs.push(rig);
    let mut rig = delayed(10);
    rig.ctl.connection_lost(rig.now);
    let len = rig.store.borrow().recs.len() as u64;
    rig.store.borrow_mut().oldest = len;
    rig.ctl.reconnected(rig.now);
    rig.collect_events();
    rigs.push(rig);
    let mut rig = delayed(10);
    rig.ctl.connection_lost(rig.now);
    rig.collect_events();
    stop(&mut rig, StopChoice::Now);
    rigs.push(rig);

    // The fallback: back to delayed data, a return, a stop.
    for step in 0..3 {
        let mut rig = delayed(10);
        corrupt_next(&mut rig);
        match step {
            0 => rig.run(5 * S),
            1 => back_to_live(&mut rig, Lowering::Skip),
            _ => stop(&mut rig, StopChoice::Now),
        }
        rigs.push(rig);
    }

    // No fallback left: failed, then a stop.
    let settings = ControllerSettings {
        min_replay: Duration::from_secs(3_600),
        ..ControllerSettings::default()
    };
    let mut rig = Rig::with(false, settings);
    rig.set(5);
    rig.go_live();
    rig.run(8 * S);
    corrupt_next(&mut rig);
    stop(&mut rig, StopChoice::Now);
    rigs.push(rig);

    // A stop at no delay.
    let mut rig = Rig::live_for(true, 5);
    stop(&mut rig, StopChoice::Now);
    rigs.push(rig);
}

fn scripts() -> Vec<Rig> {
    let mut rigs = Vec::new();
    priming_and_building(&mut rigs);
    decreasing(&mut rigs);
    faults_and_stops(&mut rigs);
    rigs
}

#[test]
fn every_transition_the_controller_makes_is_made_and_allowed() {
    let mut seen = HashSet::new();
    for rig in scripts() {
        for &(from, to) in &rig.outputs {
            assert!(from.allows(to), "{from:?} -> {to:?}");
            seen.insert((from, to));
        }
    }
    let made: HashSet<(O, O)> = MADE.into_iter().collect();
    let missing: Vec<_> = MADE.iter().filter(|pair| !seen.contains(pair)).collect();
    assert!(missing.is_empty(), "never made: {missing:?}");
    let unlisted: Vec<_> = seen.iter().filter(|pair| !made.contains(pair)).collect();
    assert!(unlisted.is_empty(), "made but not listed: {unlisted:?}");
}
