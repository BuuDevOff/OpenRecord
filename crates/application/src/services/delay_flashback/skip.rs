//! Smart Skip: catch up by jumping over spans the user marked (TASK.md
//! 17.7c, `docs/architecture/instant-delay.md` § 6.3).
//!
//! When the delay is lowered, the output is further behind capture than
//! the new target. Rather than an Instant Skip over whatever lies at
//! `now - target`, or trimming GOP ends, Smart Skip removes that excess
//! from spans the user marked as a menu, matchmaking, a loading screen or
//! "be right back" ([`super::spans::SkipMarks`]). Marks are the user's;
//! nothing analyses the picture or the sound, so nothing heavy runs, in
//! any profile.
//!
//! A jump leaves at a stored keyframe and resumes at a later stored
//! keyframe of the same epoch ([`SkipJump`]):
//!
//! - it leaves at the first keyframe at or after the mark's start from
//!   which it can go on, and resumes at a keyframe at or before the
//!   mark's end, so the content jumped over lies wholly inside the
//!   mark: nothing unmarked is lost;
//! - it removes at most the excess (`lag - target`), rounding the resume
//!   point toward older content, so the lag after it is never below the
//!   target and the leak guard, at the target, lets every packet out;
//! - every keyframe from the cursor to the resume point is of the
//!   connection's epoch: a jump never crosses new sequence headers.
//!
//! [`next_jump`] gives the jump the cursor reaches first; [`plan`] the
//! whole sequence, for the time left the UI shows. Pure: no clock, no
//! I/O.

use std::time::Duration;

use openrecord_domain::stream::delay::StreamDelay;

use crate::services::delay_controller::Keyframe;

use super::spans::{CaptureSpan, MarkKind, MarkedSpan};

/// The kinds of marked span Smart Skip jumps over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SkipKinds(u8);

impl SkipKinds {
    /// Every kind.
    pub const ALL: Self = Self(0b1111);
    /// None: Smart Skip is off.
    pub const NONE: Self = Self(0);

    const fn bit(kind: MarkKind) -> u8 {
        match kind {
            MarkKind::Menu => 1,
            MarkKind::Matchmaking => 1 << 1,
            MarkKind::Loading => 1 << 2,
            MarkKind::Brb => 1 << 3,
        }
    }

    /// These kinds, with `kind` on or off.
    #[must_use]
    pub const fn with(self, kind: MarkKind, on: bool) -> Self {
        if on {
            Self(self.0 | Self::bit(kind))
        } else {
            Self(self.0 & !Self::bit(kind))
        }
    }

    /// Whether marks of `kind` are skipped.
    #[must_use]
    pub const fn has(self, kind: MarkKind) -> bool {
        self.0 & Self::bit(kind) != 0
    }
}

impl Default for SkipKinds {
    fn default() -> Self {
        Self::ALL
    }
}

/// What [`next_jump`] reads.
#[derive(Debug, Clone, Copy)]
pub struct SkipQuery<'a, E> {
    /// The epoch whose sequence headers the connection sent.
    pub epoch: E,
    /// The keyframe index of the store, oldest first.
    pub keyframes: &'a [Keyframe<E>],
    /// The position the cursor reads next: a jump leaves at a keyframe at
    /// or after it.
    pub next_position: u64,
    /// How far behind capture the output is, in nanoseconds.
    pub lag_ns: i64,
    /// The delay to catch up to.
    pub target: StreamDelay,
    /// The marks.
    pub marks: &'a [MarkedSpan],
    /// The kinds skipped.
    pub kinds: SkipKinds,
}

/// One jump of Smart Skip: play up to `leave`, then go on at `resume`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkipJump<E> {
    /// The keyframe not played: the cursor jumps when it reaches it.
    pub leave: Keyframe<E>,
    /// The keyframe played next.
    pub resume: Keyframe<E>,
    /// The kind of the mark jumped over.
    pub kind: MarkKind,
}

