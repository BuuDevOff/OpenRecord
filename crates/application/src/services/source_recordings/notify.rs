//! What wakes whoever shows the recordings of sources: one added, changed or
//! removed, one that starts, and one that ended. Nothing is said while
//! nothing changes.

use std::future::Future;
use std::pin::pin;
use std::sync::{Mutex, PoisonError};

use futures::channel::mpsc;
use futures::future::{select, Either};
use futures::StreamExt as _;

use super::SourceRecordings;

/// A stream of wakes. Several changes since the last one wake once.
#[derive(Debug)]
pub struct SourceChanges(mpsc::Receiver<()>);

impl SourceChanges {
    /// Wait for the next change; `false` once there can be none.
    pub async fn changed(&mut self) -> bool {
        self.0.next().await.is_some()
    }

    /// Wait for the next change, or for `other` when it comes first; `false`
    /// once there can be no change.
    pub async fn changed_or(&mut self, other: impl Future<Output = ()>) -> bool {
        match select(self.0.next(), pin!(other)).await {
            Either::Left((change, _)) => change.is_some(),
            Either::Right(_) => true,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Watchers(Mutex<Vec<mpsc::Sender<()>>>);

impl Watchers {
    /// Wake every one.
    pub(super) fn tell(&self) {
        let mut watchers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        watchers.retain_mut(|watcher| match watcher.try_send(()) {
            Ok(()) => true,
            // Not read yet: it wakes for this change too.
            Err(error) => error.is_full(),
        });
    }
}

impl SourceRecordings {
    /// Wake at every change of the list or of what runs.
    #[must_use]
    pub fn changes(&self) -> SourceChanges {
        // Room for one wake.
        let (sender, receiver) = mpsc::channel(0);
        let mut watchers = self
            .watchers
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        watchers.push(sender);
        SourceChanges(receiver)
    }
}
