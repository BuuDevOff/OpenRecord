//! When the exposure tracker's thread checks its regions again. Pure: the
//! thread tells it what happened and when, and waits as long as it says.
//!
//! - A change while every region is drawn (an answer that can only turn
//!   to "hidden") is checked at most once every [`MIN_GAP`]: a burst of
//!   window moves costs one check a frame.
//! - A change while some region is not drawn is checked at once, so that
//!   a preview becoming visible again is never delayed.
//! - While some region is not drawn, it is checked again every
//!   [`RECHECK`] even without a change, in case an event was missed.

use std::time::{Duration, Instant};

/// The shortest time between two checks while every region is drawn.
pub const MIN_GAP: Duration = Duration::from_millis(16);
/// The time between two checks without a change while some region is not
/// drawn.
pub const RECHECK: Duration = Duration::from_secs(2);

/// What the thread does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Check every region now.
    Check,
    /// Wait for a message, at most this long.
    Wait(Duration),
    /// Wait for a message, however long it takes.
    Sleep,
}

/// The thread's checking schedule.
#[derive(Debug, Clone, Copy, Default)]
pub struct Schedule {
    /// When the last check was made.
    last: Option<Instant>,
    /// Something may have changed an answer since then.
    dirty: bool,
}

impl Schedule {
    /// Something happened that may change an answer: a window moved, a
    /// region changed, the session or the display changed.
    pub fn changed(&mut self) {
        self.dirty = true;
    }

    /// A check was made at `now`.
    pub fn checked(&mut self, now: Instant) {
        self.last = Some(now);
        self.dirty = false;
    }

    /// What to do at `now`, when `all_drawn` says whether every region's
    /// newest answer lets it be drawn.
    pub fn next(&self, now: Instant, all_drawn: bool) -> Step {
        let Some(last) = self.last else {
            return Step::Check;
        };
        let since = now.saturating_duration_since(last);
        match (self.dirty, all_drawn) {
            (true, false) => Step::Check,
            (true, true) if since >= MIN_GAP => Step::Check,
            (true, true) => Step::Wait(MIN_GAP.saturating_sub(since)),
            (false, false) if since >= RECHECK => Step::Check,
            (false, false) => Step::Wait(RECHECK.saturating_sub(since)),
            (false, true) => Step::Sleep,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_check_is_made_at_once() {
        let schedule = Schedule::default();
        assert_eq!(schedule.next(Instant::now(), true), Step::Check);
        assert_eq!(schedule.next(Instant::now(), false), Step::Check);
    }

    #[test]
    fn with_nothing_changed_and_everything_drawn_the_thread_sleeps() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start);
        assert_eq!(
            schedule.next(start + Duration::from_secs(60), true),
            Step::Sleep
        );
    }

    #[test]
    fn changes_while_drawn_are_checked_at_most_once_a_frame() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start);
        schedule.changed();
        let soon = start + Duration::from_millis(5);
        assert_eq!(
            schedule.next(soon, true),
            Step::Wait(Duration::from_millis(11))
        );
        // More changes do not push the check back.
        schedule.changed();
        assert_eq!(
            schedule.next(start + Duration::from_millis(10), true),
            Step::Wait(Duration::from_millis(6))
        );
        assert_eq!(schedule.next(start + MIN_GAP, true), Step::Check);
    }

    #[test]
    fn a_change_long_after_the_last_check_is_checked_at_once() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start);
        schedule.changed();
        assert_eq!(
            schedule.next(start + Duration::from_secs(1), true),
            Step::Check
        );
    }

    #[test]
    fn changes_while_hidden_are_checked_without_waiting() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start);
        schedule.changed();
        assert_eq!(
            schedule.next(start + Duration::from_millis(1), false),
            Step::Check
        );
        assert_eq!(schedule.next(start, false), Step::Check);
    }

    #[test]
    fn a_hidden_region_is_checked_again_every_two_seconds() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start);
        assert_eq!(
            schedule.next(start + Duration::from_millis(500), false),
            Step::Wait(Duration::from_millis(1500))
        );
        assert_eq!(schedule.next(start + RECHECK, false), Step::Check);
        schedule.checked(start + RECHECK);
        assert_eq!(schedule.next(start + RECHECK, false), Step::Wait(RECHECK));
    }

    #[test]
    fn a_check_clears_the_change() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.changed();
        assert_eq!(schedule.next(start, true), Step::Check);
        schedule.checked(start);
        assert_eq!(schedule.next(start + MIN_GAP * 2, true), Step::Sleep);
    }

    #[test]
    fn a_clock_going_backwards_does_not_panic() {
        let start = Instant::now();
        let mut schedule = Schedule::default();
        schedule.checked(start + Duration::from_secs(1));
        schedule.changed();
        assert_eq!(schedule.next(start, true), Step::Wait(MIN_GAP));
        assert_eq!(schedule.next(start, false), Step::Check);
    }
}
