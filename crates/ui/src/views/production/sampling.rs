//! When the resource figures are sampled, and the recorder's status read
//! (ADR-0027): about once a second while the Production tab is on screen
//! in a window that is not minimised, and not wholly covered or otherwise
//! out of sight as far as the exposure tracker can tell (ADR-0034). Once
//! the tab is hidden, at most one more sample is taken before sampling
//! stops (see below).
//!
//! The view cannot ask the shell which tab is shown, so it infers it from
//! GPUI's redraw behaviour (GPUI 0.3.0, read in source): a view drawn in
//! the last frame re-renders whenever a redraw is requested, and a view
//! that was not drawn does not. Every redraw request therefore goes
//! through [`SamplerGate::redraw_requested`], and every render through
//! [`SamplerGate::rendered`]. A request that no render answers before two
//! sampling ticks means the view is off screen, and sampling stops. The
//! next render starts it again.
//!
//! [`SamplerGate`] is the pure decision logic; the view runs the loop.

use std::time::Duration;

/// Time between two samples.
pub const SAMPLE_PERIOD: Duration = Duration::from_secs(1);

/// What the sampling loop does at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Take a sample, then wait for the next tick.
    Sample,
    /// Stop: the view is off screen or the window is not visible.
    Stop,
}

/// Decides when the resource sampler runs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SamplerGate {
    /// Whether the sampling loop is running.
    running: bool,
    /// A redraw was requested and no render has happened since.
    awaiting_render: bool,
    /// A tick already saw `awaiting_render` set. One tick may fall between
    /// a request and the frame that answers it; two cannot.
    unanswered: bool,
}

impl SamplerGate {
    /// The view rendered in a window whose visibility is `window_visible`.
    /// Returns `true` when sampling was not running and must start now,
    /// which is also when the view has just become active.
    pub fn rendered(&mut self, window_visible: bool) -> bool {
        self.awaiting_render = false;
        self.unanswered = false;
        if self.running || !window_visible {
            return false;
        }
        self.running = true;
        true
    }

    /// The view asked for a redraw. Ignored while sampling is stopped.
    pub fn redraw_requested(&mut self) {
        if self.running {
            self.awaiting_render = true;
        }
    }

    /// A sampling tick in a window whose visibility is `window_visible`.
    pub fn tick(&mut self, window_visible: bool) -> Tick {
        if !self.running || !window_visible || (self.awaiting_render && self.unanswered) {
            *self = Self::default();
            return Tick::Stop;
        }
        if self.awaiting_render {
            self.unanswered = true;
        }
        Tick::Sample
    }

    /// Whether the sampling loop is running: the view is on screen as far
    /// as it can tell.
    pub fn is_running(self) -> bool {
        self.running
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_render_starts_sampling_once() {
        let mut gate = SamplerGate::default();
        assert!(!gate.is_running());
        assert!(gate.rendered(true));
        assert!(gate.is_running());
        assert!(!gate.rendered(true), "a running sampler is not restarted");
        assert_eq!(gate.tick(true), Tick::Sample);
        assert_eq!(gate.tick(true), Tick::Sample);
    }

    #[test]
    fn an_invisible_window_neither_starts_nor_keeps_sampling() {
        let mut gate = SamplerGate::default();
        assert!(!gate.rendered(false));
        assert!(!gate.is_running());
        assert!(gate.rendered(true));
        assert_eq!(gate.tick(false), Tick::Stop);
        assert!(!gate.is_running());
    }

    #[test]
    fn an_answered_redraw_keeps_sampling() {
        let mut gate = SamplerGate::default();
        gate.rendered(true);
        for _ in 0..5 {
            gate.redraw_requested();
            assert!(!gate.rendered(true));
            assert_eq!(gate.tick(true), Tick::Sample);
        }
    }

    #[test]
    fn a_redraw_answered_between_two_ticks_keeps_sampling() {
        // The request lands just before a tick and its frame just after.
        let mut gate = SamplerGate::default();
        gate.rendered(true);
        gate.redraw_requested();
        assert_eq!(gate.tick(true), Tick::Sample);
        gate.rendered(true);
        assert_eq!(gate.tick(true), Tick::Sample);
        assert_eq!(gate.tick(true), Tick::Sample);
    }

    #[test]
    fn an_unanswered_redraw_stops_sampling_within_two_ticks() {
        let mut gate = SamplerGate::default();
        gate.rendered(true);
        gate.redraw_requested();
        assert_eq!(gate.tick(true), Tick::Sample);
        assert_eq!(gate.tick(true), Tick::Stop);
        assert!(!gate.is_running());
        // Requests while stopped are ignored, and a stopped loop stays so.
        gate.redraw_requested();
        assert_eq!(gate.tick(true), Tick::Stop);
    }

    #[test]
    fn a_render_after_a_stop_restarts_and_reports_activation() {
        let mut gate = SamplerGate::default();
        gate.rendered(true);
        assert_eq!(gate.tick(false), Tick::Stop);
        assert!(gate.rendered(true), "the view became active again");
        assert!(gate.is_running());
        assert_eq!(gate.tick(true), Tick::Sample);
    }
}
