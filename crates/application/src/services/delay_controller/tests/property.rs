//! Random sessions: no packet newer than the protection allows is ever
//! handed to the lane (ADR-0089 § 7).
//!
//! Each session draws a GOP length, a clock step, a trim share, whether
//! the slate is ready, and a few hundred actions at random times: targets
//! from 0 to 300 s (and sometimes 1200 s), raised or lowered by a skip or
//! gradually, confirmed or not, posted alone or two at once; stops of
//! every kind and going live again; gaps, corrupt records, overruns and a
//! failed medium; lost and restored connections; a lane that is full for
//! a while.
//!
//! The oracle is a model of the protection written from the
//! specification, not from the controller: protection starts at the tick
//! that applies a raise from 0 (or at going live with a delay set) with
//! that tick's time as the boundary; a raise applies at its tick; a
//! lowering applies at its tick only when it is not a large drop, or is
//! confirmed, or the confirmation is off; nothing applies while a stop
//! finishes; a stop ends it. Every packet handed out must satisfy the
//! model: captured before the boundary, or at least the delay ago. It
//! must also never come from the future, and nothing may leave between
//! the end of the output and going live again.
//!
//! The generator is a xorshift64* written here; a failure names its
//! seed.

use super::*;
use crate::ports::preferences::is_large_drop;

/// xorshift64* (Vigna, 2016).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Debug, Default)]
struct Model {
    live: bool,
    target: u32,
    confirm: bool,
    protection: Option<(i64, i64)>,
    finishing: bool,
    pending: Option<TargetCommand>,
    stop: Option<StopChoice>,
}

impl Model {
    /// Apply what the tick at `now` takes from the mailbox.
    fn tick(&mut self, now: i64) {
        if let Some(stop) = self.stop.take() {
            match stop {
                StopChoice::Emergency => {
                    self.end();
                    self.pending = None;
                    return;
                }
                StopChoice::Now | StopChoice::SaveRemaining => self.end(),
                StopChoice::Finish => {
                    if self.live {
                        self.finishing = true;
                    }
                }
                StopChoice::CancelFinish { .. } => {
                    if self.finishing {
                        self.end();
                    }
                }
            }
        }
        let Some(command) = self.pending.take() else {
            return;
        };
        let (old, new) = (self.target, command.delay.seconds());
        let refused = self.finishing
            || new == old
            || (self.confirm && !command.confirmed && is_large_drop(delay(old), command.delay));
        if refused {
            return;
        }
        self.target = new;
        if !self.live {
            self.protection = None;
            return;
        }
        let delay_ns = i64::from(new) * S;
        self.protection = match self.protection {
            _ if new == 0 => None,
            Some((boundary, _)) => Some((boundary, delay_ns)),
            None => Some((now, delay_ns)),
        };
    }

    fn end(&mut self) {
        self.live = false;
        self.finishing = false;
        self.protection = None;
    }

    fn went_live(&mut self, now: i64) {
        if self.live {
            return;
        }
        self.live = true;
        if self.target > 0 {
            self.protection = Some((now, i64::from(self.target) * S));
        }
    }
}

fn random_target(rng: &mut Rng) -> TargetCommand {
    let seconds = if rng.chance(3) {
        1_200
    } else {
        u32::try_from(rng.below(301)).unwrap()
    };
    let mut command = TargetCommand::to(delay(seconds));
    if rng.chance(50) {
        command = command.by(Lowering::Gradual);
    }
    if rng.chance(70) {
        command = command.confirmed();
    }
    if rng.chance(20) {
        command = command.saving_skipped();
    }
    command
}

/// What the sessions exercised, so that a pass is not vacuous.
#[derive(Debug, Default, Clone, Copy)]
struct Seen {
    /// Delayed packets captured at or after the boundary while protected.
    protected: u64,
    /// Replayed packets while protected.
    replayed: u64,
    skips: u64,
    /// Splices into delayed content: resumes, skips, trims.
    splices: u64,
    fallbacks: u64,
    catch_ups: u64,
}

struct Session {
    seed: u64,
    seen: Seen,
    rng: Rng,
    rig: Rig,
    model: Model,
    checked: usize,
    ended: bool,
}

