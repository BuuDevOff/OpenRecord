//! Keep destination mixes in step with the destination list (ADR-0021).
//!
//! [`RoutingAwareDestinations`] wraps the destination repository: when a
//! destination is removed, its audio mix is removed from the routing
//! too. The destination is removed first; if the routing cannot be
//! updated, the error is returned and the orphan mix stays until
//! [`RoutingAwareDestinations::reconcile`] runs (at startup).
//!
//! While the routing is closed (a safe start, a file this build cannot
//! use) its mixes cannot be removed, and the next destination added can
//! get the removed one's identifier. [`RoutingAwareDestinations::noting`]
//! then notes each destination removed, and
//! [`RoutingAwareDestinations::reconcile_noted`] drops their mixes at the
//! next start that opens the routing.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Destination;
use tracing::warn;

use crate::errors::ApplicationError;
use crate::ports::destinations::{DestinationRepository, RemovedDestinations};
use crate::services::audio_routing::AudioRoutingService;

/// A destination repository that removes a deleted destination's mix.
pub struct RoutingAwareDestinations {
    inner: Arc<dyn DestinationRepository>,
    mixes: Mixes,
}

/// Where a removed destination's mix goes.
enum Mixes {
    /// Removed from the open routing.
    Open(Arc<AudioRoutingService>),
    /// The routing is closed: noted for the next start that opens it.
    Closed(Arc<dyn RemovedDestinations>),
}

impl std::fmt::Debug for RoutingAwareDestinations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoutingAwareDestinations")
            .finish_non_exhaustive()
    }
}

impl RoutingAwareDestinations {
    /// Wrap `inner`.
    #[must_use]
    pub fn new(inner: Arc<dyn DestinationRepository>, routing: Arc<AudioRoutingService>) -> Self {
        Self {
            inner,
            mixes: Mixes::Open(routing),
        }
    }

    /// Wrap `inner` while the routing is closed: each destination removed
    /// is noted in `removed`.
    #[must_use]
    pub fn noting(
        inner: Arc<dyn DestinationRepository>,
        removed: Arc<dyn RemovedDestinations>,
    ) -> Self {
        Self {
            inner,
            mixes: Mixes::Closed(removed),
        }
    }

    /// Remove the mixes of destinations that no longer exist. Writes only
    /// if one is removed; returns how many were, none while the routing is
    /// closed.
    pub fn reconcile(&self) -> Result<usize, ApplicationError> {
        self.reconcile_without(&[])
    }

    /// [`Self::reconcile`], removing also the mixes of the destinations
    /// `noted` while the routing was closed, whose identifiers another
    /// destination can have now. Then empties `noted`; a list that cannot
    /// be read or emptied is logged only.
    pub fn reconcile_noted(
        &self,
        noted: &dyn RemovedDestinations,
    ) -> Result<usize, ApplicationError> {
        let gone = noted.list().unwrap_or_else(|error| {
            warn!(%error, "the destinations removed while the routing was closed are not known");
            Vec::new()
        });
        let removed = self.reconcile_without(&gone)?;
        if !gone.is_empty() {
            if let Err(error) = noted.save(&[]) {
                warn!(%error, "the destinations removed while the routing was closed stay noted");
            }
        }
        Ok(removed)
    }

    /// Remove the mixes of destinations that no longer exist or are
    /// `gone`.
    fn reconcile_without(&self, gone: &[DestinationId]) -> Result<usize, ApplicationError> {
        let Mixes::Open(routing) = &self.mixes else {
            return Ok(0);
        };
        let known: Vec<DestinationId> = self
            .inner
            .list()?
            .iter()
            .map(|d| d.id)
            .filter(|id| !gone.contains(id))
            .collect();
        routing
            .reconcile_destinations(&known)
            .map_err(|error| ApplicationError::Adapter(error.to_string()))
    }
}

