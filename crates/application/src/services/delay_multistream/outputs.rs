//! Delayed destinations over one store per compatible profile
//! (`TASK.md` 17.8a and 17.8c, ADR-0235).
//!
//! [`DelayedDestinations`] keeps one packet store per compatible encoded
//! profile and one [`CursorFeed`] per destination, each with its own
//! cursor and delay, over the store of the profile the destination
//! streams. The profile key `K` is the caller's: the
//! [`VideoProfile`](crate::services::encoder_profiles::VideoProfile) by
//! which ADR-0124 shares one encode between outputs fits it, but nothing
//! in the app builds the set yet.
//!
//! **Isolation (17.8c).**
//!
//! - The writer of a store never waits for a cursor and never keeps a
//!   byte because of one (ADR-0212): a destination that stalls, whose
//!   lane drops, or that is not pumped holds nothing upstream, neither the
//!   store, the encoder nor the audio.
//! - Each destination is pumped on its own: an error of one feed is kept
//!   in its report and never stops the others in the same
//!   [`DelayedDestinations::pump`].
//! - A feed that falls behind what the store holds is overrun and seeks
//!   again; it never pins storage. Retention follows the largest delay of
//!   the open cursors of each store, so a destination at 1200 s on one
//!   profile does not make another profile's store keep 1200 s.
//!   [`DelayedDestinations::remove_destination`] closes the cursor of a
//!   destination that failed or was turned off, and the store's retention
//!   drops at once.
//! - A destination added while live ([`DelayedDestinations::add_destination`])
//!   starts behind its cursor: its first pump seeks the latest keyframe
//!   captured at or before `now − delay`, and sends nothing until one is
//!   held. Never live content.
//!
//! The isolation of one destination's pump from another's rests on the
//! lanes: [`FedLane::push`] never waits (the streaming lanes queue, drop
//! or reject on their own). The set runs on the caller's thread, the
//! delay scheduler's, with the clock passed in.
//!
//! A destination's delay is fixed when it is added; changing it while
//! live is the Instant Delay controller's job (17.5), one per destination
//! ([`super::post`]).

use std::fmt;
use std::time::Duration;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use super::audio::{check_stored_audio, StoredAudioError};
use crate::services::delay_timeline::feed::{
    CursorFeed, FedLane, FeedError, FeedState, FeedStats, Pumped,
};
use crate::services::delay_timeline::TimelineLayout;
use crate::services::packet_store::{CursorStatus, Epoch, PacketStore};

/// Why a store or a destination was not added.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DestinationsError {
    /// A store is kept for this profile already.
    #[error("a store is kept for this profile already")]
    ProfileTaken,
    /// No store is kept for the destination's profile.
    #[error("no store is kept for this profile")]
    UnknownProfile,
    /// The destination is fed already.
    #[error("destination {} is fed already", .0.get())]
    DestinationTaken(DestinationId),
    /// Destinations are still fed from the profile's store.
    #[error("destinations are still fed from this profile's store")]
    ProfileInUse,
    /// The store no longer knows the epoch.
    #[error("the store does not know epoch {0}")]
    UnknownEpoch(u32),
    /// The connection's tracks are not the stored ones.
    #[error(transparent)]
    Audio(#[from] StoredAudioError),
    /// The feed could not be made (no free cursor, a layout refused).
    #[error(transparent)]
    Feed(#[from] FeedError),
}

/// What one destination did at the last pump, and since it was added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationReport {
    /// The destination.
    pub destination: DestinationId,
    /// Its delay.
    pub delay: StreamDelay,
    /// The delay it gets since its last splice, `None` before the first.
    pub effective: Option<Duration>,
    /// What its feed is doing.
    pub state: FeedState,
    /// What its feed did.
    pub stats: FeedStats,
    /// The last pump: what it did, or why it failed.
    pub last: Option<Result<Pumped, FeedError>>,
    /// Pumps that failed since it was added.
    pub failures: u64,
}

struct Fed<K, L> {
    destination: DestinationId,
    profile: K,
    feed: CursorFeed<L>,
    last: Option<Result<Pumped, FeedError>>,
    failures: u64,
}

impl<K, L: FedLane> Fed<K, L> {
    fn report(&self) -> DestinationReport {
        DestinationReport {
            destination: self.destination,
            delay: self.feed.delay(),
            effective: self.feed.effective_delay(),
            state: self.feed.state(),
            stats: self.feed.stats(),
            last: self.last.clone(),
            failures: self.failures,
        }
    }
}

/// Destinations fed by cursors of stores, one store per profile; see the
/// module documentation.
pub struct DelayedDestinations<K, L> {
    stores: Vec<(K, PacketStore)>,
    fed: Vec<Fed<K, L>>,
}

