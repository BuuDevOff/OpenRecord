//! Tests of the Instant Delay controller (`TASK.md` 17.5a to 17.5e).
//!
//! A synthetic store (`FakeSource`) holds a stream of 30 fps video with a
//! keyframe every 2 s and AAC frames at 48 kHz, appended in capture order
//! as a manual clock advances. A recording lane (`RecLane`) keeps
//! everything the controller hands it. `Rig` ties them together: each
//! step of the clock appends what was captured, then ticks the
//! controller. The lane sits behind the real leak guard
//! (`GuardedLane`), so every packet also passes the guard of 17.6a.
//! Nothing sleeps and nothing runs on another thread.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};

use super::guarded::GuardedLane;
use super::*;

mod effects;
mod emergency;
mod faults;
mod mailbox;
mod property;
mod sequences;
mod stops;
mod store;
mod transitions;

pub(super) const S: i64 = 1_000_000_000;
pub(super) const MS: i64 = 1_000_000;
/// One video frame at 30 fps, rounded down.
pub(super) const FRAME: i64 = S / 30;
/// The GOP: 60 frames, 2 s.
pub(super) const GOP_FRAMES: i64 = 60;
pub(super) const GOP: i64 = 2 * S;
/// When the synthetic stream starts on the media clock.
pub(super) const START: i64 = 1_000 * S;

pub(super) fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rec {
    pub position: u64,
    pub epoch: u32,
    pub capture_ns: i64,
    pub video: bool,
    pub key: bool,
    pub gap: bool,
}

#[derive(Debug, Default)]
pub(super) struct StoreData {
    pub recs: Vec<Rec>,
    /// Records before this position are no longer held.
    pub oldest: u64,
    pub corrupt: HashSet<u64>,
    pub failed: bool,
    pub retained: Option<StreamDelay>,
}

/// A packet as the fake lane takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Pkt {
    pub position: u64,
    pub capture_ns: i64,
    pub video: bool,
    pub key: bool,
}

#[derive(Debug, Clone)]
pub(super) struct FakeSource(pub Rc<RefCell<StoreData>>);

#[derive(Debug)]
pub(super) struct FakeReader {
    data: Rc<RefCell<StoreData>>,
    position: u64,
    retains: bool,
}

impl DelaySource for FakeSource {
    type Packet = Pkt;
    type Epoch = u32;
    type Reader = FakeReader;

    fn open_reader(&self) -> Result<FakeReader, SourceError> {
        let mut data = self.0.borrow_mut();
        // The first reader is the controller's playhead: it alone asks
        // for retention.
        let retains = data.retained.is_none();
        data.retained = Some(StreamDelay::OFF);
        Ok(FakeReader {
            position: data.recs.len() as u64,
            data: Rc::clone(&self.0),
            retains,
        })
    }

    fn keyframe_at_or_before(&self, at_ns: i64, epoch: Option<u32>) -> Option<Keyframe<u32>> {
        let data = self.0.borrow();
        data.recs
            .iter()
            .rev()
            .filter(|rec| rec.position >= data.oldest && rec.key && !rec.gap)
            .find(|rec| rec.capture_ns <= at_ns && epoch.is_none_or(|epoch| rec.epoch == epoch))
            .map(key_of)
    }

    fn keyframe_from(&self, position: u64, epoch: Option<u32>) -> Option<Keyframe<u32>> {
        let data = self.0.borrow();
        let from = position.max(data.oldest);
        data.recs
            .iter()
            .filter(|rec| rec.position >= from && rec.key && !rec.gap)
            .find(|rec| epoch.is_none_or(|epoch| rec.epoch == epoch))
            .map(key_of)
    }
}

fn key_of(rec: &Rec) -> Keyframe<u32> {
    Keyframe {
        position: rec.position,
        epoch: rec.epoch,
        capture_ns: rec.capture_ns,
    }
}

