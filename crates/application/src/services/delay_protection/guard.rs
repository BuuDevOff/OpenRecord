//! The leak guard between a cursor and a lane (`TASK.md` 17.6a, ADR-0089
//! § 7, ADR-0224, `docs/architecture/instant-delay.md` § 8.1).
//!
//! The guard holds its own copy of the protection: the boundary `T_a`
//! (the capture time at which the user asked for protection) and the
//! delay `D`. It reads nothing the scheduler or the cursor owns, so a bug
//! there cannot move it. Its rule, checked on every packet:
//!
//! - content captured before `T_a` was already public (it went out live)
//!   and passes;
//! - content captured at or after `T_a` passes only if
//!   `capture + D <= now`, computed as `capture <= now - D` so that no
//!   sum can overflow; a `now - D` that leaves 64 bits refuses;
//! - synthetic content (the emergency slate and its silent audio) holds
//!   no captured media and passes. It is named by a [`SyntheticMark`],
//!   which only a prepared slate hands out, never by a made-up capture
//!   time.
//!
//! A packet that passes comes back as a [`Cleared`] value, which only the
//! guard can make: a lane that takes `Cleared<EncodedPacket>` cannot be
//! fed a packet the guard did not see. A packet refused comes back in a
//! [`Refused`] value with the reason; the guard counts it and keeps the
//! last reason, which the controller reports as a violation and answers
//! with the fallback (17.6b).
//!
//! Raising the delay applies at the command and keeps `T_a`. Lowering it
//! is the user's act and has its own method, which takes a
//! [`LoweringConfirmed`]; lowering to 0 turns protection off. Turning
//! protection on again while it is on never weakens it: the earlier
//! boundary and the longer delay are kept. A destination added while
//! protection is on must get the session's protection, not one whose
//! boundary is its own start: content captured between the two would
//! otherwise pass early.
//!
//! Pure: no clock (the caller gives `now` on the media clock), no thread,
//! no I/O, no allocation.

use openrecord_domain::stream::delay::StreamDelay;
use thiserror::Error;

use crate::services::delay_timeline::splice::release_bound_ns;

/// An active protection: the boundary and the delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActiveProtection {
    boundary_ns: i64,
    delay: StreamDelay,
}

impl ActiveProtection {
    /// Protection from `boundary_ns` (capture time on the media clock, in
    /// nanoseconds) with `delay`.
    ///
    /// # Errors
    ///
    /// [`GuardError::ZeroDelay`] for a delay of 0: that is no protection.
    pub const fn new(boundary_ns: i64, delay: StreamDelay) -> Result<Self, GuardError> {
        if delay.is_off() {
            return Err(GuardError::ZeroDelay);
        }
        Ok(Self { boundary_ns, delay })
    }

    /// The capture time before which content was already public.
    #[must_use]
    pub const fn boundary_ns(self) -> i64 {
        self.boundary_ns
    }

    /// The delay every later capture waits.
    #[must_use]
    pub const fn delay(self) -> StreamDelay {
        self.delay
    }

    /// Whether content captured at `capture_ns` may leave at `now_ns`.
    fn allows(self, capture_ns: i64, now_ns: i64) -> Result<(), RefusalReason> {
        if capture_ns < self.boundary_ns {
            return Ok(());
        }
        match release_bound_ns(now_ns, self.delay) {
            Some(bound) if capture_ns <= bound => Ok(()),
            Some(_) => Err(RefusalReason::TooEarly {
                capture_ns,
                delay: self.delay,
            }),
            None => Err(RefusalReason::ClockOutOfRange { now_ns }),
        }
    }
}

/// Why the guard refused a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum GuardError {
    /// A protection of 0 s: use [`LeakGuard::lower`] to turn it off.
    #[error("a protection needs a delay above 0 s")]
    ZeroDelay,
    /// The command needs protection on.
    #[error("protection is off")]
    NotProtected,
    /// [`LeakGuard::raise`] with a shorter delay: lowering is the user's
    /// act and goes through [`LeakGuard::lower`].
    #[error("{asked} is shorter than the protection's {current}: lowering needs the user's confirmation")]
    NotARaise {
        /// The delay in force.
        current: StreamDelay,
        /// The delay asked.
        asked: StreamDelay,
    },
    /// [`LeakGuard::lower`] with a longer delay: use
    /// [`LeakGuard::raise`].
    #[error("{asked} is longer than the protection's {current}: that is a raise")]
    NotALowering {
        /// The delay in force.
        current: StreamDelay,
        /// The delay asked.
        asked: StreamDelay,
    },
}

/// The user confirmed lowering the delay or returning to live (ADR-0089
/// § 7: lowering is the user's act, behind a confirmation above a
/// threshold). It only marks the call site; the controller makes one
/// where the user's command arrives, never on a fault path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoweringConfirmed(());

impl LoweringConfirmed {
    /// The user's confirmed command to lower the delay.
    #[must_use]
    pub const fn by_user() -> Self {
        Self(())
    }
}

/// Proof that content is synthetic (the emergency slate and its silent
/// audio): no captured media, so it needs no delay. Only
/// [`super::slate::EmergencySlate::mark`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SyntheticMark(());

impl SyntheticMark {
    pub(super) const fn new() -> Self {
        Self(())
    }
}

