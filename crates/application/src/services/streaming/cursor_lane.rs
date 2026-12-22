//! Destinations fed by a cursor of the packet store instead of the
//! producers (TASK.md 17.4c, ADR-0231).
//!
//! [`StreamingService::start_fed`] starts a stream whose lanes of the
//! given destinations are handed over to a [`CursorFeed`] before any
//! worker starts: [`StreamSink::push`] leaves those lanes out, and when
//! one goes live, reconnects or clears its queue it raises its own seek
//! flag, which the feed reads through [`FedLane::wants_seek`] and answers
//! by seeking a stored keyframe. The session's keyframe flag, which the
//! producers turn into a keyframe request to the live encoder, is never
//! raised for it. The lane keeps its queue, its congestion policy and its
//! worker: its decode-time check and its drop levels apply to what the
//! feed pushes as to the producers' packets.
//!
//! [`CursorFeed`]: crate::services::delay_timeline::feed::CursorFeed
//! [`StreamSink::push`]: super::StreamSink::push

#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;

use openrecord_domain::ids::DestinationId;

use super::lane::Lane;
use super::queue::Pushed;
use super::{AudioSelection, StreamSession, StreamingError, StreamingService, TargetGate};
use crate::ports::streaming::{StreamLayout, StreamPacket};
use crate::services::delay_timeline::feed::FedLane;
use crate::services::destinations::ResolvedTarget;

/// One destination's lane, fed by a cursor; see the module
/// documentation.
pub struct CursorLane {
    lane: Arc<Lane>,
}

impl fmt::Debug for CursorLane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CursorLane")
            .field("destination", &self.lane.destination())
            .finish_non_exhaustive()
    }
}

impl CursorLane {
    /// The destination of the lane.
    #[must_use]
    pub fn destination(&self) -> DestinationId {
        self.lane.destination()
    }
}

impl FedLane for CursorLane {
    fn push(&self, packet: StreamPacket) {
        if self.lane.push_fed(packet) == Pushed::Resynced {
            // The queue was cleared: start again at a stored keyframe.
            self.lane.ask_seek();
        }
    }

    fn wants_seek(&self) -> bool {
        self.lane.wants_seek()
    }
}

impl StreamingService {
    /// [`Self::start_routed`], with the lanes of the destinations in
    /// `fed` handed over to cursors of the packet store before any worker
    /// starts; see the module documentation. Returns the session and one
    /// [`CursorLane`] for each destination of `fed` that is part of the
    /// stream, in `fed`'s order, once even when named twice. Give the
    /// session's sink to the producers only after this returns.
    ///
    /// # Errors
    ///
    /// As [`Self::start_routed`].
    pub fn start_fed(
        &self,
        resolved: Vec<ResolvedTarget>,
        layout: StreamLayout,
        audio: &AudioSelection,
        gate: &TargetGate<'_>,
        fed: &[DestinationId],
    ) -> Result<(StreamSession, Vec<CursorLane>), StreamingError> {
        self.start_handing(resolved, layout, audio, gate, fed)
    }
}

/// Hand the lanes of `fed` over to cursors, before their workers start.
pub(super) fn hand_over(lanes: &[Arc<Lane>], fed: &[DestinationId]) -> Vec<CursorLane> {
    fed.iter()
        .filter_map(|destination| lanes.iter().find(|lane| lane.destination() == *destination))
        .filter(|lane| lane.hand_to_cursor())
        .map(|lane| CursorLane {
            lane: Arc::clone(lane),
        })
        .collect()
}
