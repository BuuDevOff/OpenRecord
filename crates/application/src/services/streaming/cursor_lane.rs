//! A destination fed by a cursor of the packet store instead of the
//! producers (TASK.md 17.4c, ADR-0231).
//!
//! [`StreamSession::cursor_lane`] hands one destination's lane over to a
//! [`CursorFeed`]: from then on [`StreamSink::push`] leaves the lane out,
//! and when the lane goes live, reconnects or clears its queue it raises
//! its own seek flag, which the feed reads through [`FedLane::wants_seek`]
//! and answers by seeking a stored keyframe. The session's keyframe flag,
//! which the producers turn into a keyframe request to the live encoder,
//! is never raised for it. The lane keeps its queue, its congestion
//! policy and its worker: its decode-time check and its drop levels apply
//! to what the feed pushes as to the producers' packets.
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
use super::StreamSession;
use crate::ports::streaming::StreamPacket;
use crate::services::delay_timeline::feed::FedLane;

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

impl StreamSession {
    /// Hand `destination`'s lane over to a cursor of the packet store:
    /// see the module documentation. `None` when the destination is not
    /// part of the stream, when a producer's packet already reached its
    /// queue (the feed's decode times could not follow those), and when
    /// it was already handed over.
    #[must_use]
    pub fn cursor_lane(&self, destination: DestinationId) -> Option<CursorLane> {
        let lane = self
            .sink
            .shared
            .lanes
            .iter()
            .find(|lane| lane.destination() == destination)?;
        lane.hand_to_cursor().then(|| CursorLane {
            lane: Arc::clone(lane),
        })
    }
}