impl SourceReader for FakeReader {
    type Packet = Pkt;
    type Epoch = u32;

    fn position(&self) -> u64 {
        self.position
    }

    fn seek(&mut self, keyframe: &Keyframe<u32>) {
        self.position = keyframe.position;
    }

    fn seek_newest(&mut self) {
        self.position = self.data.borrow().recs.len() as u64;
    }

    fn next(&mut self) -> Result<SourceRead<Pkt, u32>, SourceError> {
        let data = self.data.borrow();
        if data.failed {
            return Err(SourceError::Failed);
        }
        let position = self.position;
        if position < data.oldest {
            return Err(SourceError::Overrun { position });
        }
        let Some(rec) = data.recs.get(usize::try_from(position).unwrap()) else {
            return Ok(SourceRead::Pending);
        };
        if data.corrupt.contains(&position) {
            return Err(SourceError::Corrupt { position });
        }
        self.position += 1;
        if rec.gap {
            return Ok(SourceRead::Gap {
                position,
                capture_ns: rec.capture_ns,
            });
        }
        Ok(SourceRead::Item(SourceItem {
            position,
            epoch: rec.epoch,
            capture_ns: rec.capture_ns,
            is_video: rec.video,
            is_keyframe: rec.key,
            packet: Pkt {
                position,
                capture_ns: rec.capture_ns,
                video: rec.video,
                key: rec.key,
            },
        }))
    }

    fn retain(&mut self, delay: StreamDelay) {
        if self.retains {
            self.data.borrow_mut().retained = Some(delay);
        }
    }
}

/// What the lane was handed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LaneEvent {
    Protect(ProtectionChange),
    Splice(Segment),
    Send {
        now: i64,
        content: Content,
        packet: Pkt,
    },
    Slate(i64),
    Suspend,
    End,
}

#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)] // each what a test scripts
pub(super) struct RecLane {
    pub log: Vec<LaneEvent>,
    pub slate_ready: bool,
    /// Packets offered while set are refused as full.
    pub full: bool,
    /// Packets offered while set are refused by the guard.
    pub refuse: bool,
    pub clip_ready: bool,
    /// The lane's own runs of content at another speed; it cannot make any
    /// when `None`.
    pub runs: Option<Runs>,
}

/// The runs a [`RecLane`] is asked for, as a test scripts them.
#[derive(Debug, Default)]
pub(super) struct Runs {
    pub asked: Vec<(u64, RetimeUntil, Retiming)>,
    /// What [`DelayLane::retimed_ready`] answers.
    pub ready: Option<bool>,
    /// How long a run plays and the keyframe it ends at; it goes on when
    /// `None`.
    pub ends: Option<(i64, u64)>,
    pub fails: bool,
    /// Whether one was asked for and not let go of.
    pub open: bool,
}

impl RecLane {
    pub fn sends(&self) -> impl Iterator<Item = (i64, Content, Pkt)> + '_ {
        self.log.iter().filter_map(|event| match *event {
            LaneEvent::Send {
                now,
                content,
                packet,
            } => Some((now, content, packet)),
            _ => None,
        })
    }

    pub fn delayed(&self) -> Vec<(i64, Pkt)> {
        self.sends()
            .filter(|(_, content, _)| *content == Content::Delayed)
            .map(|(now, _, packet)| (now, packet))
            .collect()
    }

    pub fn count(&self, wanted: impl Fn(&LaneEvent) -> bool) -> usize {
        self.log.iter().filter(|event| wanted(event)).count()
    }
}

impl DelayLane<Pkt> for RecLane {
    fn protect(&mut self, change: ProtectionChange) {
        self.log.push(LaneEvent::Protect(change));
    }

    fn splice(&mut self, segment: Segment) {
        self.log.push(LaneEvent::Splice(segment));
    }