impl<E> SkipJump<E> {
    /// The delay it removes, in nanoseconds: the capture time jumped over.
    #[must_use]
    pub fn removed_ns(&self) -> i64 {
        self.resume.capture_ns.saturating_sub(self.leave.capture_ns)
    }
}

/// Every jump Smart Skip would make now, in the order the cursor reaches
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipPlan<E> {
    /// The jumps.
    pub jumps: Vec<SkipJump<E>>,
    /// The delay they remove together.
    pub removed: Duration,
    /// The lag still above the target after them: what an Instant Skip
    /// or a GOP-tail catch-up still has to remove.
    pub left: Duration,
}

fn target_ns(target: StreamDelay) -> i64 {
    i64::from(target.seconds()) * 1_000_000_000
}

fn duration_of(ns: i64) -> Duration {
    Duration::from_nanos(u64::try_from(ns).unwrap_or(0))
}

/// The jump the cursor reaches first, or `None` when the lag is at the
/// target or no marked span gives one; see the module documentation. At
/// the same leaving point, the jump that removes more wins.
#[must_use]
pub fn next_jump<E: Copy + Eq>(query: &SkipQuery<'_, E>) -> Option<SkipJump<E>> {
    let excess = query.lag_ns.checked_sub(target_ns(query.target))?;
    if excess <= 0 {
        return None;
    }
    // The keyframes ahead of the cursor, up to the first of another epoch.
    let ahead: Vec<Keyframe<E>> = query
        .keyframes
        .iter()
        .copied()
        .skip_while(|key| key.position < query.next_position)
        .take_while(|key| key.epoch == query.epoch)
        .collect();
    let mut best: Option<SkipJump<E>> = None;
    for mark in query.marks {
        if !query.kinds.has(mark.kind) {
            continue;
        }
        let Some((leave, resume)) = jump_in(&ahead, mark.span, excess) else {
            continue;
        };
        let jump = SkipJump {
            leave,
            resume,
            kind: mark.kind,
        };
        let better = best.is_none_or(|best| {
            jump.leave.position < best.leave.position
                || (jump.leave.position == best.leave.position
                    && jump.removed_ns() > best.removed_ns())
        });
        if better {
            best = Some(jump);
        }
    }
    best
}

/// The first keyframe inside `span` from which a later keyframe, still
/// inside it and at most `excess` later, can be reached: where the jump
/// leaves and the latest such keyframe, where it resumes.
fn jump_in<E: Copy>(
    ahead: &[Keyframe<E>],
    span: CaptureSpan,
    excess: i64,
) -> Option<(Keyframe<E>, Keyframe<E>)> {
    for (at, &leave) in ahead.iter().enumerate() {
        if leave.capture_ns < span.from_ns() {
            continue;
        }
        if leave.capture_ns >= span.to_ns() {
            return None;
        }
        let bound = span.to_ns().min(leave.capture_ns.saturating_add(excess));
        let resume = ahead[at + 1..]
            .iter()
            .copied()
            .take_while(|key| key.capture_ns <= bound)
            .filter(|key| key.capture_ns > leave.capture_ns)
            .last();
        if let Some(resume) = resume {
            return Some((leave, resume));
        }
    }
    None
}

/// Every jump Smart Skip would make from the cursor's position, each one
/// with the lag the ones before it leave.
#[must_use]
pub fn plan<E: Copy + Eq>(query: &SkipQuery<'_, E>) -> SkipPlan<E> {
    let mut step = *query;
    let mut jumps = Vec::new();
    while let Some(jump) = next_jump(&step) {
        step.lag_ns -= jump.removed_ns();
        step.next_position = jump.resume.position;
        jumps.push(jump);
    }
    let removed = query.lag_ns.saturating_sub(step.lag_ns);
    SkipPlan {
        jumps,
        removed: duration_of(removed),
        left: duration_of(step.lag_ns.saturating_sub(target_ns(query.target))),
    }
}
