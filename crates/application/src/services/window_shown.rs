//! What the window does not need waits until the window has drawn
//! (ADR-0480).
//!
//! A start is felt until the window is there. Work that only serves later
//! (listing the encoders a stream may use, for one) and that takes the
//! processor, the disk or the graphics driver at that moment makes the
//! window late for nothing: its thread [waits](Latch::wait) on
//! [`WINDOW`] first, which the interface [opens](Latch::open) once its
//! first picture is drawn. A wait always ends: a window that never draws
//! (a start hidden in the notification area, a test without one) holds
//! nothing back longer than the time the waiter gives.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Closed until it is opened once; then open for good.
#[derive(Debug, Default)]
pub struct Latch {
    open: Mutex<bool>,
    opened: Condvar,
}

/// Opened when the main window has drawn its first picture.
pub static WINDOW: Latch = Latch::new();

impl Latch {
    /// A closed latch.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            open: Mutex::new(false),
            opened: Condvar::new(),
        }
    }

    /// Open it, and wake everyone who waits. Opening twice is opening once.
    pub fn open(&self) {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.opened.notify_all();
    }

    /// Whether it is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait until it is open, for `most` at the longest; whether it is
    /// open. Returns at once when it is.
    pub fn wait(&self, most: Duration) -> bool {
        let until = Instant::now() + most;
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        while !*open {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            open = self
                .opened
                .wait_timeout(open, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_wait_ends_when_the_latch_opens() {
        let latch = Arc::new(Latch::new());
        let waiter = {
            let latch = Arc::clone(&latch);
            std::thread::spawn(move || {
                let began = Instant::now();
                (latch.wait(Duration::from_secs(30)), began.elapsed())
            })
        };
        std::thread::sleep(Duration::from_millis(30));
        assert!(!latch.is_open());
        latch.open();
        let (open, took) = waiter.join().unwrap();
        assert!(open);
        assert!(took < Duration::from_secs(10), "took {took:?}");
    }

    #[test]
    fn a_wait_on_a_latch_that_never_opens_ends_at_its_time() {
        let latch = Latch::new();
        let began = Instant::now();
        assert!(!latch.wait(Duration::from_millis(40)));
        assert!(began.elapsed() >= Duration::from_millis(40));
    }

    #[test]
    fn an_open_latch_holds_nobody() {
        let latch = Latch::new();
        latch.open();
        latch.open();
        let began = Instant::now();
        assert!(latch.wait(Duration::from_secs(30)));
        assert!(began.elapsed() < Duration::from_secs(5));
    }
}