    fn send(
        &mut self,
        packet: Pkt,
        content: Content,
        _capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (Pkt, LaneRefusal)> {
        if self.refuse {
            return Err((packet, LaneRefusal::Refused));
        }
        if self.full {
            return Err((packet, LaneRefusal::Full));
        }
        self.log.push(LaneEvent::Send {
            now: now_ns,
            content,
            packet,
        });
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        self.slate_ready
    }

    fn slate(&mut self, until_ns: i64) {
        self.log.push(LaneEvent::Slate(until_ns));
    }

    fn clip_ready(&self) -> bool {
        self.clip_ready
    }

    fn retime(
        &mut self,
        start: u64,
        until: RetimeUntil,
        retiming: Retiming,
        _behind: StreamDelay,
    ) -> bool {
        let Some(runs) = &mut self.runs else {
            return false;
        };
        runs.asked.push((start, until, retiming));
        runs.open = true;
        if runs.ready.is_none() {
            runs.ready = Some(false);
        }
        true
    }

    fn retimed_ready(&self) -> Option<bool> {
        self.runs.as_ref().filter(|runs| runs.open)?.ready
    }

    fn retimed(&mut self, played_ns: i64, _now_ns: i64) -> RetimeStep {
        let Some(runs) = self.runs.as_mut().filter(|runs| runs.open && !runs.fails) else {
            return RetimeStep::Failed;
        };
        match runs.ends {
            Some((length_ns, resume)) if played_ns >= length_ns => {
                runs.open = false;
                RetimeStep::Ended { resume, length_ns }
            }
            _ => RetimeStep::Playing,
        }
    }

    fn drop_retimed(&mut self) {
        if let Some(runs) = &mut self.runs {
            runs.open = false;
        }
    }

    fn suspend(&mut self) {
        self.log.push(LaneEvent::Suspend);
    }

    fn end(&mut self) {
        self.log.push(LaneEvent::End);
    }
}

/// A synthetic encoder: 30 fps video with a keyframe every `gop_frames`
/// frames and 48 kHz AAC frames, appended in capture order.
#[derive(Debug, Clone)]
pub(super) struct Feed {
    pub start: i64,
    pub frame: i64,
    pub gop_frames: i64,
    pub video: i64,
    pub audio: i64,
    pub epoch: u32,
}

impl Feed {
    pub fn new(start: i64) -> Self {
        Self {
            start,
            frame: FRAME,
            gop_frames: GOP_FRAMES,
            video: 0,
            audio: 0,
            epoch: 1,
        }
    }

    pub fn video_at(&self, index: i64) -> i64 {
        self.start + index * self.frame
    }

    pub fn audio_at(&self, index: i64) -> i64 {
        self.start + index * 1_024 * S / 48_000
    }

    /// Append everything captured at or before `now`.
    pub fn until(&mut self, store: &RefCell<StoreData>, now: i64) {
        let mut data = store.borrow_mut();
        loop {
            let (video, audio) = (self.video_at(self.video), self.audio_at(self.audio));
            let (capture_ns, is_video) = if video <= audio {
                (video, true)
            } else {
                (audio, false)
            };
            if capture_ns > now {
                return;
            }
            let key = is_video && self.video % self.gop_frames == 0;
            if is_video {
                self.video += 1;
            } else {
                self.audio += 1;
            }
            let position = data.recs.len() as u64;
            data.recs.push(Rec {
                position,
                epoch: self.epoch,
                capture_ns,
                video: is_video,
                key,
                gap: false,
            });
        }
    }
}

/// A controller over the fake store and lane, with a manual clock.
pub(super) struct Rig {
    pub ctl: DelayController<FakeSource, GuardedLane<RecLane>>,
    pub mailbox: DelayMailbox,
    pub store: Rc<RefCell<StoreData>>,
    pub feed: Feed,
    pub now: i64,
    pub step: i64,
    /// Whether the encoder runs: it starts when the stream goes live.
    pub feeding: bool,
    pub outputs: Vec<(OutputState, OutputState)>,
    pub events: Vec<DelayEvent>,
}

impl Rig {
    /// Not live yet, at [`START`], the slate ready if `slate`, large
    /// drops confirmed by the user.
    pub fn new(slate: bool) -> Self {
        Self::with(slate, ControllerSettings::default())
    }

