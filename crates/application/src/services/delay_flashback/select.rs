//! Smart Flashback: which stored content plays as filler (TASK.md 17.7a,
//! `docs/architecture/instant-delay.md` § 6.1 and § 8.2).
//!
//! A flashback is a run of whole GOPs of the store, from one keyframe to
//! a later one, replayed as filler while the delay builds or while the
//! delayed data cannot be used. [`choose`] picks it from the keyframe
//! index:
//!
//! - **Compatible.** Both keyframes of every GOP are of the connection's
//!   epoch, so no new sequence headers are needed, and no gap the store
//!   recorded lies inside.
//! - **Allowed.** Every GOP ends at or before the [`Horizon`]: before the
//!   delayed content not yet played, and either before the protection
//!   boundary or at least the delay old, as the leak guard asks. Nothing
//!   newer than the protection allows is ever chosen.
//! - **Not excluded.** No GOP shares a capture time with a span the user
//!   excluded ([`super::spans::Exclusions`]).
//! - **Already broadcast only** (an option, on by default). Every GOP lies
//!   in one span the destination sent without a break
//!   ([`super::ledger::BroadcastLedger`]): content an Instant Skip jumped
//!   over, or a catch-up trimmed, is never shown.
//! - **Repetition limit.** No GOP plays as a flashback more than
//!   [`FlashbackRules::max_plays`] times ([`ReplayHistory`]).
//!
//! Among what qualifies, the least replayed content wins, then the
//! newest: the longest run (at most [`FlashbackRules::max_length`])
//! ending at the newest GOP that gives at least
//! [`FlashbackRules::min_length`].
//!
//! The REPLAY marker is drawn on the picture only when the profile allows
//! composition ([`ReplayMarker`]); the competitive path replays the
//! stored packets as they are.

use std::time::Duration;

use crate::services::delay_controller::Keyframe;
use crate::services::delay_protection::guard::ActiveProtection;
use crate::services::delay_timeline::splice::release_bound_ns;

use super::ledger::BroadcastLedger;
use super::spans::{CaptureSpan, Exclusions};

/// How flashbacks are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlashbackRules {
    /// A flashback shorter than this is not played.
    pub min_length: Duration,
    /// A flashback is at most this long.
    pub max_length: Duration,
    /// How many times one GOP may play as a flashback; 0 plays none.
    pub max_plays: u8,
    /// Only content the destination already broadcast, without a break.
    pub broadcast_only: bool,
    /// The profile allows composition: the REPLAY marker is drawn on the
    /// picture.
    pub compose_marker: bool,
}

impl FlashbackRules {
    /// Between 1 and 30 s, each GOP at most twice, already broadcast only,
    /// no composition (the competitive profile).
    pub const DEFAULT: Self = Self {
        min_length: Duration::from_secs(1),
        max_length: Duration::from_secs(30),
        max_plays: 2,
        broadcast_only: true,
        compose_marker: false,
    };
}

impl Default for FlashbackRules {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How viewers are told a flashback plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplayMarker {
    /// A REPLAY marker composed on the picture (profiles that allow
    /// composition and re-encoding).
    OnPicture,
    /// The stored packets play as they are; only the app's own status
    /// says it is a replay.
    NotDrawn,
}

/// Content captured at or after this time may not play as a flashback
/// now: the exclusive end of what the protection and the delayed cursor
/// allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Horizon(i64);

impl Horizon {
    /// The horizon at `now_ns` for a cursor whose delayed content not yet
    /// played starts at `hold_ns` (nothing at or after it was broadcast),
    /// under `protection` if one is active: content captured before its
    /// boundary, or at least its delay ago. `None` when `now - delay`
    /// leaves 64 bits: nothing may play.
    #[must_use]
    pub fn new(hold_ns: i64, protection: Option<ActiveProtection>, now_ns: i64) -> Option<Self> {
        let Some(protection) = protection else {
            return Some(Self(hold_ns));
        };
        let old_enough = release_bound_ns(now_ns, protection.delay())?.saturating_add(1);
        Some(Self(hold_ns.min(protection.boundary_ns().max(old_enough))))
    }

    /// The first capture time not allowed.
    #[must_use]
    pub const fn end_ns(self) -> i64 {
        self.0
    }
}

/// How many times each stored GOP played as a flashback, by the position
/// of its keyframe.
///
/// Bounded: when full, the oldest entry is dropped and every GOP at or
/// before its position counts as played to the limit, so a forgotten
/// count never lets a GOP play again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayHistory {
    plays: Vec<(u64, u8)>,
    exhausted_below: u64,
    capacity: usize,
}

impl ReplayHistory {
    /// Entries kept unless set otherwise: the store's keyframe index.
    pub const DEFAULT_CAPACITY: usize =
        crate::services::packet_store::StoreSettings::DEFAULT_MAX_KEYFRAMES;

