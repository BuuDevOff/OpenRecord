//! Building blocks shared by every capture backend (ADR-0006): start/stop
//! gating and the bounded drop-newest producer.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crossbeam_channel::{Sender, TrySendError};
use openrecord_application::ports::capture::CaptureError;

/// Outcome of a fixture pump call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PumpOutcome {
    /// The frame was accepted into the bounded queue.
    Accepted,
    /// The queue was full; the new frame was dropped at the producer.
    DroppedFull,
    /// The session has not been started yet.
    NotRunning,
    /// The session has been stopped, or every receiver is gone.
    Stopped,
}

/// Start / stop flags shared by a fixture session and its pump.
#[derive(Debug, Default)]
pub(crate) struct Lifecycle {
    running: AtomicBool,
    stopped: AtomicBool,
}

impl Lifecycle {
    /// Return the outcome a pump call must report when the session is
    /// not producing, or `None` when frames may flow.
    pub(crate) fn gate(&self) -> Option<PumpOutcome> {
        if self.stopped.load(Ordering::Acquire) {
            Some(PumpOutcome::Stopped)
        } else if self.running.load(Ordering::Acquire) {
            None
        } else {
            Some(PumpOutcome::NotRunning)
        }
    }

    /// Mark the session running. `Ok(true)` on the first transition.
    pub(crate) fn start(&self) -> Result<bool, CaptureError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(CaptureError::SourceClosed);
        }
        Ok(!self.running.swap(true, Ordering::AcqRel))
    }

    /// Mark the session stopped. `true` on the first transition.
    pub(crate) fn stop(&self) -> bool {
        let first = !self.stopped.swap(true, Ordering::AcqRel);
        self.running.store(false, Ordering::Release);
        first
    }
}

/// Bounded producer implementing the ADR-0006 policy: when the queue is
/// full the *new* frame is dropped, and the number of drops is carried
/// forward to the next accepted frame. [`close`](Self::close) releases the
/// sender, so the receiver disconnects once it has drained the queue, no
/// matter who still holds the producer.
#[derive(Debug)]
pub(crate) struct DropNewestProducer<T> {
    sender: Mutex<Option<Sender<T>>>,
    delivered: AtomicU64,
    dropped: AtomicU64,
    pending_drops: AtomicU32,
}

impl<T> DropNewestProducer<T> {
    pub(crate) fn new(sender: Sender<T>) -> Self {
        Self {
            sender: Mutex::new(Some(sender)),
            delivered: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            pending_drops: AtomicU32::new(0),
        }
    }

    /// Build a frame with the carried drop count and try to enqueue it.
    pub(crate) fn submit(&self, build: impl FnOnce(u32) -> T) -> PumpOutcome {
        let sender = self.sender.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(sender) = sender.as_ref() else {
            return PumpOutcome::Stopped;
        };
        let carried = self.pending_drops.swap(0, Ordering::AcqRel);
        match sender.try_send(build(carried)) {
            Ok(()) => {
                self.delivered.fetch_add(1, Ordering::Relaxed);
                PumpOutcome::Accepted
            }
            Err(TrySendError::Full(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                self.pending_drops
                    .fetch_add(carried.saturating_add(1), Ordering::AcqRel);
                PumpOutcome::DroppedFull
            }
            Err(TrySendError::Disconnected(_)) => PumpOutcome::Stopped,
        }
    }

    /// Count a frame the backend had to drop before it could enqueue it
    /// (no free GPU texture), exactly like a full-queue drop: the count is
    /// carried to the next accepted frame.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) fn record_drop(&self) {
        self.dropped.fetch_add(1, Ordering::Relaxed);
        self.pending_drops.fetch_add(1, Ordering::AcqRel);
    }

    /// Release the sender: the stream closes once its queue is drained.
    /// Idempotent.
    pub(crate) fn close(&self) {
        let mut sender: MutexGuard<'_, _> =
            self.sender.lock().unwrap_or_else(PoisonError::into_inner);
        sender.take();
    }

    pub(crate) fn delivered(&self) -> u64 {
        self.delivered.load(Ordering::Relaxed)
    }

    pub(crate) fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

pub(crate) fn require_queue_capacity(queue: &str, capacity: usize) -> Result<(), CaptureError> {
    if capacity == 0 {
        return Err(CaptureError::UnsupportedConfig(format!(
            "{queue} queue capacity must be at least 1"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crossbeam_channel::bounded;

    use super::*;

    #[test]
    fn backend_drops_are_counted_and_carried_like_full_queue_drops() {
        let (sender, receiver) = bounded(1);
        let producer = DropNewestProducer::new(sender);
        producer.record_drop();
        producer.record_drop();
        assert_eq!(producer.submit(|carried| carried), PumpOutcome::Accepted);
        // The queue is full now: this one is dropped too.
        assert_eq!(producer.submit(|carried| carried), PumpOutcome::DroppedFull);
        producer.record_drop();
        assert_eq!(receiver.try_recv(), Ok(2));
        assert_eq!(producer.submit(|carried| carried), PumpOutcome::Accepted);
        assert_eq!(receiver.try_recv(), Ok(2));
        assert_eq!((producer.delivered(), producer.dropped()), (2, 4));
    }
}