    pub fn with(slate: bool, settings: ControllerSettings) -> Self {
        let store = Rc::new(RefCell::new(StoreData::default()));
        let mailbox = DelayMailbox::new(true);
        let lane = GuardedLane::new(RecLane {
            slate_ready: slate,
            ..RecLane::default()
        });
        let ctl = DelayController::new(
            FakeSource(Rc::clone(&store)),
            lane,
            mailbox.clone(),
            settings,
        )
        .unwrap();
        Self {
            ctl,
            mailbox,
            store,
            feed: Feed::new(START),
            now: START,
            step: 20 * MS,
            feeding: false,
            outputs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Live at no delay, for `seconds` of stream.
    pub fn live_for(slate: bool, seconds: i64) -> Self {
        let mut rig = Self::new(slate);
        rig.go_live();
        rig.run(seconds * S);
        rig
    }

    /// The stream goes live now: what it captures from now on is stored.
    pub fn go_live(&mut self) {
        if !self.feeding {
            self.feeding = true;
            self.feed.start = self.now;
        }
        self.ctl.went_live(self.now);
        self.feed.until(&self.store, self.now);
        self.collect_events();
    }

    /// Take the controller's events; the leak guard must never have
    /// refused anything the controller handed out.
    pub fn collect_events(&mut self) {
        assert_eq!(self.ctl.lane().guard().counts().refused, 0);
        for event in self.ctl.events() {
            if let DelayEvent::Output { from, to } = event {
                assert!(from.allows(to), "{from:?} -> {to:?}");
                self.outputs.push((from, to));
            }
            self.events.push(event);
        }
    }

    /// One step of the clock: append what was captured, then tick.
    pub fn tick(&mut self) {
        self.now += self.step;
        if self.feeding {
            self.feed.until(&self.store, self.now);
        }
        self.ctl.tick(self.now);
        self.collect_events();
    }

    /// Tick for `ns` of wall time.
    pub fn run(&mut self, ns: i64) {
        let end = self.now + ns;
        while self.now < end {
            self.tick();
        }
    }

    /// Tick until `done` holds, for at most `ns`; whether it held.
    pub fn run_until(&mut self, ns: i64, done: impl Fn(&Self) -> bool) -> bool {
        let end = self.now + ns;
        while self.now < end {
            self.tick();
            if done(self) {
                return true;
            }
        }
        false
    }

    pub fn post(&self, command: TargetCommand) {
        self.mailbox.post_target(command).unwrap();
    }

    pub fn set(&mut self, seconds: u32) {
        self.post(TargetCommand::to(delay(seconds)).confirmed());
        self.tick();
    }

    pub fn output(&self) -> OutputState {
        self.ctl.state().output
    }

    pub fn status(&self) -> DelayStatus {
        self.ctl.status(self.now)
    }

    /// The lane behind the leak guard.
    pub fn lane(&self) -> &RecLane {
        self.ctl.lane().inner()
    }

    /// The protection the lane was told last, as (boundary, delay).
    pub fn lane_protection(&self) -> Option<(i64, i64)> {
        let mut protection = None;
        for event in &self.lane().log {
            match *event {
                LaneEvent::Protect(ProtectionChange::Activate { boundary_ns, delay }) => {
                    protection = Some((boundary_ns, seconds_ns(delay)));
                }
                LaneEvent::Protect(
                    ProtectionChange::Raise(delay) | ProtectionChange::Lower(delay),
                ) => {
                    protection = if delay.is_off() {
                        None
                    } else {
                        protection.map(|(boundary, _)| (boundary, seconds_ns(delay)))
                    };
                }
                _ => {}
            }
        }
        protection
    }

    pub fn last_key_at_or_before(&self, at: i64) -> Rec {
        *self
            .store
            .borrow()
            .recs
            .iter()
            .rev()
            .find(|rec| rec.key && rec.capture_ns <= at)
            .unwrap()
    }

    pub fn rec(&self, position: u64) -> Rec {
        self.store.borrow().recs[usize::try_from(position).unwrap()]
    }
}

/// No captured packet left before `capture + delay` once captured at or
/// after the boundary: the guarantee of ADR-0089 § 7.
pub(super) fn assert_protected(sends: &[(i64, Pkt)], boundary: i64, delay_ns: i64) {
    for &(now, packet) in sends {
        assert!(
            packet.capture_ns < boundary || packet.capture_ns + delay_ns <= now,
            "packet {} captured at {} left at {now}: boundary {boundary}, delay {delay_ns}",
            packet.position,
            packet.capture_ns,
        );
    }
}

/// The positions played after `from`, as a set.
pub(super) fn positions(sends: &[(i64, Pkt)]) -> Vec<u64> {
    sends.iter().map(|(_, packet)| packet.position).collect()
}

#[test]
fn live_at_no_delay_plays_everything_as_it_is_stored() {
    let rig = Rig::live_for(false, 10);
    assert_eq!(rig.output(), OutputState::Disabled);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Off);
    let sent = rig.lane().delayed();
    assert_eq!(sent.len(), rig.store.borrow().recs.len());
    for (now, packet) in &sent {
        assert!(*now - packet.capture_ns <= rig.step, "{packet:?} at {now}");
    }
    assert_eq!(rig.status().built, Duration::ZERO);
    assert_eq!(rig.outputs, []);
}

#[test]
fn a_delay_set_before_going_live_arms_then_primes_on_the_slate() {
    let mut rig = Rig::new(true);
    rig.set(30);
    assert_eq!(rig.output(), OutputState::Armed);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Requested);
    assert!(rig.lane().log.is_empty(), "nothing goes out before live");
    let live_at = rig.now;
    rig.go_live();
    assert_eq!(rig.output(), OutputState::Priming);
    assert_eq!(rig.lane_protection(), Some((live_at, 30 * S)));
    rig.run(10 * S);
    let status = rig.status();
    assert_eq!(status.filler, Filler::Slate, "no history to replay");
    assert_eq!(rig.ctl.state().protection, ProtectionState::Requested);
    assert!(status.build_left.unwrap() <= Duration::from_secs(20));
    assert_eq!(rig.lane().delayed(), []);
    assert!(
        rig.lane()
            .count(|event| matches!(event, LaneEvent::Slate(_)))
            > 50
    );
    rig.run(21 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Active);
    let sent = rig.lane().delayed();
    // The first keyframe stored from going live, played 30 s after its
    // capture (up to one step of the clock later).
    let first = sent.first().unwrap();
    assert!(first.1.key);
    assert_eq!(first.1.capture_ns, live_at);
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(30));
    assert!(effective < Duration::from_secs(30) + Duration::from_nanos(rig.step.unsigned_abs()));
    assert_protected(&sent, live_at, 30 * S);
    assert_eq!(
        rig.outputs,
        [
            (OutputState::Disabled, OutputState::Armed),
            (OutputState::Armed, OutputState::Priming),
            (OutputState::Priming, OutputState::Delayed),
        ]
    );
}