impl Session {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let settings = ControllerSettings {
            trim: TrimPercent::new(u8::try_from(5 + rng.below(46)).unwrap()).unwrap(),
            replay_window: Duration::from_secs(5 + rng.below(40)),
            ..ControllerSettings::default()
        };
        let mut rig = Rig::with(rng.chance(80), settings);
        rig.feed.gop_frames = [15, 30, 60, 120][usize::try_from(rng.below(4)).unwrap()];
        rig.step = [5, 10, 20, 33][usize::try_from(rng.below(4)).unwrap()] * MS;
        let confirm = rng.chance(80);
        rig.mailbox.set_confirm_large_drop(confirm);
        Self {
            seed,
            seen: Seen::default(),
            rng,
            rig,
            model: Model {
                confirm,
                ..Model::default()
            },
            checked: 0,
            ended: false,
        }
    }

    fn post_targets(&mut self) {
        for _ in 0..=self.rng.below(2) {
            let command = random_target(&mut self.rng);
            if self.rig.mailbox.post_target(command).is_ok() {
                self.model.pending = Some(command);
            }
        }
    }

    fn post_stop(&mut self) {
        let choice = match self.rng.below(6) {
            0 => StopChoice::Now,
            1 | 2 => StopChoice::Finish,
            3 => StopChoice::SaveRemaining,
            4 => StopChoice::CancelFinish {
                save: self.rng.chance(50),
            },
            _ => StopChoice::Emergency,
        };
        self.rig.mailbox.post_stop(choice);
        if self.model.stop != Some(StopChoice::Emergency) {
            self.model.stop = Some(choice);
        }
    }

    fn damage(&mut self, kind: u64) {
        let rig = &mut self.rig;
        let mut data = rig.store.borrow_mut();
        let len = data.recs.len() as u64;
        match kind {
            0 => data.recs.push(Rec {
                position: len,
                epoch: rig.feed.epoch,
                capture_ns: rig.now,
                video: false,
                key: false,
                gap: true,
            }),
            1 => {
                let position = len.saturating_sub(self.rng.below(3_000));
                data.corrupt.insert(position);
            }
            2 => data.oldest = data.oldest.max(len.saturating_sub(self.rng.below(20_000))),
            _ => data.failed = !data.failed,
        }
    }

    fn act(&mut self) {
        match self.rng.below(100) {
            0..=39 => self.post_targets(),
            40..=47 => self.post_stop(),
            48..=57 => {
                self.rig.go_live();
                self.model.went_live(self.rig.now);
                self.ended = false;
            }
            58..=61 => self.damage(0),
            62..=64 => self.damage(1),
            65..=66 => self.damage(2),
            67 => self.damage(3),
            68..=72 => {
                self.rig.ctl.connection_lost(self.rig.now);
                self.rig.collect_events();
            }
            73..=77 => {
                self.rig.ctl.reconnected(self.rig.now);
                self.rig.collect_events();
            }
            78..=81 => {
                let full = self.rig.ctl.lane().inner().full;
                self.rig.ctl.lane_mut().inner_mut().full = !full;
            }
            _ => {}
        }
    }

    /// One tick of the clock, then every packet handed out checked
    /// against the model.
    fn tick(&mut self, action: usize) {
        let rig = &mut self.rig;
        rig.now += rig.step;
        rig.feed.until(&rig.store, rig.now);
        self.model.tick(rig.now);
        rig.ctl.tick(rig.now);
        rig.collect_events();
        let seed = self.seed;
        let log = &rig.ctl.lane().inner().log;
        for event in &log[self.checked..] {
            match *event {
                LaneEvent::Send {
                    now,
                    packet,
                    content,
                } => {
                    assert!(
                        !self.ended,
                        "seed {seed}, action {action}: sent after the end"
                    );
                    assert!(
                        packet.capture_ns <= now,
                        "seed {seed}, action {action}: from the future"
                    );
                    if let Some((boundary, delay_ns)) = self.model.protection {
                        match content {
                            Content::Delayed if packet.capture_ns >= boundary => {
                                self.seen.protected += 1;
                            }
                            Content::Replay => self.seen.replayed += 1,
                            Content::Delayed => {}
                        }
                        assert!(
                            packet.capture_ns < boundary || packet.capture_ns + delay_ns <= now,
                            "seed {seed}, action {action}: packet {} captured at {} left at \
                             {now}, boundary {boundary}, delay {delay_ns}",
                            packet.position,
                            packet.capture_ns,
                        );
                    }
                }
                LaneEvent::End => self.ended = true,
                LaneEvent::Splice(Segment::Delayed) => self.seen.splices += 1,
                _ => {}
            }
        }
        self.checked = log.len();
        for event in &rig.events {
            match event {
                DelayEvent::Skipped(_) => self.seen.skips += 1,
                DelayEvent::Output {
                    to: OutputState::ProtectedFallback,
                    ..
                } => self.seen.fallbacks += 1,
                DelayEvent::Output {
                    to: OutputState::CatchingUp,
                    ..
                } => self.seen.catch_ups += 1,
                _ => {}
            }
        }
        // A finishing stop ends on its own: the model follows.
        if rig.events.contains(&DelayEvent::Stopped) {
            self.model.end();
        }
        rig.events.clear();
    }
}

fn session(seed: u64) -> Seen {
    let mut session = Session::new(seed);
    for action in 0..250 {
        session.act();
        let longest = if session.rng.chance(10) { 3_000 } else { 200 };
        for _ in 0..=session.rng.below(longest) {
            session.tick(action);
        }
    }
    session.seen
}

#[test]
fn no_packet_newer_than_the_protection_allows_ever_leaves() {
    let mut total = Seen::default();
    for seed in 0..24 {
        let seen = session(seed);
        total.protected += seen.protected;
        total.replayed += seen.replayed;
        total.skips += seen.skips;
        total.splices += seen.splices;
        total.fallbacks += seen.fallbacks;
        total.catch_ups += seen.catch_ups;
    }
    // Every kind of protected output happened, many times.
    assert!(total.protected > 10_000, "{total:?}");
    assert!(total.replayed > 1_000, "{total:?}");
    assert!(total.skips > 20, "{total:?}");
    assert!(total.splices > 100, "{total:?}");
    assert!(total.fallbacks > 20, "{total:?}");
    assert!(total.catch_ups > 20, "{total:?}");
}
