//! The leak guard in front of every delayed lane of a stream, and the
//! fail-closed order when a lane's delayed data cannot be used (TASK.md
//! 17.6a and 17.6b, ADR-0282; spec § 8.1 and § 8.2).
//!
//! [`DelayPumps`](super::pumps::DelayPumps) wraps each lane it is given
//! in a [`ProtectedLane`] before any feed is made, so nothing a cursor
//! reads reaches a destination without passing a [`LeakGuard`]:
//!
//! - **Its own protection.** The guard holds the stream's delay and a
//!   boundary before anything the store can hold: no content of this
//!   stream went out live, so every packet waits the delay.
//! - **Its own clock.** The guard reads the media clock itself when a
//!   packet arrives. It never takes the scheduler's `now`, so a scheduler
//!   that runs ahead, or a feed that releases too early, cannot move it.
//! - **No capture time, no packet.** A packet offered through
//!   [`FedLane::push`], which carries no capture time, proves nothing and
//!   is refused.
//!
//! A refusal, like every fault that leaves the delayed data unusable,
//! goes through [`fallback::decide`]. Neither a flashback nor the
//! emergency slate is prepared on this path ([`FLASHBACK`], [`SLATE`]),
//! so the order ends in [`FallbackAction::Suspend`]: the lane gets
//! nothing more until the stream stops. There is no way back to live.

#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::MediaClock;
use tracing::warn;

use crate::ports::streaming::StreamPacket;
use crate::services::delay_protection::fallback::{
    self, DelayedData, FallbackAction, FallbackPolicy, Fault, Flashback, SlateState,
};
use crate::services::delay_protection::guard::{
    ActiveProtection, GuardCounts, GuardError, LeakGuard, Origin,
};
use crate::services::delay_timeline::feed::FedLane;

/// Whether a flashback can fill in on this path: Smart Flashback is not
/// played by the delay scheduler, so never.
pub const FLASHBACK: Flashback = Flashback::NotAllowed;

/// The emergency slate on this path: not prepared, as no encoder of the
/// app draws it yet.
pub const SLATE: SlateState = SlateState::NotPrepared;

/// What the lane does after `fault`, in the order of spec § 8.2.
#[must_use]
pub const fn fall_back(fault: Fault) -> FallbackAction {
    fallback::decide(
        DelayedData::Unusable(fault),
        FLASHBACK,
        SLATE,
        FallbackPolicy {
            own_sequence_header_allowed: false,
        },
    )
    .action
}

#[derive(Debug)]
struct Gate {
    guard: LeakGuard,
    /// The fault that suspended the lane.
    suspended: Option<Fault>,
    /// Packets not offered to the lane since it was suspended.
    withheld: u64,
}

/// A lane behind the leak guard; see the module documentation.
pub struct ProtectedLane<L> {
    lane: L,
    clock: Arc<dyn MediaClock>,
    gate: Mutex<Gate>,
}

impl<L> fmt::Debug for ProtectedLane<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtectedLane")
            .field("gate", &*self.lock())
            .finish_non_exhaustive()
    }
}

impl<L> ProtectedLane<L> {
    /// `lane`, protected by `delay` from before anything stored, read
    /// against `clock`, the media clock the capture stamps frames on.
    ///
    /// # Errors
    ///
    /// [`GuardError::ZeroDelay`] for a delay of 0: that is no protection,
    /// and a lane at 0 is not fed by a cursor.
    pub fn new(
        lane: L,
        delay: StreamDelay,
        clock: Arc<dyn MediaClock>,
    ) -> Result<Self, GuardError> {
        let protection = ActiveProtection::new(i64::MIN, delay)?;
        Ok(Self {
            lane,
            clock,
            gate: Mutex::new(Gate {
                guard: LeakGuard::protected(protection),
                suspended: None,
                withheld: 0,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Gate> {
        // Every critical section leaves a valid gate before anything that
        // can panic.
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The lane behind the guard.
    #[must_use]
    pub const fn lane(&self) -> &L {
        &self.lane
    }

    /// The fault that suspended the lane, `None` while it plays.
    #[must_use]
    pub fn suspended(&self) -> Option<Fault> {
        self.lock().suspended
    }

    /// Packets the guard let through and refused so far.
    #[must_use]
    pub fn counts(&self) -> GuardCounts {
        self.lock().guard.counts()
    }

    /// Packets not offered to the lane since it was suspended.
    #[must_use]
    pub fn withheld(&self) -> u64 {
        self.lock().withheld
    }

    /// The delayed data of the lane cannot be used because of `fault`:
    /// take the fallback of spec § 8.2. Returns what the lane does.
    pub fn fault(&self, fault: Fault) -> FallbackAction {
        Self::fall_back_on(&mut self.lock(), fault)
    }

    fn fall_back_on(gate: &mut Gate, fault: Fault) -> FallbackAction {
        let action = fall_back(fault);
        if action == FallbackAction::Suspend && gate.suspended.is_none() {
            warn!(
                ?fault,
                "a delayed channel is suspended: nothing more is sent to it"
            );
            gate.suspended = Some(fault);
        }
        action
    }
}

impl<L: FedLane> FedLane for ProtectedLane<L> {
    /// Without a capture time nothing can be proved: refused.
    fn push(&self, _packet: StreamPacket) {
        let mut gate = self.lock();
        gate.withheld += 1;
        Self::fall_back_on(&mut gate, Fault::GuardRefused);
    }

    fn push_captured(&self, packet: StreamPacket, capture_ns: i64) {
        let mut gate = self.lock();
        if gate.suspended.is_some() {
            gate.withheld += 1;
            return;
        }
        // A clock past 64 bits of nanoseconds proves nothing: given the
        // earliest time, the guard cannot compute `now - D` and refuses.
        let now_ns = self.clock.now().as_nanos().unwrap_or(i64::MIN);
        match gate
            .guard
            .clear(packet, Origin::Captured { capture_ns }, now_ns)
        {
            Ok(cleared) => self.lane.push_captured(cleared.into_inner(), capture_ns),
            Err(refused) => {
                warn!(reason = ?refused.reason, "the leak guard refused a delayed packet");
                Self::fall_back_on(&mut gate, Fault::GuardRefused);
            }
        }
    }

    fn wants_seek(&self) -> bool {
        self.lane.wants_seek()
    }
}