#[test]
fn activation_while_live_replays_broadcast_content_then_resumes_at_the_hold() {
    let mut rig = Rig::live_for(true, 60);
    let before = rig.lane().delayed().len();
    let last_sent = rig.lane().delayed().last().unwrap().1;
    let boundary = rig.now + rig.step;
    rig.set(90);
    assert_eq!(rig.output(), OutputState::Priming);
    assert_eq!(rig.lane_protection(), Some((boundary, 90 * S)));
    assert_eq!(rig.status().filler, Filler::Replay);
    rig.run(30 * S);
    // The Replay Loop plays content captured before the boundary only.
    let replayed: Vec<Pkt> = rig
        .lane()
        .sends()
        .filter(|(_, content, _)| *content == Content::Replay)
        .map(|(_, _, packet)| packet)
        .collect();
    assert!(replayed.len() > 1_000);
    assert!(replayed.iter().all(|packet| packet.capture_ns < boundary));
    // Its loops are about 30 s and start at keyframes.
    let loops = rig
        .lane()
        .count(|event| *event == LaneEvent::Splice(Segment::Replay));
    assert!(loops >= 1);
    rig.run(61 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Active);
    let delayed = rig.lane().delayed();
    let resumed = &delayed[before..];
    // It resumes at the keyframe of the GOP it was playing: nothing is
    // lost, at most that GOP is played again.
    let hold = rig.last_key_at_or_before(last_sent.capture_ns);
    assert_eq!(resumed[0].1.position, hold.position);
    assert!(resumed[0].1.position <= last_sent.position + 1);
    for pair in positions(resumed).windows(2) {
        assert_eq!(pair[1], pair[0] + 1, "nothing skipped after the hold");
    }
    assert_protected(&delayed, boundary, 90 * S);
    let status = rig.status();
    assert_eq!(status.target, delay(90));
    assert!(status.built >= Duration::from_secs(90));
    assert!(status.effective.unwrap() < Duration::from_secs(92));
}

