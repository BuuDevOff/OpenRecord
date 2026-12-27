//! The titles of a stream, set on the channels' platforms once it runs
//! (ADR-0348).
//!
//! A platform may take tens of seconds to answer, so nothing waits for
//! it: [`Titles::send`] sends them on a thread of its own, after the
//! start succeeded. A start that fails never sends any. The thread asks
//! before each channel whether that stream is still on, so a stop leaves
//! the titles not sent yet alone. A title sent for a stream that just
//! ended may still be on its way as the next one starts: the next
//! stream's titles wait for its answer, so that the older one never lands
//! last. So does a title changed while the stream runs
//! ([`LiveService::title_again`]): it is read once its turn comes, so the
//! one sent last is the one saved last.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use openrecord_domain::ids::DestinationId;
use tracing::warn;

use super::{lock, LiveService, State, NOT_IN_STREAM};
use crate::ports::live::LiveError;
use crate::ports::streaming::{DestinationStatus, StreamStatusPort};
use crate::services::destinations::{MetadataOutcome, MetadataPublisher, ResolvedTarget};

/// The thread that sends the titles of a stream.
const TITLES_THREAD: &str = "openrecord-live-titles";

/// Sends the titles of each stream, and keeps what they came to.
#[derive(Default)]
pub(super) struct Titles {
    publisher: Option<Arc<MetadataPublisher>>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// The number of the last start.
    start: AtomicU64,
    /// Held while the titles of a stream are sent.
    sending: Mutex<()>,
    /// What the last start's came to.
    outcomes: Mutex<Vec<MetadataOutcome>>,
}

impl Shared {
    fn is_last(&self, start: u64) -> bool {
        self.start.load(Ordering::SeqCst) == start
    }
}

impl Titles {
    /// Send them through `publisher` from now on.
    pub(super) fn send_through(&mut self, publisher: Arc<MetadataPublisher>) {
        self.publisher = Some(publisher);
    }

    /// Have the platforms ready to show the stream about to go to
    /// `targets`; see [`MetadataPublisher::prepare`].
    pub(super) fn prepare(&self, targets: &[ResolvedTarget]) {
        if let Some(publisher) = &self.publisher {
            publisher.prepare(targets);
        }
    }

    /// What each came to so far, in the order sent.
    pub(super) fn outcomes(&self) -> Vec<MetadataOutcome> {
        self.shared
            .outcomes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// A start begins: what the last one's came to is forgotten.
    pub(super) fn begin(&self) {
        let mut outcomes = self
            .shared
            .outcomes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.shared.start.fetch_add(1, Ordering::SeqCst);
        outcomes.clear();
    }

    /// The start that began last succeeded: send its titles, or the one of
    /// the channel `only`, while `state` reads live. Returns at once.
    pub(super) fn send(&self, state: &Arc<Mutex<State>>, only: Option<DestinationId>) {
        let Some(publisher) = self.publisher.clone() else {
            return;
        };
        let state = Arc::clone(state);
        let shared = Arc::clone(&self.shared);
        let start = shared.start.load(Ordering::SeqCst);
        let spawned = thread::Builder::new()
            .name(TITLES_THREAD.to_owned())
            .spawn(move || {
                let _turn = shared
                    .sending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let on_air =
                    || shared.is_last(start) && matches!(*lock(&state), State::Live { .. });
                let sent = publisher.publish_those(only, &on_air, |outcome| {
                    let mut outcomes = shared
                        .outcomes
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    // Under the lock `begin` clears them in.
                    if shared.is_last(start) {
                        match outcomes.iter_mut().find(|(of, _)| *of == outcome.0) {
                            Some(earlier) => *earlier = outcome,
                            None => outcomes.push(outcome),
                        }
                    }
                });
                if let Err(error) = sent {
                    warn!(%error, "the stream titles could not be read");
                }
            });
        if let Err(error) = spawned {
            warn!(%error, "no thread to set the stream titles");
        }
    }
}

impl LiveService {
    /// Set the title of `destination` again, as it is saved now, when the
    /// running stream reaches it: itself, or through the relay.
    pub(super) fn title_again(&self, destination: DestinationId) -> Result<(), LiveError> {
        let State::Live { relayed, .. } = *self.lock() else {
            return Err(LiveError::NotLive);
        };
        let mut channels = self.streaming.statuses();
        if let Some(canvases) = &self.canvases {
            channels.extend(canvases.statuses());
        }
        let holds = |channel: &DestinationStatus| channel.destination == destination;
        if !relayed && !channels.iter().any(holds) {
            return Err(LiveError::Failed(NOT_IN_STREAM.to_owned()));
        }
        self.titles.send(&self.state, Some(destination));
        Ok(())
    }
}
