//! A lane behind the leak guard (`TASK.md` 17.6a, ADR-0224).
//!
//! [`GuardedLane`] puts a [`LeakGuard`] between the controller and a lane:
//! every protection change the controller makes goes to the guard
//! first, and every packet goes through [`LeakGuard::clear`] before the
//! lane sees it; a refused packet comes back to the controller as
//! [`LaneRefusal::Refused`]. A lowering reaches the guard only from the
//! controller's [`ProtectionChange::Lower`], which the controller sends
//! only for the user's command.
//!
//! The protection ends with the output: [`DelayLane::end`] puts the
//! guard back to unprotected, so that the next stream starts from the
//! protection it is given, not from the longer delay and the earlier
//! boundary of the last one (the guard never weakens an activation on
//! its own).

use crate::services::delay_protection::guard::{
    ActiveProtection, LeakGuard, LoweringConfirmed, Origin,
};

use openrecord_domain::stream::delay::StreamDelay;

use super::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, RetimeStep, RetimeUntil, Segment,
};
use crate::services::delay_cinema::retimer::Retiming;

/// A lane behind a leak guard; see the module documentation.
#[derive(Debug)]
pub struct GuardedLane<L> {
    guard: LeakGuard,
    inner: L,
}

impl<L> GuardedLane<L> {
    /// `inner` behind an unprotected guard.
    #[must_use]
    pub const fn new(inner: L) -> Self {
        Self {
            guard: LeakGuard::unprotected(),
            inner,
        }
    }

    /// The guard.
    #[must_use]
    pub const fn guard(&self) -> &LeakGuard {
        &self.guard
    }

    /// The lane behind the guard.
    #[must_use]
    pub const fn inner(&self) -> &L {
        &self.inner
    }

    /// The lane behind the guard, to change it.
    pub fn inner_mut(&mut self) -> &mut L {
        &mut self.inner
    }
}

impl<P, L: DelayLane<P>> DelayLane<P> for GuardedLane<L> {
    fn protect(&mut self, change: ProtectionChange) {
        let applied = match change {
            ProtectionChange::Activate { boundary_ns, delay } => {
                ActiveProtection::new(boundary_ns, delay).map(|protection| {
                    self.guard.activate(protection);
                })
            }
            ProtectionChange::Raise(delay) => self.guard.raise(delay),
            ProtectionChange::Lower(delay) => self.guard.lower(delay, LoweringConfirmed::by_user()),
        };
        // The controller keeps its protection and the guard's in step; a
        // change the guard refuses leaves the guard as strict as it was.
        debug_assert!(applied.is_ok(), "{change:?}: {applied:?}");
        self.inner.protect(change);
    }

    fn splice(&mut self, segment: Segment) {
        self.inner.splice(segment);
    }

    fn send(
        &mut self,
        packet: P,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (P, LaneRefusal)> {
        match self
            .guard
            .clear(packet, Origin::Captured { capture_ns }, now_ns)
        {
            Ok(cleared) => self
                .inner
                .send(cleared.into_inner(), content, capture_ns, now_ns),
            Err(refused) => Err((refused.packet, LaneRefusal::Refused)),
        }
    }

    fn slate_ready(&self) -> bool {
        self.inner.slate_ready()
    }

    fn slate(&mut self, until_ns: i64) {
        self.inner.slate(until_ns);
    }

    fn clip_ready(&self) -> bool {
        self.inner.clip_ready()
    }

    // What the lane behind makes of stored content it guards itself, by the
    // capture time of the newest content in each packet: this guard never
    // sees those packets.
    fn retime(
        &mut self,
        start: u64,
        until: RetimeUntil,
        retiming: Retiming,
        behind: StreamDelay,
    ) -> bool {
        self.inner.retime(start, until, retiming, behind)
    }

    fn retimed_ready(&self) -> Option<bool> {
        self.inner.retimed_ready()
    }

    fn retimed(&mut self, played_ns: i64, now_ns: i64) -> RetimeStep {
        self.inner.retimed(played_ns, now_ns)
    }

    fn drop_retimed(&mut self) {
        self.inner.drop_retimed();
    }

    fn suspend(&mut self) {
        self.inner.suspend();
    }

    fn end(&mut self) {
        self.guard = LeakGuard::unprotected();
        self.inner.end();
    }
}