#[test]
fn an_increase_without_old_enough_history_plays_the_slate() {
    // From 60 s to 180 s: content broadcast so far is at most 60 s old
    // plus what was already stored, so none of it is 180 s old and it
    // was captured after the boundary: the guard would refuse a replay.
    let mut rig = Rig::new(true);
    rig.set(60);
    let boundary = rig.now;
    rig.go_live();
    rig.run(100 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let before = rig.lane().delayed().len();
    let last_sent = rig.lane().delayed().last().unwrap().1;
    rig.set(180);
    assert_eq!(rig.output(), OutputState::IncreasingDelay);
    assert_eq!(rig.ctl.state().protection, ProtectionState::Active);
    assert_eq!(rig.status().filler, Filler::Slate);
    assert_eq!(rig.lane_protection(), Some((boundary, 180 * S)));
    rig.run(119 * S);
    assert_eq!(rig.output(), OutputState::IncreasingDelay);
    assert!(rig.status().build_left.unwrap() <= Duration::from_secs(2));
    rig.run(3 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let delayed = rig.lane().delayed();
    let resumed = &delayed[before..];
    let hold = rig.last_key_at_or_before(last_sent.capture_ns);
    assert_eq!(resumed[0].1.position, hold.position);
    for pair in positions(resumed).windows(2) {
        assert_eq!(pair[1], pair[0] + 1);
    }
    assert_protected(&delayed[before..], boundary, 180 * S);
    assert!(rig
        .lane()
        .sends()
        .all(|(_, content, _)| content == Content::Delayed));
}

#[test]
fn an_increase_replays_content_from_before_the_boundary() {
    // Live at 0 for 100 s, then 30 s, then 60 s: content from before the
    // first command is still held and may be replayed.
    let mut rig = Rig::live_for(true, 100);
    let boundary = rig.now + rig.step;
    rig.set(30);
    rig.run(40 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    rig.set(60);
    assert_eq!(rig.output(), OutputState::IncreasingDelay);
    assert_eq!(rig.status().filler, Filler::Replay);
    rig.run(31 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    for (now, content, packet) in rig.lane().sends() {
        if content == Content::Replay {
            assert!(packet.capture_ns < boundary || packet.capture_ns + 60 * S <= now);
        }
    }
}

#[test]
fn an_instant_skip_jumps_to_the_keyframe_of_the_new_delay() {
    let mut rig = Rig::new(true);
    rig.set(300);
    rig.go_live();
    rig.run(400 * S);
    assert_eq!(rig.output(), OutputState::Delayed);
    let before = rig.lane().delayed().len();
    let next = rig.lane().delayed().last().unwrap().1.position + 1;
    rig.post(TargetCommand::to(delay(60)).confirmed().saving_skipped());
    rig.tick();
    assert_eq!(rig.output(), OutputState::Delayed);
    assert!(rig.outputs.ends_with(&[
        (OutputState::Delayed, OutputState::DecreasingDelay),
        (OutputState::DecreasingDelay, OutputState::Delayed),
    ]));
    let skipped = rig
        .events
        .iter()
        .find_map(|event| match event {
            DelayEvent::Skipped(span) => Some(*span),
            _ => None,
        })
        .unwrap();
    assert!(skipped.save);
    assert!(skipped.from_position <= next);
    let key = rig.rec(skipped.to_position);
    assert!(key.key && key.capture_ns <= rig.now - 60 * S);
    assert!(key.capture_ns > rig.now - 60 * S - GOP);
    let effective = rig.status().effective.unwrap();
    assert!(effective >= Duration::from_secs(60) && effective < Duration::from_secs(62));
    let after = &rig.lane().delayed()[before..];
    assert_eq!(after[0].1.position, skipped.to_position);
    assert!(matches!(
        rig.lane().log.iter().rev().find(|event| matches!(event, LaneEvent::Protect(_))),
        Some(LaneEvent::Protect(ProtectionChange::Lower(d))) if *d == delay(60)
    ));
}

#[test]
fn a_gradual_decrease_trims_gop_tails_at_the_estimated_pace() {
    let mut rig = Rig::new(true);
    rig.set(120);
    let boundary = rig.now;
    rig.go_live();
    rig.run(200 * S);
    rig.post(
        TargetCommand::to(delay(60))
            .by(Lowering::Gradual)
            .confirmed(),
    );
    rig.tick();
    assert_eq!(rig.output(), OutputState::CatchingUp);
    let estimate = rig.status().catch_up_left.unwrap();
    // 60 s at 10 % of each GOP: 540 s.
    assert!(estimate >= Duration::from_secs(540) && estimate < Duration::from_secs(541));
    let took = rig.run_until(600 * S, |rig| rig.output() == OutputState::Delayed);
    assert!(took);
    let elapsed = rig.now - (START + 200 * S);
    assert!(
        (530 * S..=545 * S).contains(&elapsed),
        "took {} s",
        elapsed / S
    );
    assert_eq!(rig.status().effective, Some(Duration::from_secs(60)));
    assert_eq!(rig.status().catch_up_left, None);
    let delayed = rig.lane().delayed();
    assert_protected(&delayed, boundary, 60 * S);
    // Every GOP keeps its keyframe; only tails are dropped.
    let keys = delayed.iter().filter(|(_, packet)| packet.key).count();
    let stored_keys = rig
        .store
        .borrow()
        .recs
        .iter()
        .filter(|rec| rec.key && rec.capture_ns + 60 * S <= rig.now)
        .count();
    assert!(keys + 1 >= stored_keys, "{keys} of {stored_keys} keyframes");
    assert!(
        rig.lane()
            .count(|event| *event == LaneEvent::Splice(Segment::Delayed))
            > 250
    );
}

#[test]
fn retention_follows_the_larger_of_the_lag_and_the_target() {
    let mut rig = Rig::live_for(true, 5);
    assert_eq!(rig.store.borrow().retained, Some(StreamDelay::OFF));
    rig.set(90);
    assert_eq!(rig.store.borrow().retained, Some(delay(90)));
    rig.run(95 * S);
    // The lag is 90 s or a step more: its whole seconds are kept.
    let retained = rig.store.borrow().retained.unwrap();
    assert!(
        retained == delay(90) || retained == delay(91),
        "{retained:?}"
    );
}
