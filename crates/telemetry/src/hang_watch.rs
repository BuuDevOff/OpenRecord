//! A watch on the thread of the interface (ADR-0470).
//!
//! The interface [beats](Pulse::beat) from a timer of its own thread: one
//! atomic add. A thread here looks once a second whether the count moved.
//! When it did not for one of the [`HANG_LENGTHS`], it logs an error,
//! which the reports carry (ADR-0417), once a run for each length. It
//! ends nothing and touches nothing.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::services::breadcrumbs;
use tracing::error;

/// How long the interface does not answer before it is told of.
pub const HANG_LENGTHS: [Duration; 2] = [Duration::from_secs(10), Duration::from_secs(60)];

/// How often the watch looks.
pub const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A look that comes this long after the one before was itself held up:
/// the computer slept, or the whole process was stopped. Nothing is told
/// of the interface then.
pub const LATE_LOOK: Duration = Duration::from_secs(5);

/// The target of the error, so that the report names the interface.
pub const HANG_TARGET: &str = "openrecord_ui::hang";

/// The sign of life of the interface.
#[derive(Debug, Default)]
pub struct Pulse {
    beats: AtomicU64,
    resting: AtomicBool,
}

impl Pulse {
    /// The interface answers: call it from its thread, at most once a
    /// frame.
    pub fn beat(&self) {
        self.beats.fetch_add(1, Ordering::Relaxed);
    }

    /// The interface is not expected to answer from now on (`true`: the
    /// window closed), or is again.
    pub fn rest(&self, resting: bool) {
        self.resting.store(resting, Ordering::Relaxed);
    }
}

/// What the watch remembers between two looks.
#[derive(Debug, Default)]
pub struct HangWatch {
    seen: u64,
    /// When the count last moved.
    moved: Duration,
    looked: Duration,
    told: [bool; HANG_LENGTHS.len()],
}

impl HangWatch {
    /// Look at `pulse` at `now`, a time that only goes forward. Returns
    /// the length to tell of, when the interface did not answer for it
    /// and this run did not tell of that length yet.
    pub fn look(&mut self, pulse: &Pulse, now: Duration) -> Option<Duration> {
        let beats = pulse.beats.load(Ordering::Relaxed);
        let late = now.saturating_sub(self.looked) >= LATE_LOOK;
        self.looked = now;
        // No beat yet: the window is not open.
        if beats == 0 || beats != self.seen || late || pulse.resting.load(Ordering::Relaxed) {
            self.seen = beats;
            self.moved = now;
            return None;
        }
        let silent = now.saturating_sub(self.moved);
        let due =
            (0..HANG_LENGTHS.len()).find(|at| silent >= HANG_LENGTHS[*at] && !self.told[*at])?;
        self.told[due] = true;
        Some(HANG_LENGTHS[due])
    }
}

/// Watch `pulse` on a thread of its own until the process ends, and call
/// `each_look` after each look, for what else is done once a second.
/// Returns whether the thread started.
pub fn start(pulse: Arc<Pulse>, mut each_look: impl FnMut() + Send + 'static) -> bool {
    std::thread::Builder::new()
        .name("hang watch".into())
        .spawn(move || {
            let began = Instant::now();
            let mut watch = HangWatch::default();
            loop {
                std::thread::sleep(LOOK_EVERY);
                if let Some(length) = watch.look(&pulse, began.elapsed()) {
                    tell(length);
                }
                each_look();
            }
        })
        .is_ok()
}

/// Log that the interface did not answer for `length`, with what the
/// program was doing: fixed words and a number.
pub fn tell(length: Duration) {
    error!(
        target: HANG_TARGET,
        step_began_s = breadcrumbs::seconds_since(),
        "the interface did not answer for {} s: {}",
        length.as_secs(),
        breadcrumbs::last()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn an_interface_that_stops_is_told_of_once_for_each_length() {
        let pulse = Pulse::default();
        let mut watch = HangWatch::default();
        // Before the window: nothing beats, nothing is told.
        for second in 1..=100 {
            assert_eq!(watch.look(&pulse, at(second)), None);
        }
        let mut told = Vec::new();
        for second in 101..=300 {
            // It answers until 120 s, then not until 200 s, then again
            // until 210 s, then never.
            if second <= 120 || (200..=210).contains(&second) {
                pulse.beat();
            }
            if let Some(length) = watch.look(&pulse, at(second)) {
                told.push((second, length.as_secs()));
            }
        }
        // The second hang is as long: each length was told of already.
        assert_eq!(told, [(130, 10), (180, 60)]);
    }

    #[test]
    fn a_look_that_comes_late_or_a_closed_window_tells_nothing() {
        let pulse = Pulse::default();
        let mut watch = HangWatch::default();
        pulse.beat();
        assert_eq!(watch.look(&pulse, at(1)), None);
        // The computer slept for an hour: the watch did not look either.
        assert_eq!(watch.look(&pulse, at(3_601)), None);
        for second in 3_602..3_611 {
            assert_eq!(watch.look(&pulse, at(second)), None);
        }
        assert_eq!(watch.look(&pulse, at(3_611)), Some(at(10)));
        // The window closed: the exit may take its time.
        let closed = Pulse::default();
        let mut watch = HangWatch::default();
        closed.beat();
        closed.rest(true);
        for second in 1..200 {
            assert_eq!(watch.look(&closed, at(second)), None);
        }
        closed.rest(false);
        assert_eq!(watch.look(&closed, at(200)), None);
        assert_eq!(watch.look(&closed, at(204)), None);
        assert_eq!(watch.look(&closed, at(208)), None);
        assert_eq!(watch.look(&closed, at(210)), Some(at(10)));
    }
}