/// Where a packet's content comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Content from the store, captured at this time on the media clock
    /// (nanoseconds): delayed content, a flashback, a Replay Loop.
    Captured {
        /// Capture time, in nanoseconds.
        capture_ns: i64,
    },
    /// The prepared emergency slate or its silent audio.
    Synthetic(SyntheticMark),
}

/// Why the guard refused a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefusalReason {
    /// Captured at or after the boundary and less than the delay ago.
    TooEarly {
        /// The packet's capture time, in nanoseconds.
        capture_ns: i64,
        /// The delay in force.
        delay: StreamDelay,
    },
    /// `now - delay` leaves 64 bits: nothing can be proved, so nothing
    /// captured after the boundary leaves.
    ClockOutOfRange {
        /// The time given.
        now_ns: i64,
    },
}

/// A packet the guard let through. Only [`LeakGuard::clear`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleared<P> {
    packet: P,
}

impl<P> Cleared<P> {
    /// The packet, to push to the lane.
    #[must_use]
    pub fn into_inner(self) -> P {
        self.packet
    }

    /// The packet, borrowed.
    #[must_use]
    pub const fn get(&self) -> &P {
        &self.packet
    }
}

/// A packet the guard kept back, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused<P> {
    /// The packet, which must not reach the lane.
    pub packet: P,
    /// Why.
    pub reason: RefusalReason,
}

/// What the guard did so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuardCounts {
    /// Packets let through.
    pub cleared: u64,
    /// Packets refused.
    pub refused: u64,
}

/// The leak guard of one protected lane; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeakGuard {
    protection: Option<ActiveProtection>,
    counts: GuardCounts,
    last_refusal: Option<RefusalReason>,
}

impl LeakGuard {
    /// A guard with protection off: everything passes (a destination at
    /// delay 0).
    #[must_use]
    pub const fn unprotected() -> Self {
        Self {
            protection: None,
            counts: GuardCounts {
                cleared: 0,
                refused: 0,
            },
            last_refusal: None,
        }
    }

    /// A guard with `protection` on.
    #[must_use]
    pub const fn protected(protection: ActiveProtection) -> Self {
        let mut guard = Self::unprotected();
        guard.protection = Some(protection);
        guard
    }

    /// The protection in force, `None` when off.
    #[must_use]
    pub const fn protection(&self) -> Option<ActiveProtection> {
        self.protection
    }

    /// Turn protection on with `protection`. When it is already on, the
    /// earlier boundary and the longer delay are kept: a protect command
    /// never weakens the protection.
    pub fn activate(&mut self, protection: ActiveProtection) {
        self.protection = Some(match self.protection {
            None => protection,
            Some(current) => ActiveProtection {
                boundary_ns: current.boundary_ns.min(protection.boundary_ns),
                delay: current.delay.max(protection.delay),
            },
        });
    }

    /// Raise the delay to `delay`, at once, keeping the boundary. The same
    /// delay changes nothing.
    ///
    /// # Errors
    ///
    /// [`GuardError::NotProtected`] when protection is off;
    /// [`GuardError::NotARaise`] for a shorter delay.
    pub fn raise(&mut self, delay: StreamDelay) -> Result<(), GuardError> {
        let current = self.protection.ok_or(GuardError::NotProtected)?;
        if delay < current.delay {
            return Err(GuardError::NotARaise {
                current: current.delay,
                asked: delay,
            });
        }
        self.protection = Some(ActiveProtection { delay, ..current });
        Ok(())
    }

    /// Lower the delay to `delay` on the user's confirmed command; 0 turns
    /// protection off (return to live). The same delay changes nothing.
    ///
    /// # Errors
    ///
    /// [`GuardError::NotProtected`] when protection is off;
    /// [`GuardError::NotALowering`] for a longer delay.
    pub fn lower(
        &mut self,
        delay: StreamDelay,
        _confirmed: LoweringConfirmed,
    ) -> Result<(), GuardError> {
        let current = self.protection.ok_or(GuardError::NotProtected)?;
        if delay > current.delay {
            return Err(GuardError::NotALowering {
                current: current.delay,
                asked: delay,
            });
        }
        self.protection = if delay.is_off() {
            None
        } else {
            Some(ActiveProtection { delay, ..current })
        };
        Ok(())
    }

    /// Check `packet`, whose content comes from `origin`, at `now_ns` on
    /// the media clock: [`Cleared`] when it may go to the lane,
    /// [`Refused`] otherwise.
    ///
    /// # Errors
    ///
    /// [`Refused`] with the packet and the reason.
    pub fn clear<P>(
        &mut self,
        packet: P,
        origin: Origin,
        now_ns: i64,
    ) -> Result<Cleared<P>, Refused<P>> {
        let verdict = match (self.protection, origin) {
            (None, _) | (_, Origin::Synthetic(_)) => Ok(()),
            (Some(protection), Origin::Captured { capture_ns }) => {
                protection.allows(capture_ns, now_ns)
            }
        };
        match verdict {
            Ok(()) => {
                self.counts.cleared += 1;
                Ok(Cleared { packet })
            }
            Err(reason) => {
                self.counts.refused += 1;
                self.last_refusal = Some(reason);
                Err(Refused { packet, reason })
            }
        }
    }

    /// Packets let through and refused so far.
    #[must_use]
    pub const fn counts(&self) -> GuardCounts {
        self.counts
    }

    /// The reason of the last refusal, `None` if none so far.
    #[must_use]
    pub const fn last_refusal(&self) -> Option<RefusalReason> {
        self.last_refusal
    }
}
