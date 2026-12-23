//! Faults: the output falls back, never to live and never to content
//! newer than the delay allows (spec § 7 and § 8.2).

use super::*;

/// Delayed at `seconds` from going live, after `seconds + 20` s.
fn delayed(seconds: u32, slate: bool, settings: ControllerSettings) -> Rig {
    let mut rig = Rig::with(slate, settings);
    rig.set(seconds);
    rig.go_live();
    rig.run((i64::from(seconds) + 20) * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig
}

impl Rig {
    /// The hand-off drops what is captured in the next `ns`: one gap
    /// record, then nothing until then.
    fn drop_for(&mut self, ns: i64) -> u64 {
        let position = {
            let mut data = self.store.borrow_mut();
            let position = data.recs.len() as u64;
            data.recs.push(Rec {
                position,
                epoch: self.feed.epoch,
                capture_ns: self.now,
                video: false,
                key: false,
                gap: true,
            });
            position
        };
        let until = self.now + ns;
        while self.feed.video_at(self.feed.video) <= until {
            self.feed.video += 1;
        }
        while self.feed.audio_at(self.feed.audio) <= until {
            self.feed.audio += 1;
        }
        position
    }

    fn boundary(&self) -> i64 {
        self.lane_protection().unwrap().0
    }

    fn faults(&self) -> Vec<SourceFault> {
        self.events
            .iter()
            .filter_map(|event| match event {
                DelayEvent::Fault(fault) => Some(*fault),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_gap_falls_back_and_resumes_at_the_next_keyframe_at_the_same_delay() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    let lag = rig.status().effective.unwrap();
    let gap = rig.drop_for(500 * MS);
    rig.run(25 * S);
    let first_after = rig
        .store
        .borrow()
        .recs
        .iter()
        .find(|rec| rec.position > gap)
        .map(|rec| rec.capture_ns);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert!(rig.run_until(10 * S, |rig| rig.output() == OutputState::ProtectedFallback));
    assert_eq!(rig.faults(), [SourceFault::Gap(gap)]);
    assert_eq!(rig.ctl.state().storage, StorageHealth::Degraded);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Active);
    assert_ne!(rig.status().filler, Filler::None);
    let fell_back_at = rig.now;
    assert!(rig.run_until(5 * S, |rig| rig.output() == OutputState::Delayed));
    assert_eq!(rig.ctl.state().storage, StorageHealth::Healthy);
    // It resumed at the first keyframe after the gap, at the lag kept.
    let key = *rig
        .store
        .borrow()
        .recs
        .iter()
        .find(|rec| rec.position > gap && rec.key)
        .unwrap();
    assert!(key.capture_ns >= first_after.unwrap());
    let resumed = rig
        .lane()
        .delayed()
        .into_iter()
        .find(|(_, packet)| packet.position > gap)
        .unwrap();
    assert_eq!(resumed.1.position, key.position);
    assert!(resumed.0 > fell_back_at);
    let new_lag = rig.status().effective.unwrap();
    assert!(new_lag >= lag && new_lag < lag + Duration::from_millis(40));
    assert_protected(&rig.lane().delayed(), rig.boundary(), 30 * S);
    assert!(rig.outputs.ends_with(&[
        (OutputState::Delayed, OutputState::ProtectedFallback),
        (OutputState::ProtectedFallback, OutputState::Delayed),
    ]));
}

#[test]
fn a_fault_stops_the_channel_for_good_when_the_user_wants_nothing_in_its_place() {
    let settings = ControllerSettings {
        stop_on_fault: true,
        ..ControllerSettings::default()
    };
    // A slate and broadcast content are there: neither plays.
    let mut rig = delayed(30, true, settings);
    let next = rig.lane().delayed().last().unwrap().1.position + 3;
    rig.store.borrow_mut().corrupt.insert(next);
    assert!(rig.run_until(S, |rig| rig.output() == OutputState::Failed));
    assert!(rig.outputs.ends_with(&[
        (OutputState::Delayed, OutputState::ProtectedFallback),
        (OutputState::ProtectedFallback, OutputState::Failed),
    ]));
    assert_eq!(rig.status().filler, Filler::Suspended);
    let sent = rig.lane().log.len();
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::Failed);
    assert_eq!(rig.lane().log.len(), sent, "nothing more is sent");
}

#[test]
fn a_fault_with_nothing_to_play_fails_and_only_a_stop_leaves() {
    // No slate, and no Replay Loop long enough to play.
    let settings = ControllerSettings {
        min_replay: Duration::from_secs(3_600),
        ..ControllerSettings::default()
    };
    let mut rig = Rig::with(false, settings);
    rig.set(20);
    rig.go_live();
    // Priming with nothing to play suspends the lane and still resumes.
    rig.tick();
    assert_eq!(rig.status().filler, Filler::Suspended);
    assert_eq!(rig.lane().count(|event| *event == LaneEvent::Suspend), 1);
    rig.run(25 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let next = rig.lane().delayed().last().unwrap().1.position + 3;
    rig.store.borrow_mut().corrupt.insert(next);
    assert!(rig.run_until(S, |rig| rig.output() == OutputState::Failed));
    assert_eq!(rig.faults(), [SourceFault::Corrupt(next)]);
    assert!(rig.outputs.ends_with(&[
        (OutputState::Delayed, OutputState::ProtectedFallback),
        (OutputState::ProtectedFallback, OutputState::Failed),
    ]));
    let sent = rig.lane().log.len();
    rig.set(40);
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::Failed);
    assert_eq!(
        rig.lane().log.len(),
        sent + 1,
        "only the raise reaches the lane"
    );
    rig.mailbox.post_stop(StopChoice::Now);
    rig.tick();
    assert!(rig.outputs.ends_with(&[
        (OutputState::Failed, OutputState::Stopping),
        (OutputState::Stopping, OutputState::Disabled),
        (OutputState::Disabled, OutputState::Armed),
    ]));
}

#[test]
fn an_overrun_falls_back_to_the_oldest_keyframe_still_held() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    let next = rig.lane().delayed().last().unwrap().1.position + 1;
    let oldest = rig
        .store
        .borrow()
        .recs
        .iter()
        .find(|rec| rec.position > next + 200 && rec.key)
        .unwrap()
        .position;
    rig.store.borrow_mut().oldest = oldest;
    rig.tick();
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(matches!(rig.faults()[..], [SourceFault::Overrun(_)]));
    assert!(rig.run_until(10 * S, |rig| rig.output() == OutputState::Delayed));
    let resumed: Vec<u64> = positions(&rig.lane().delayed())
        .into_iter()
        .filter(|position| *position > next)
        .collect();
    assert_eq!(resumed[0], oldest);
    assert_protected(&rig.lane().delayed(), rig.boundary(), 30 * S);
}

#[test]
fn a_failed_medium_marks_the_storage_failed_and_plays_the_slate() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.store.borrow_mut().failed = true;
    rig.tick();
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert_eq!(rig.ctl.state().storage, StorageHealth::Failed);
    rig.run(5 * S);
    assert_eq!(rig.status().filler, Filler::Slate);
    assert!(
        rig.lane()
            .count(|event| matches!(event, LaneEvent::Slate(_)))
            > 10
    );
    // The medium does not heal itself: nothing but the slate leaves.
    let sends = rig.lane().delayed().len();
    rig.run(30 * S);
    assert_eq!(rig.lane().delayed().len(), sends);
}

