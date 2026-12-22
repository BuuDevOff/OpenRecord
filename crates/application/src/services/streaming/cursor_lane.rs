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
//! **Taken over while it streams** (ADR-0300). [`StreamingService::start_fed`]
//! also gives a [`LiveLane`] for every other destination. A delay asked
//! while the stream runs takes one over ([`LiveLane::take_over`]): from
//! then on the producers' packets are left out, and the cursor's lane
//! says what the connection was given, for the output timeline to go on
//! after it. The connection stays.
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
use crate::services::delay_timeline::GivenBefore;
use crate::services::destinations::ResolvedTarget;

/// One destination's lane, fed by a cursor; see the module
/// documentation.
pub struct CursorLane {
    lane: Arc<Lane>,
    before: GivenBefore,
}

/// One destination's lane while the producers feed it.
pub struct LiveLane {
    lane: Arc<Lane>,
}

impl fmt::Debug for LiveLane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveLane")
            .field("destination", &self.lane.destination())
            .finish_non_exhaustive()
    }
}

impl LiveLane {
    /// The destination of the lane.
    #[must_use]
    pub fn destination(&self) -> DestinationId {
        self.lane.destination()
    }

    /// Leave the producers' packets out from now on and let a cursor feed
    /// the lane; its connection goes on.
    #[must_use]
    pub fn take_over(self) -> CursorLane {
        let before = self.lane.hand_to_cursor().unwrap_or_default();
        CursorLane {
            lane: self.lane,
            before,
        }
    }
}

/// The lanes of a stream started for Instant Delay.
#[derive(Debug, Default)]
pub struct DelayLanes {
    /// The lanes handed over to cursors, in the order they were named.
    pub fed: Vec<CursorLane>,
    /// Every other destination's lane, fed by the producers.
    pub live: Vec<LiveLane>,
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
    fn given_before(&self) -> GivenBefore {
        self.before.clone()
    }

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
    /// starts; see the module documentation. Returns the session, one
    /// [`CursorLane`] for each destination of `fed` that is part of the
    /// stream, in `fed`'s order, once even when named twice, and one
    /// [`LiveLane`] for each other destination. Give the session's sink to
    /// the producers only after this returns.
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
    ) -> Result<(StreamSession, DelayLanes), StreamingError> {
        self.start_handing(resolved, layout, audio, gate, fed)
    }
}

/// Hand the lanes of `fed` over to cursors, before their workers start.
pub(super) fn hand_over(lanes: &[Arc<Lane>], fed: &[DestinationId]) -> DelayLanes {
    let handed: Vec<CursorLane> = fed
        .iter()
        .filter_map(|destination| lanes.iter().find(|lane| lane.destination() == *destination))
        .filter_map(|lane| {
            Some(CursorLane {
                before: lane.hand_to_cursor()?,
                lane: Arc::clone(lane),
            })
        })
        .collect();
    let live = lanes
        .iter()
        .filter(|lane| !lane.is_fed())
        .map(|lane| LiveLane {
            lane: Arc::clone(lane),
        })
        .collect();
    DelayLanes { fed: handed, live }
}
