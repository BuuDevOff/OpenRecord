//! One destination stopped and started again while the others stay live
//! (TASK.md 9.4b, ADR-0234).
//!
//! [`StreamSession::stop_destination`] ends one destination as a stop of
//! the whole session would: a live connection sends what is queued and
//! unpublishes, within [`StreamingConfig::stop_drain`], and a connection
//! that is still being made, or a wait before a reconnection, ends at
//! once. Its lane then takes packets again, offline, so
//! [`StreamSession::start_destination`] can connect it again later from
//! the beginning, as [`StreamSession::retry`] connects a failed one. A
//! destination stopped this way reads [`LinkStatus::Stopped`], which is
//! never retried on its own and never counts as failed.
//!
//! [`StreamingConfig::stop_drain`]: super::StreamingConfig::stop_drain

use std::sync::Arc;
use std::time::Instant;

use openrecord_domain::ids::DestinationId;
use tracing::info;

use super::{join_worker, RetryError, StreamReport, StreamSession, TargetGate, WorkerHandle};
use crate::ports::streaming::{DestinationStatus, LinkStatus, StreamFailure};
use crate::services::destinations::{DestinationError, PublishTarget};

impl StreamSession {
    /// Stop as [`Self::stop`] does, for a stream that has nothing more to
    /// send because what fed it failed: every destination that was
    /// connecting, live or reconnecting then reads
    /// [`LinkStatus::Failed`] with [`StreamFailure::Internal`], not
    /// stopped by the user.
    pub fn fail(mut self) -> StreamReport {
        let was_on: Vec<bool> = self
            .statuses()
            .iter()
            .map(|status| {
                !matches!(
                    status.status,
                    LinkStatus::Stopped | LinkStatus::Failed { .. }
                )
            })
            .collect();
        self.shutdown(false);
        for (lane, _) in self
            .sink
            .shared
            .lanes
            .iter()
            .zip(was_on)
            .filter(|(_, was_on)| *was_on)
        {
            lane.update(|info| {
                info.set_status(LinkStatus::Failed {
                    reason: StreamFailure::Internal,
                });
            });
            self.spawner.hub.broadcast(lane.status());
        }
        StreamReport {
            destinations: self.statuses(),
        }
    }

    /// Stop `destination` alone and wait for its worker, up to the
    /// session's drain time; the other destinations, and the producers,
    /// go on untouched. A failed destination reads stopped from then on.
    /// Stopping a destination that is already stopped changes nothing.
    /// Returns its status once stopped.
    ///
    /// # Errors
    ///
    /// [`RetryError::Ended`] once the session is stopping, or
    /// [`RetryError::UnknownDestination`].
    pub fn stop_destination(
        &mut self,
        destination: DestinationId,
    ) -> Result<DestinationStatus, RetryError> {
        if self.ended {
            return Err(RetryError::Ended);
        }
        let shared = Arc::clone(&self.sink.shared);
        let index = shared
            .lanes
            .iter()
            .position(|lane| lane.destination() == destination)
            .ok_or(RetryError::UnknownDestination(destination))?;
        let lane = &shared.lanes[index];
        if lane.is_closed() {
            return Err(RetryError::Ended);
        }
        self.reap();
        let live = lane.close(false);
        let own = |worker: &WorkerHandle| worker.lane == index;
        if !live {
            // Nothing to drain: end the attempt or the backoff now.
            for worker in self.workers.iter().filter(|worker| own(worker)) {
                worker.abort.abort();
            }
        }
        let deadline = Instant::now().checked_add(self.stop_drain);
        while self
            .workers
            .iter()
            .any(|worker| own(worker) && !worker.ended)
        {
            let received = match deadline {
                Some(deadline) => self.done.recv_deadline(deadline).ok(),
                None => self.done.recv().ok(),
            };
            let Some(generation) = received else {
                break;
            };
            self.mark_ended(generation);
        }
        for worker in self.workers.iter_mut().filter(|worker| own(worker)) {
            // Past the deadline: interrupt what is left.
            worker.abort.abort();
            if let Some(thread) = worker.thread.take() {
                join_worker(thread, lane);
            }
            worker.ended = true;
        }
        self.workers.retain(|worker| !own(worker));
        lane.reopen();
        if !matches!(lane.status().status, LinkStatus::Stopped) {
            // A failed destination, or a worker that ended on a failure
            // while it drained: the user turned it off.
            lane.update(|info| info.set_status(LinkStatus::Stopped));
            self.spawner.hub.broadcast(lane.status());
        }
        info!(
            destination = destination.get(),
            "stream destination stopped alone"
        );
        Ok(lane.status())
    }

    /// Connect `destination` again after [`Self::stop_destination`]
    /// stopped it, or after it failed, as [`Self::retry`] does: a new
    /// worker connects from the beginning with `resolved` read again and
    /// `gate` and the transport's checks applied again, and starts at a
    /// keyframe it asks for. A destination they refuse reads
    /// [`LinkStatus::Failed`] with the reason, and the call succeeds.
    ///
    /// # Errors
    ///
    /// [`RetryError::Ended`] once the session is stopping;
    /// [`RetryError::UnknownDestination`]; [`RetryError::NotFailed`] while
    /// it connects, is live, reconnects or stops; [`RetryError::Spawn`].
    pub fn start_destination(
        &mut self,
        destination: DestinationId,
        resolved: Result<PublishTarget, DestinationError>,
        gate: &TargetGate<'_>,
    ) -> Result<(), RetryError> {
        self.connect_again(destination, resolved, gate, |status| {
            matches!(status, LinkStatus::Stopped | LinkStatus::Failed { .. })
        })
    }
}