#[test]
fn a_store_that_stops_receiving_falls_back_once_what_it_holds_is_played() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    // The store's writer stops: its thread crashed, or its disk hangs.
    rig.feeding = false;
    let newest = rig.store.borrow().recs.last().unwrap().capture_ns;
    // What the store holds plays out at its delay.
    rig.run(29 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert_eq!(rig.faults(), []);
    // Once the next content is 2 s overdue, the output falls back: a
    // Replay Loop of what was broadcast, which the settings allow.
    assert!(rig.run_until(10 * S, |rig| !rig.faults().is_empty()));
    assert!(matches!(rig.faults()[..], [SourceFault::Stalled(_)]));
    let played = rig.lane().delayed();
    assert_eq!(played.last().unwrap().1.capture_ns, newest);
    let (lag, fell) = (played.last().unwrap().0 - newest, rig.now);
    assert!(fell >= newest + lag + 2 * S && fell <= newest + lag + 2 * S + 2 * rig.step);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert_eq!(rig.ctl.state().storage, StorageHealth::Degraded);
    rig.run(S);
    assert_eq!(rig.status().filler, Filler::Replay);
    // The writer comes back with what it held: the delayed content
    // resumes at a keyframe, at least the delay behind.
    rig.feeding = true;
    rig.run(5 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert_eq!(rig.ctl.state().storage, StorageHealth::Healthy);
    assert!(rig.status().effective.unwrap() >= Duration::from_secs(30));
    assert_protected(&rig.lane().delayed(), rig.boundary(), 30 * S);
}

#[test]
fn an_encoder_session_change_behind_the_cursor_is_never_spliced() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.feed.epoch = 2;
    rig.run(32 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(matches!(rig.faults()[..], [SourceFault::Epoch(_)]));
    rig.run(60 * S);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    let positions: Vec<u64> = positions(&rig.lane().delayed());
    let data = rig.store.borrow();
    assert!(positions
        .iter()
        .all(|position| data.recs[usize::try_from(*position).unwrap()].epoch == 1));
}

#[test]
fn a_refusal_of_the_guard_is_a_violation_and_falls_back() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.ctl.lane_mut().inner_mut().refuse = true;
    rig.tick();
    rig.ctl.lane_mut().inner_mut().refuse = false;
    assert_eq!(rig.ctl.state().protection, ProtectionState::Violated);
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(rig
        .events
        .iter()
        .any(|event| matches!(event, DelayEvent::Violation { .. })));
    assert!(rig.run_until(5 * S, |rig| rig.output() == OutputState::Delayed));
    // The violation stays shown until the user acts.
    assert_eq!(rig.ctl.state().protection, ProtectionState::Violated);
    assert_protected(&rig.lane().delayed(), rig.boundary(), 30 * S);
}