impl DestinationRepository for RoutingAwareDestinations {
    fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
        self.inner.list()
    }

    fn upsert(&self, destination: Destination) -> Result<(), ApplicationError> {
        self.inner.upsert(destination)
    }

    fn remove(&self, id: DestinationId) -> Result<(), ApplicationError> {
        self.inner.remove(id)?;
        match &self.mixes {
            Mixes::Open(routing) => routing
                .remove_destination_mix(id)
                .map(|_| ())
                .map_err(|error| ApplicationError::Adapter(error.to_string())),
            Mixes::Closed(noted) => {
                let mut removed = noted.list()?;
                if removed.contains(&id) {
                    return Ok(());
                }
                removed.push(id);
                noted.save(&removed)
            }
        }
    }

    fn keep(&self) -> Result<(), ApplicationError> {
        self.inner.keep()
    }

    fn profile(&self, id: DestinationId) -> Result<Option<DestinationProfile>, ApplicationError> {
        self.inner.profile(id)
    }

    fn set_profile(
        &self,
        id: DestinationId,
        profile: Option<DestinationProfile>,
    ) -> Result<(), ApplicationError> {
        self.inner.set_profile(id, profile)
    }

    fn metadata(&self, id: DestinationId) -> Result<Option<StreamMetadata>, ApplicationError> {
        self.inner.metadata(id)
    }

    fn set_metadata(
        &self,
        id: DestinationId,
        metadata: Option<StreamMetadata>,
    ) -> Result<(), ApplicationError> {
        self.inner.set_metadata(id, metadata)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{DestinationMix, MixRef};
    use openrecord_domain::platform::PlatformId;
    use openrecord_domain::stream::Protocol;

    use std::sync::Mutex;

    use super::*;
    use crate::in_memory::InMemoryDestinationRepository;
    use crate::ports::audio_engine::{NodeKey, TapId};
    use crate::services::audio_routing::tests::rig;

    fn destination(id: u64) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::new("custom"),
            channel: format!("channel{id}"),
            protocol: Protocol::Rtmp,
            ingest_url: None,
            enabled: true,
        }
    }

    /// A list that only notes that it was asked to stay.
    #[derive(Default)]
    struct Kept(std::sync::atomic::AtomicBool);

    impl DestinationRepository for Kept {
        fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
            Ok(Vec::new())
        }

        fn upsert(&self, _: Destination) -> Result<(), ApplicationError> {
            Ok(())
        }

        fn remove(&self, _: DestinationId) -> Result<(), ApplicationError> {
            Ok(())
        }

        fn keep(&self) -> Result<(), ApplicationError> {
            self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn keeping_the_list_reaches_the_store() {
        let inner = Arc::new(Kept::default());
        let sync = RoutingAwareDestinations::new(inner.clone(), rig().service.clone());
        sync.keep().unwrap();
        assert!(inner.0.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn removing_a_destination_removes_its_mix() {
        let rig = rig();
        let destinations = Arc::new(InMemoryDestinationRepository::with(vec![
            destination(1),
            destination(2),
        ]));
        let sync = RoutingAwareDestinations::new(destinations.clone(), rig.service.clone());
        let track = rig.service.document().tracks[1].id;
        for id in [1, 2] {
            rig.service
                .set_destination_mix(
                    DestinationId::from_raw(id),
                    Some(DestinationMix::Follow(MixRef::Track(track))),
                )
                .unwrap();
        }
        sync.remove(DestinationId::from_raw(1)).unwrap();
        assert_eq!(sync.list().unwrap().len(), 1);
        let mixes = rig.service.document().routes.destination_mixes;
        assert_eq!(mixes.len(), 1);
        assert_eq!(mixes[0].0, DestinationId::from_raw(2));
        let graph = rig.engine.last().graph.unwrap();
        assert!(graph
            .node(NodeKey::Destination(DestinationId::from_raw(1)))
            .is_none());

        // Re-adding destination 1 gives it the streaming mix, not the old
        // one.
        sync.upsert(destination(1)).unwrap();
        assert_eq!(
            rig.service.destination_tap(DestinationId::from_raw(1)),
            Some(TapId::Bus(rig.service.document().master().unwrap().id))
        );

        // A destination deleted behind the routing's back is caught up at
        // startup.
        destinations.remove(DestinationId::from_raw(2)).unwrap();
        assert_eq!(sync.reconcile().unwrap(), 1);
        assert_eq!(rig.service.document().routes.destination_mixes.len(), 0);
        assert_eq!(sync.reconcile().unwrap(), 0);
    }

    /// The list of removed destinations, in memory.
    #[derive(Default)]
    struct Noted(Mutex<Vec<DestinationId>>);

    impl RemovedDestinations for Noted {
        fn list(&self) -> Result<Vec<DestinationId>, ApplicationError> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, removed: &[DestinationId]) -> Result<(), ApplicationError> {
            *self.0.lock().unwrap() = removed.to_vec();
            Ok(())
        }
    }

    #[test]
    fn a_channel_replaced_while_the_routing_was_closed_starts_without_the_old_mix() {
        let rig = rig();
        let id = DestinationId::from_raw;
        let destinations = Arc::new(InMemoryDestinationRepository::with(vec![
            destination(1),
            destination(2),
        ]));
        let track = rig.service.document().tracks[1].id;
        for each in [1, 2] {
            rig.service
                .set_destination_mix(id(each), Some(DestinationMix::Follow(MixRef::Track(track))))
                .unwrap();
        }

        // A safe start: 2 is removed and a new channel gets its identifier.
        let noted = Arc::new(Noted::default());
        let closed = RoutingAwareDestinations::noting(destinations.clone(), noted.clone());
        for _ in 0..2 {
            closed.remove(id(2)).unwrap();
            closed.upsert(destination(2)).unwrap();
        }
        assert_eq!(closed.reconcile().unwrap(), 0);
        assert_eq!(noted.list().unwrap(), [id(2)]);

        // The next normal start.
        let open = RoutingAwareDestinations::new(destinations, rig.service.clone());
        assert_eq!(open.reconcile_noted(&*noted).unwrap(), 1);
        let mixes = rig.service.document().routes.destination_mixes;
        assert_eq!(mixes.iter().map(|(d, _)| *d).collect::<Vec<_>>(), [id(1)]);
        assert_eq!(noted.list().unwrap(), []);

        // Only once: the mix the new channel is then given stays.
        rig.service
            .set_destination_mix(id(2), Some(DestinationMix::Follow(MixRef::Track(track))))
            .unwrap();
        assert_eq!(open.reconcile_noted(&*noted).unwrap(), 0);
        assert_eq!(rig.service.document().routes.destination_mixes.len(), 2);
    }

    #[test]
    fn profiles_pass_through_and_go_with_their_destination() {
        use openrecord_domain::stream::profile::StreamCodec;

        let rig = rig();
        let destinations = Arc::new(InMemoryDestinationRepository::with(vec![destination(1)]));
        let sync = RoutingAwareDestinations::new(destinations.clone(), rig.service.clone());
        let id = DestinationId::from_raw(1);
        let profile = DestinationProfile {
            codec: Some(StreamCodec::Av1),
            ..DestinationProfile::default()
        };
        sync.set_profile(id, Some(profile)).unwrap();
        assert_eq!(destinations.profile(id).unwrap(), Some(profile));
        assert_eq!(sync.profile(id).unwrap(), Some(profile));
        sync.remove(id).unwrap();
        sync.upsert(destination(1)).unwrap();
        assert_eq!(sync.profile(id).unwrap(), None);
    }

    #[test]
    fn titles_pass_through_and_go_with_their_destination() {
        use openrecord_domain::stream::metadata::StreamMetadata;

        let rig = rig();
        let destinations = Arc::new(InMemoryDestinationRepository::with(vec![destination(1)]));
        let sync = RoutingAwareDestinations::new(destinations.clone(), rig.service.clone());
        let id = DestinationId::from_raw(1);
        let metadata = StreamMetadata::new("Night run", "509658").unwrap();
        sync.set_metadata(id, Some(metadata.clone())).unwrap();
        assert_eq!(destinations.metadata(id).unwrap(), Some(metadata.clone()));
        assert_eq!(sync.metadata(id).unwrap(), Some(metadata));
        // An unknown destination keeps none.
        assert!(sync
            .set_metadata(DestinationId::from_raw(9), Some(StreamMetadata::default()))
            .is_err());
        sync.remove(id).unwrap();
        sync.upsert(destination(1)).unwrap();
        assert_eq!(sync.metadata(id).unwrap(), None);
    }
}