    /// Nothing replayed; at most `capacity` entries (at least one).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            plays: Vec::new(),
            exhausted_below: 0,
            capacity: capacity.max(1),
        }
    }

    /// How many times the GOP of the keyframe at `position` played;
    /// `u8::MAX` for one whose count was dropped.
    #[must_use]
    pub fn plays(&self, position: u64) -> u8 {
        if position < self.exhausted_below {
            return u8::MAX;
        }
        match self.plays.binary_search_by_key(&position, |&(at, _)| at) {
            Ok(index) => self.plays[index].1,
            Err(_) => 0,
        }
    }

    /// `flashback` played: count each of its GOPs once more. `keyframes`
    /// is the index it was chosen from.
    pub fn played<E>(&mut self, flashback: &Flashback<E>, keyframes: &[Keyframe<E>]) {
        let from = flashback.start.position;
        let to = flashback.end.position;
        for key in keyframes {
            if key.position >= from && key.position < to {
                self.count(key.position);
            }
        }
    }

    /// Forget the GOPs before `position`: the store no longer holds them.
    pub fn forget_before(&mut self, position: u64) {
        self.plays.retain(|&(at, _)| at >= position);
    }

    fn count(&mut self, position: u64) {
        if position < self.exhausted_below {
            return;
        }
        match self.plays.binary_search_by_key(&position, |&(at, _)| at) {
            Ok(index) => {
                let plays = &mut self.plays[index].1;
                *plays = plays.saturating_add(1);
            }
            Err(index) => {
                self.plays.insert(index, (position, 1));
                if self.plays.len() > self.capacity {
                    let (oldest, _) = self.plays.remove(0);
                    self.exhausted_below = oldest.saturating_add(1);
                }
            }
        }
    }
}

impl Default for ReplayHistory {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
}

/// What [`choose`] reads.
#[derive(Debug, Clone, Copy)]
pub struct FlashbackQuery<'a, E> {
    /// The epoch whose sequence headers the connection sent.
    pub epoch: E,
    /// The keyframe index of the store, oldest first.
    pub keyframes: &'a [Keyframe<E>],
    /// The end of what may play now.
    pub horizon: Horizon,
    /// The capture times of the gaps the store recorded (packets the
    /// hand-off dropped): the GOP around each is not played.
    pub gaps: &'a [i64],
    /// The spans the user excluded.
    pub excluded: &'a Exclusions,
    /// What the destination broadcast.
    pub ledger: &'a BroadcastLedger,
    /// How often each GOP played as a flashback.
    pub history: &'a ReplayHistory,
}

/// A flashback chosen by [`choose`]: the stored content captured from
/// `start` up to (not including) `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flashback<E> {
    /// The keyframe it starts at.
    pub start: Keyframe<E>,
    /// The keyframe after its last GOP; it is not played.
    pub end: Keyframe<E>,
    /// How many GOPs it holds.
    pub gops: usize,
    /// How viewers are told it is a replay.
    pub marker: ReplayMarker,
}

impl<E> Flashback<E> {
    /// The capture times it plays.
    #[must_use]
    pub fn span(&self) -> CaptureSpan {
        CaptureSpan::new(self.start.capture_ns, self.end.capture_ns)
            .unwrap_or_else(|| CaptureSpan::open(self.start.capture_ns))
    }

    /// How long it plays.
    #[must_use]
    pub fn length(&self) -> Duration {
        Duration::from_nanos(u64::try_from(self.span().length_ns()).unwrap_or(0))
    }
}

fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

/// The flashback to play now, or `None` when nothing qualifies (the
/// slate fills in); see the module documentation.
#[must_use]
pub fn choose<E: Copy + Eq>(
    rules: &FlashbackRules,
    query: &FlashbackQuery<'_, E>,
) -> Option<Flashback<E>> {
    let keys = query.keyframes;
    if keys.len() < 2 || rules.max_plays == 0 {
        return None;
    }
    let min = nanos(rules.min_length).max(1);
    let max = nanos(rules.max_length);
    if max < min {
        return None;
    }
    let gop_span =
        |index: usize| CaptureSpan::new(keys[index].capture_ns, keys[index + 1].capture_ns);
    let usable = |index: usize| -> bool {
        let (start, end) = (keys[index], keys[index + 1]);
        let Some(span) = gop_span(index) else {
            return false;
        };
        start.epoch == query.epoch
            && end.epoch == query.epoch
            && end.capture_ns <= query.horizon.end_ns()
            && !query.gaps.iter().any(|&gap| span.holds(gap))
            && !query.excluded.overlaps(span)
            && (!rules.broadcast_only || query.ledger.covers(span))
    };
    let gops = keys.len() - 1;
    let plays: Vec<Option<u8>> = (0..gops)
        .map(|index| usable(index).then(|| query.history.plays(keys[index].position)))
        .collect();
    // The least replayed content first: a pass per play count.
    for limit in 0..rules.max_plays {
        let fits = |index: usize| plays[index].is_some_and(|played| played <= limit);
        for last in (0..gops).rev() {
            if !fits(last) {
                continue;
            }
            let end = keys[last + 1];
            let length = |first: usize| end.capture_ns.saturating_sub(keys[first].capture_ns);
            let mut first = last;
            if length(first) > max {
                continue;
            }
            while first > 0 && fits(first - 1) && length(first - 1) <= max {
                first -= 1;
            }
            if length(first) >= min {
                return Some(Flashback {
                    start: keys[first],
                    end,
                    gops: last + 1 - first,
                    marker: if rules.compose_marker {
                        ReplayMarker::OnPicture
                    } else {
                        ReplayMarker::NotDrawn
                    },
                });
            }
        }
    }
    None
}
