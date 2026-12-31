//! The limit on how often a rule runs.

use std::collections::VecDeque;
use std::time::Duration;

/// The most runs of one rule in [`RUNS_WINDOW`]. Two rules that undo each
/// other pass it in a moment; a rule that follows the user does not. A
/// design choice, not a measured figure.
pub const MOST_RUNS: usize = 20;

/// The time [`MOST_RUNS`] are counted in.
pub const RUNS_WINDOW: Duration = Duration::from_secs(10);

/// Counts the last runs of a rule.
#[derive(Debug, Clone, Default)]
pub struct RateGuard {
    runs: VecDeque<Duration>,
}

impl RateGuard {
    /// Count a run at `now`. Returns whether the rule may run: `false` once
    /// it ran [`MOST_RUNS`] times in the last [`RUNS_WINDOW`].
    pub fn allows(&mut self, now: Duration) -> bool {
        while self
            .runs
            .front()
            .is_some_and(|run| now.saturating_sub(*run) >= RUNS_WINDOW)
        {
            self.runs.pop_front();
        }
        if self.runs.len() >= MOST_RUNS {
            return false;
        }
        self.runs.push_back(now);
        true
    }
}
