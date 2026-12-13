//! Change notifications of the scene service (ADR-0026).
//!
//! Each subscriber has a `futures` channel with one slot. A change fills
//! the slot with `try_send`; a full slot means a wake is already pending,
//! so bursts of edits coalesce into one wake and nothing ever blocks. On
//! wake the subscriber reads the latest revision, never a stale one.
//! Subscribers that were dropped are forgotten on the next change.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use futures::channel::mpsc;
use futures::StreamExt;

/// The collection changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneEvent {
    /// Revision of the collection when the subscriber woke.
    pub revision: u64,
}

/// A stream of change notifications, from `SceneService::subscribe`.
#[derive(Debug)]
pub struct SceneSubscription {
    receiver: mpsc::Receiver<()>,
    revision: Arc<AtomicU64>,
}

impl SceneSubscription {
    /// Wait for the next change. Several changes since the last call wake
    /// once, with the latest revision. `None` once the service is gone.
    pub async fn changed(&mut self) -> Option<SceneEvent> {
        self.receiver.next().await.map(|()| SceneEvent {
            revision: self.revision.load(Ordering::Acquire),
        })
    }
}

/// The subscribers of one service.
#[derive(Debug)]
pub(super) struct Notifier {
    senders: Mutex<Vec<mpsc::Sender<()>>>,
    revision: Arc<AtomicU64>,
}

impl Notifier {
    pub(super) fn new(revision: Arc<AtomicU64>) -> Self {
        Self {
            senders: Mutex::new(Vec::new()),
            revision,
        }
    }

    pub(super) fn subscribe(&self) -> SceneSubscription {
        // A buffer of zero gives each sender one guaranteed slot, and
        // there is one sender per subscriber.
        let (sender, receiver) = mpsc::channel(0);
        self.senders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sender);
        SceneSubscription {
            receiver,
            revision: Arc::clone(&self.revision),
        }
    }

    /// Wake every subscriber that has no wake pending.
    pub(super) fn notify(&self) {
        self.senders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain_mut(|sender| match sender.try_send(()) {
                Ok(()) => true,
                Err(error) => !error.is_disconnected(),
            });
    }

    #[cfg(test)]
    pub(super) fn subscribers(&self) -> usize {
        self.senders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use futures::FutureExt;

    use super::*;

    #[test]
    fn bursts_wake_once_with_the_latest_revision() {
        let revision = Arc::new(AtomicU64::new(0));
        let notifier = Notifier::new(Arc::clone(&revision));
        let mut subscription = notifier.subscribe();
        assert_eq!(subscription.changed().now_or_never(), None);
        for value in 1..=3 {
            revision.store(value, Ordering::Release);
            notifier.notify();
        }
        assert_eq!(
            block_on(subscription.changed()),
            Some(SceneEvent { revision: 3 })
        );
        assert_eq!(subscription.changed().now_or_never(), None);
    }

    #[test]
    fn dropped_subscribers_are_forgotten() {
        let notifier = Notifier::new(Arc::new(AtomicU64::new(0)));
        let kept = notifier.subscribe();
        drop(notifier.subscribe());
        notifier.notify();
        assert_eq!(notifier.subscribers(), 1);
        drop(kept);
        notifier.notify();
        assert_eq!(notifier.subscribers(), 0);
    }

    #[test]
    fn a_subscription_ends_with_its_notifier() {
        let notifier = Notifier::new(Arc::new(AtomicU64::new(0)));
        let mut subscription = notifier.subscribe();
        drop(notifier);
        assert_eq!(block_on(subscription.changed()), None);
    }
}