#[test]
fn a_full_lane_is_offered_the_packet_again_and_nothing_is_lost() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.ctl.lane_mut().inner_mut().full = true;
    rig.now += rig.step;
    rig.feed.until(&rig.store, rig.now);
    let wake = rig.ctl.tick(rig.now);
    assert_eq!(wake, Some(rig.now + 10 * MS));
    rig.run(S);
    rig.ctl.lane_mut().inner_mut().full = false;
    rig.run(2 * S);
    for pair in positions(&rig.lane().delayed()).windows(2) {
        assert_eq!(pair[1], pair[0] + 1);
    }
    assert_eq!(rig.output(), OutputState::Delayed);
}

#[test]
fn a_reconnection_resumes_at_a_stored_keyframe_at_least_the_delay_old() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.ctl.connection_lost(rig.now);
    rig.collect_events();
    assert_eq!(rig.output(), OutputState::Reconnecting);
    let sends = rig.lane().delayed().len();
    rig.run(5 * S);
    assert_eq!(
        rig.lane().delayed().len(),
        sends,
        "nothing while disconnected"
    );
    rig.ctl.reconnected(rig.now);
    rig.collect_events();
    assert_eq!(rig.output(), OutputState::Delayed);
    rig.tick();
    let first = rig.lane().delayed()[sends].1;
    assert!(first.key);
    assert!(first.capture_ns <= rig.now - 30 * S);
    assert!(first.capture_ns > rig.now - 30 * S - GOP - rig.step);
    assert_protected(&rig.lane().delayed(), rig.boundary(), 30 * S);
}

#[test]
fn a_reconnection_without_a_stored_keyframe_falls_back_until_one_is_due() {
    let mut rig = delayed(30, true, ControllerSettings::default());
    rig.ctl.connection_lost(rig.now);
    let len = rig.store.borrow().recs.len() as u64;
    rig.store.borrow_mut().oldest = len;
    rig.ctl.reconnected(rig.now);
    rig.collect_events();
    assert_eq!(rig.output(), OutputState::ProtectedFallback);
    assert!(rig.run_until(40 * S, |rig| rig.output() == OutputState::Delayed));
    let first = rig
        .lane()
        .delayed()
        .into_iter()
        .find(|(_, packet)| packet.position >= len)
        .unwrap();
    assert!(first.1.key);
    assert!(first.0 >= first.1.capture_ns + 30 * S);
}
