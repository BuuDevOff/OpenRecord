//! Keep destination mixes in step with the destination list (ADR-0021).
//!
//! [`RoutingAwareDestinations`] wraps the destination repository: when a
//! destination is removed, its audio mix is removed from the routing
//! too. The destination is removed first; if the routing cannot be
//! updated, the error is returned and the orphan mix stays until
//! [`RoutingAwareDestinations::reconcile`] runs (at startup).

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::metadata::StreamMetadata;
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::Destination;

use crate::errors::ApplicationError;
use crate::ports::destinations::DestinationRepository;
use crate::services::audio_routing::AudioRoutingService;

/// A destination repository that removes a deleted destination's mix.
pub struct RoutingAwareDestinations {
    inner: Arc<dyn DestinationRepository>,
    routing: Arc<AudioRoutingService>,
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
        Self { inner, routing }
    }

    /// Remove the mixes of destinations that no longer exist. Writes only
    /// if one is removed; returns how many were.
    pub fn reconcile(&self) -> Result<usize, ApplicationError> {
        let known: Vec<DestinationId> = self.inner.list()?.iter().map(|d| d.id).collect();
        self.routing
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
        self.routing
            .remove_destination_mix(id)
            .map(|_| ())
            .map_err(|error| ApplicationError::Adapter(error.to_string()))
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
