//! Cooperative cancellation for pipeline threads (ADR-0007).
//!
//! A [`Canceller`] owns the only sender of a zero-capacity channel and
//! never sends on it. Cancelling drops the sender, which disconnects the
//! channel: every [`CancellationToken`] then observes the cancellation,
//! either by polling [`CancellationToken::is_cancelled`] or by waiting on
//! [`CancellationToken::receiver`] inside `crossbeam_channel::select!`
//! next to the thread's other channels, so a blocked thread wakes up.

use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};

/// Owner side of a cancellation pair. Cancelling consumes it; dropping
/// it cancels as well, so a forgotten canceller never leaves a thread
/// running forever.
#[derive(Debug)]
pub struct Canceller {
    _guard: Sender<()>,
}

impl Canceller {
    /// Cancel every token of the pair.
    pub fn cancel(self) {
        drop(self);
    }
}

/// Observer side of a cancellation pair. Cheap to clone.
#[derive(Debug, Clone)]
pub struct CancellationToken {
    receiver: Receiver<()>,
}

impl CancellationToken {
    /// Whether the pair has been cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self.receiver.try_recv(), Err(TryRecvError::Disconnected))
    }

    /// Channel that becomes ready (disconnected) on cancellation, for use
    /// in `crossbeam_channel::select!`.
    #[must_use]
    pub fn receiver(&self) -> &Receiver<()> {
        &self.receiver
    }

    /// Block until this pair or the one of `other` is cancelled.
    pub fn wait_either(&self, other: &Self) {
        crossbeam_channel::select! {
            recv(self.receiver) -> _ => {}
            recv(other.receiver) -> _ => {}
        }
    }
}

/// Create a linked [`Canceller`] and [`CancellationToken`].
#[must_use]
pub fn cancellation_pair() -> (Canceller, CancellationToken) {
    let (sender, receiver) = bounded(0);
    (Canceller { _guard: sender }, CancellationToken { receiver })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn tokens_observe_cancel_and_drop() {
        let (canceller, token) = cancellation_pair();
        let clone = token.clone();
        assert!(!token.is_cancelled());
        canceller.cancel();
        assert!(token.is_cancelled());
        assert!(clone.is_cancelled());

        let (dropped, token) = cancellation_pair();
        drop(dropped);
        assert!(token.is_cancelled());
    }

    #[test]
    fn a_wait_on_two_pairs_ends_with_either() {
        let (first, waits) = cancellation_pair();
        let (second, other) = cancellation_pair();
        let (one, also) = (waits.clone(), other.clone());
        let waiter = std::thread::spawn(move || one.wait_either(&also));
        second.cancel();
        waiter.join().unwrap();
        assert!(!waits.is_cancelled());
        // Cancelled already: it returns at once, whichever asks.
        waits.wait_either(&other);
        other.wait_either(&waits);
        drop(first);
    }

    #[test]
    fn a_thread_blocked_in_select_wakes_up_on_cancel() {
        let (canceller, token) = cancellation_pair();
        let (_never_tx, never_rx) = bounded::<()>(0);
        let waiter = std::thread::spawn(move || {
            crossbeam_channel::select! {
                recv(never_rx) -> _ => "data",
                recv(token.receiver()) -> _ => "cancelled",
            }
        });
        std::thread::sleep(Duration::from_millis(20));
        canceller.cancel();
        assert_eq!(waiter.join().unwrap(), "cancelled");
    }
}
