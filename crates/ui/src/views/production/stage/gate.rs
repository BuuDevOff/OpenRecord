//! When the program preview runs: from the first render of the stage in a
//! visible window, until the window is hidden or the stage leaves the
//! screen.
//!
//! "Visible" is `Exposed::shows` over the PC canvas (ADR-0034): the window
//! is shown and not minimised, and other windows do not cover all of the
//! canvas. A change of it redraws the stage, so a render starts the
//! preview again once the canvas can be seen, and the next poll stops it
//! once it cannot.
//!
//! As for the resource sampler (see `super::super::sampling`), the stage
//! learns that it left the screen from a redraw request that no render
//! answers. The preview polls far more often than the sampler, and a slow
//! frame must not stop and reopen its captures, so the request is given
//! [`HIDDEN_AFTER`] to be answered rather than two polls.

use std::time::{Duration, Instant};

use super::super::sampling::Tick;

/// Longest time between two polls of the preview. Each new frame wakes the
/// stage sooner, so this is no limit on how many a second it shows.
pub const POLL_PERIOD: Duration = Duration::from_millis(33);
/// How long a redraw request may go unanswered before the stage counts as
/// hidden.
pub const HIDDEN_AFTER: Duration = Duration::from_millis(500);

/// Decides when the preview runs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ShowGate {
    /// Whether the polling loop is running.
    running: bool,
    /// When the oldest redraw request that no render answered was made.
    unanswered_since: Option<Instant>,
}

impl ShowGate {
    /// The stage rendered in a window whose visibility is
    /// `window_visible`. Returns `true` when polling was not running and
    /// must start now.
    pub fn rendered(&mut self, window_visible: bool) -> bool {
        self.unanswered_since = None;
        if self.running || !window_visible {
            return false;
        }
        self.running = true;
        true
    }

    /// A redraw was requested at `now`. Ignored while polling is stopped.
    pub fn redraw_requested(&mut self, now: Instant) {
        if self.running && self.unanswered_since.is_none() {
            self.unanswered_since = Some(now);
        }
    }

    /// A poll at `now` in a window whose visibility is `window_visible`.
    pub fn tick(&mut self, now: Instant, window_visible: bool) -> Tick {
        let hidden = self
            .unanswered_since
            .is_some_and(|since| now.saturating_duration_since(since) >= HIDDEN_AFTER);
        if !self.running || !window_visible || hidden {
            *self = Self::default();
            return Tick::Stop;
        }
        Tick::Sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_visible_render_starts_polling_once() {
        let mut gate = ShowGate::default();
        assert!(!gate.rendered(false));
        assert!(gate.rendered(true));
        assert!(!gate.rendered(true));
        assert_eq!(gate.tick(Instant::now(), true), Tick::Sample);
    }

    #[test]
    fn a_slow_answer_keeps_polling() {
        let start = Instant::now();
        let mut gate = ShowGate::default();
        gate.rendered(true);
        gate.redraw_requested(start);
        for step in 1..10 {
            let now = start + POLL_PERIOD * step;
            assert_eq!(gate.tick(now, true), Tick::Sample);
        }
        gate.rendered(true);
        assert_eq!(gate.tick(start + HIDDEN_AFTER * 3, true), Tick::Sample);
    }

    #[test]
    fn later_requests_do_not_push_the_deadline_back() {
        let start = Instant::now();
        let mut gate = ShowGate::default();
        gate.rendered(true);
        gate.redraw_requested(start);
        gate.redraw_requested(start + HIDDEN_AFTER / 2);
        assert_eq!(gate.tick(start + HIDDEN_AFTER, true), Tick::Stop);
    }

    #[test]
    fn an_unanswered_request_or_a_hidden_window_stops_polling() {
        let start = Instant::now();
        let mut gate = ShowGate::default();
        gate.rendered(true);
        gate.redraw_requested(start);
        assert_eq!(gate.tick(start + HIDDEN_AFTER, true), Tick::Stop);
        // Stopped: requests are ignored until a render starts it again.
        gate.redraw_requested(start);
        assert_eq!(gate.tick(start, true), Tick::Stop);
        assert!(gate.rendered(true));
        assert_eq!(gate.tick(start, false), Tick::Stop);
    }
}