impl<K: fmt::Debug, L> fmt::Debug for DelayedDestinations<K, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DelayedDestinations")
            .field(
                "profiles",
                &self.stores.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            )
            .field(
                "destinations",
                &self
                    .fed
                    .iter()
                    .map(|fed| fed.destination.get())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl<K, L> Default for DelayedDestinations<K, L> {
    fn default() -> Self {
        Self {
            stores: Vec::new(),
            fed: Vec::new(),
        }
    }
}

impl<K: PartialEq + Clone, L: FedLane> DelayedDestinations<K, L> {
    /// No store, no destination.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep `store` for the destinations that stream `profile`.
    ///
    /// # Errors
    ///
    /// [`DestinationsError::ProfileTaken`] when a store is kept for it.
    pub fn add_store(&mut self, profile: K, store: PacketStore) -> Result<(), DestinationsError> {
        if self.stores.iter().any(|(key, _)| *key == profile) {
            return Err(DestinationsError::ProfileTaken);
        }
        self.stores.push((profile, store));
        Ok(())
    }

    /// Let go of `profile`'s store once no destination is fed from it.
    ///
    /// # Errors
    ///
    /// [`DestinationsError::UnknownProfile`] or
    /// [`DestinationsError::ProfileInUse`]; nothing changes then.
    pub fn remove_store(&mut self, profile: &K) -> Result<PacketStore, DestinationsError> {
        let index = self
            .stores
            .iter()
            .position(|(key, _)| key == profile)
            .ok_or(DestinationsError::UnknownProfile)?;
        if self.fed.iter().any(|fed| fed.profile == *profile) {
            return Err(DestinationsError::ProfileInUse);
        }
        Ok(self.stores.remove(index).1)
    }

    /// The store of `profile`.
    #[must_use]
    pub fn store(&self, profile: &K) -> Option<&PacketStore> {
        self.stores
            .iter()
            .find(|(key, _)| key == profile)
            .map(|(_, store)| store)
    }

    /// Feed `lane` at `delay` from `profile`'s store, for a connection
    /// that sent the sequence headers of `epoch`, whose tracks `layout`
    /// times. Live or not: the first pump seeks a stored keyframe at
    /// least `delay` old, and sends nothing until one is held.
    ///
    /// # Errors
    ///
    /// See [`DestinationsError`]; nothing changes then.
    pub fn add_destination(
        &mut self,
        destination: DestinationId,
        profile: &K,
        epoch: Epoch,
        layout: TimelineLayout,
        delay: StreamDelay,
        lane: L,
    ) -> Result<(), DestinationsError> {
        if self.fed.iter().any(|fed| fed.destination == destination) {
            return Err(DestinationsError::DestinationTaken(destination));
        }
        let store = self
            .store(profile)
            .ok_or(DestinationsError::UnknownProfile)?;
        let tracks = store
            .epoch_tracks(epoch)
            .ok_or(DestinationsError::UnknownEpoch(epoch.get()))?;
        check_stored_audio(&tracks, &layout)?;
        let feed = CursorFeed::new(store, epoch, layout, delay, lane)?;
        self.fed.push(Fed {
            destination,
            profile: profile.clone(),
            feed,
            last: None,
            failures: 0,
        });
        Ok(())
    }

    /// Stop feeding `destination` and close its cursor: its store's
    /// retention follows the other cursors at once. Whether it was fed.
    pub fn remove_destination(&mut self, destination: DestinationId) -> bool {
        let before = self.fed.len();
        self.fed.retain(|fed| fed.destination != destination);
        self.fed.len() != before
    }

    /// The destinations fed, in the order they were added.
    #[must_use]
    pub fn destinations(&self) -> Vec<DestinationId> {
        self.fed.iter().map(|fed| fed.destination).collect()
    }

    /// The lane of `destination`.
    #[must_use]
    pub fn lane(&self, destination: DestinationId) -> Option<&L> {
        self.fed
            .iter()
            .find(|fed| fed.destination == destination)
            .map(|fed| fed.feed.lane())
    }

    /// Pump every destination at `now` (media clock), each on its own:
    /// a feed that fails is reported and the others go on. Never waits.
    pub fn pump(&mut self, now: Timestamp) {
        for fed in &mut self.fed {
            let result = fed.feed.pump(now);
            if result.is_err() {
                fed.failures += 1;
            }
            fed.last = Some(result);
        }
    }

    /// What `destination` did.
    #[must_use]
    pub fn report(&self, destination: DestinationId) -> Option<DestinationReport> {
        self.fed
            .iter()
            .find(|fed| fed.destination == destination)
            .map(Fed::report)
    }

    /// What every destination did, in the order they were added.
    #[must_use]
    pub fn reports(&self) -> Vec<DestinationReport> {
        self.fed.iter().map(Fed::report).collect()
    }

    /// Where the cursors of `profile`'s store stand.
    #[must_use]
    pub fn cursors(&self, profile: &K) -> Vec<CursorStatus> {
        self.store(profile)
            .map_or_else(Vec::new, PacketStore::cursors)
    }
}
