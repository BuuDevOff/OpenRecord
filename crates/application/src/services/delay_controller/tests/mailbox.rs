//! The one-slot mailbox: the latest target wins, an emergency stop
//! outranks every stop, an unconfirmed large drop changes nothing.

use std::thread;

use super::*;

#[test]
fn the_latest_target_wins_and_taking_empties_both_slots() {
    let mailbox = DelayMailbox::new(true);
    assert!(!mailbox.pending());
    for seconds in [30, 120, 300] {
        mailbox
            .post_target(TargetCommand::to(delay(seconds)))
            .unwrap();
    }
    mailbox.post_stop(StopChoice::Finish);
    mailbox.post_stop(StopChoice::Now);
    assert!(mailbox.pending());
    let commands = mailbox.take();
    assert_eq!(commands.target, Some(TargetCommand::to(delay(300))));
    assert_eq!(commands.stop, Some(StopChoice::Now));
    assert_eq!(mailbox.take(), Commands::default());
    assert!(!mailbox.pending());
}

#[test]
fn an_emergency_stop_is_never_replaced() {
    let mailbox = DelayMailbox::new(true);
    mailbox.post_stop(StopChoice::Emergency);
    for choice in [
        StopChoice::Now,
        StopChoice::Finish,
        StopChoice::SaveRemaining,
        StopChoice::CancelFinish { save: true },
    ] {
        mailbox.post_stop(choice);
    }
    assert_eq!(mailbox.take().stop, Some(StopChoice::Emergency));
}

#[test]
fn an_unconfirmed_large_drop_is_refused_and_keeps_the_pending_target() {
    let mailbox = DelayMailbox::new(true);
    mailbox.set_applied(delay(300));
    mailbox.post_target(TargetCommand::to(delay(600))).unwrap();
    // 300 -> 100 s is a large drop: refused, the 600 s stays.
    assert_eq!(
        mailbox.post_target(TargetCommand::to(delay(100))),
        Err(PostError::NeedsConfirmation {
            from: delay(300),
            to: delay(100)
        })
    );
    assert_eq!(
        mailbox.post_target(TargetCommand::return_to_live(Lowering::Gradual)),
        Err(PostError::NeedsConfirmation {
            from: delay(300),
            to: StreamDelay::OFF
        })
    );
    assert_eq!(mailbox.take().target, Some(TargetCommand::to(delay(600))));
    // A small drop needs nothing; a confirmed large one passes.
    mailbox.post_target(TargetCommand::to(delay(295))).unwrap();
    mailbox
        .post_target(TargetCommand::to(delay(100)).confirmed())
        .unwrap();
    assert_eq!(
        mailbox.take().target,
        Some(TargetCommand::to(delay(100)).confirmed())
    );
    // With the confirmation off, nothing asks.
    mailbox.set_confirm_large_drop(false);
    assert!(!mailbox.confirms_large_drop());
    mailbox
        .post_target(TargetCommand::return_to_live(Lowering::Skip))
        .unwrap();
    assert!(mailbox.pending());
}

#[test]
fn waiting_returns_at_once_with_a_command_and_wakes_on_a_post() {
    let mailbox = DelayMailbox::new(true);
    assert!(!mailbox.wait(Duration::ZERO));
    mailbox.post_stop(StopChoice::Now);
    assert!(mailbox.wait(Duration::from_secs(3_600)));
    mailbox.take();
    let waiter = {
        let mailbox = mailbox.clone();
        thread::spawn(move || mailbox.wait(Duration::from_secs(3_600)))
    };
    mailbox.post_target(TargetCommand::to(delay(15))).unwrap();
    assert!(waiter.join().unwrap());
}

#[test]
fn the_controller_publishes_its_status_and_the_delay_in_force() {
    let mut rig = Rig::live_for(true, 10);
    rig.set(45);
    let status = rig.mailbox.status();
    assert_eq!(status.target, delay(45));
    assert_eq!(status.state.output, OutputState::Priming);
    assert_eq!(status.state.protection, ProtectionState::Requested);
    assert!(!rig.mailbox.pending());
    // Large drops are measured from the delay in force: 45 -> 0 asks.
    assert!(rig
        .mailbox
        .post_target(TargetCommand::return_to_live(Lowering::Skip))
        .is_err());
}

#[test]
fn the_controller_checks_the_confirmation_again() {
    // A command that reaches the controller without passing the post's
    // check (the setting turned on after the post) is refused there.
    let mut rig = Rig::new(true);
    rig.set(300);
    rig.go_live();
    rig.run(310 * S);
    rig.mailbox.set_confirm_large_drop(false);
    rig.post(TargetCommand::to(delay(30)));
    rig.mailbox.set_confirm_large_drop(true);
    rig.tick();
    assert_eq!(rig.ctl.target(), delay(300));
    assert_eq!(rig.output(), OutputState::Delayed);
    assert!(rig.events.contains(&DelayEvent::NeedsConfirmation {
        from: delay(300),
        to: delay(30)
    }));
}
