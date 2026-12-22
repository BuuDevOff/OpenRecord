//! Which delay each destination plays (`TASK.md` 17.8a and 17.8b,
//! ADR-0089 § 8, ADR-0235).
//!
//! A [`DelayPlan`] holds the user's choice: one delay for every
//! destination ([`DelayMode::Global`], the synchronized mode) or a delay
//! of each destination's own ([`DelayMode::PerDestination`]), and
//! optionally Competitive Protection, a minimum delay for public
//! destinations. [`DelayPlan::resolve`] says what each destination plays
//! and warns about every public destination left below the minimum.
//!
//! **Public or exempt.** A destination is [`Exposure::Public`] when
//! viewers the user does not choose can watch it: by default every
//! platform of the catalog, self-hosted ones included, and any platform
//! the catalog does not know (fail-closed). Only the custom server is
//! [`Exposure::Exempt`] by default: it may stay at 0. The user may
//! override the exposure per destination (a self-hosted server only
//! friends watch, a public custom server). The local recording is not a
//! destination of the plan: it records live, never delayed (ADR-0089,
//! non-goals). The owner took this default on 2026-12-22 (ADR-0314; it was
//! ADR-0089 open question 8).
//!
//! **Competitive Protection.** With a minimum `m`, a public destination
//! asked below `m` plays `m` ([`MinimumNote::Raised`]), unless the user
//! allowed that destination below the minimum: it then plays what was
//! asked and the plan warns ([`MinimumNote::BelowMinimum`]). Exempt
//! destinations are never raised nor warned about.
//!
//! **Synchronized mode.** Every destination plays one delay. When the
//! minimum raises a public destination, the whole plan is raised with it,
//! so the destinations stay in step; only when every public destination
//! is allowed below the minimum does the plan keep the asked delay, and
//! then it warns for each.
//!
//! Pure: no clock, no I/O.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};
use openrecord_domain::stream::delay::StreamDelay;

use crate::ports::preferences::is_large_drop;

/// Whether viewers the user does not choose can watch a destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Exposure {
    /// A public platform: Competitive Protection applies.
    Public,
    /// A server only viewers the user chose can watch: it may stay at 0.
    Exempt,
}

impl Exposure {
    /// The default for `platform`: exempt for the custom server, public
    /// for every catalog platform and for an id the catalog does not
    /// know.
    #[must_use]
    pub fn of_platform(platform: &PlatformId) -> Self {
        match platform::find(platform) {
            Some(info) if info.is_custom() => Self::Exempt,
            _ => Self::Public,
        }
    }
}

/// How the destinations' delays are chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelayMode {
    /// One delay for every destination, kept in step.
    Global(StreamDelay),
    /// Each destination plays its own [`DestinationDelay::delay`].
    PerDestination,
}

/// One destination in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DestinationDelay {
    /// The destination.
    pub destination: DestinationId,
    /// Whether it is public.
    pub exposure: Exposure,
    /// Its own delay, played in [`DelayMode::PerDestination`].
    pub delay: StreamDelay,
    /// The user allowed it below the Competitive Protection minimum: it
    /// is warned about instead of raised.
    pub below_minimum_allowed: bool,
}

impl DestinationDelay {
    /// `destination` on `platform`, with the platform's default exposure,
    /// its own delay `delay` and the minimum enforced.
    #[must_use]
    pub fn new(destination: DestinationId, platform: &PlatformId, delay: StreamDelay) -> Self {
        Self {
            destination,
            exposure: Exposure::of_platform(platform),
            delay,
            below_minimum_allowed: false,
        }
    }
}

/// What Competitive Protection did to a destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MinimumNote {
    /// Asked below the minimum; plays the minimum.
    Raised {
        /// The minimum.
        minimum: StreamDelay,
    },
    /// Plays below the minimum because the user allowed it: a warning.
    BelowMinimum {
        /// The minimum.
        minimum: StreamDelay,
    },
}

/// What a destination plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResolvedDelay {
    /// The destination.
    pub destination: DestinationId,
    /// Whether it is public.
    pub exposure: Exposure,
    /// The delay the mode gives it.
    pub asked: StreamDelay,
    /// The delay it plays.
    pub target: StreamDelay,
    /// What Competitive Protection did, if anything.
    pub note: Option<MinimumNote>,
}

impl ResolvedDelay {
    /// Whether this destination is public and below the minimum: the
    /// warning to show.
    #[must_use]
    pub fn warns(&self) -> bool {
        matches!(self.note, Some(MinimumNote::BelowMinimum { .. }))
    }
}

/// A change of one destination's delay between two resolved plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TargetChange {
    /// The destination.
    pub destination: DestinationId,
    /// The delay it played.
    pub from: StreamDelay,
    /// The delay it is to play.
    pub to: StreamDelay,
    /// Whether the change is a large drop in protection, which the
    /// user may have to confirm ([`is_large_drop`]).
    pub large_drop: bool,
}

/// What every destination of a plan plays.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedPlan {
    /// Each destination, in the plan's order.
    pub delays: Vec<ResolvedDelay>,
}

impl ResolvedPlan {
    /// What `destination` plays.
    #[must_use]
    pub fn of(&self, destination: DestinationId) -> Option<&ResolvedDelay> {
        self.delays
            .iter()
            .find(|resolved| resolved.destination == destination)
    }

    /// The public destinations left below the minimum.
    pub fn warnings(&self) -> impl Iterator<Item = &ResolvedDelay> {
        self.delays.iter().filter(|resolved| resolved.warns())
    }

    /// Whether every destination plays the same delay.
    #[must_use]
    pub fn synchronized(&self) -> bool {
        self.delays
            .windows(2)
            .all(|pair| pair[0].target == pair[1].target)
    }

    /// What changes from `previous` to this plan, for the destinations of
    /// both, in this plan's order. A destination only in this plan is not
    /// a change: it starts at its target.
    #[must_use]
    pub fn changes_from(&self, previous: &Self) -> Vec<TargetChange> {
        self.delays
            .iter()
            .filter_map(|now| {
                let before = previous.of(now.destination)?;
                (before.target != now.target).then(|| TargetChange {
                    destination: now.destination,
                    from: before.target,
                    to: now.target,
                    large_drop: is_large_drop(before.target, now.target),
                })
            })
            .collect()
    }
}

/// The user's choice of delays; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DelayPlan {
    /// Global or per destination.
    pub mode: DelayMode,
    /// The Competitive Protection minimum; `None` (or 0) when off.
    pub minimum: Option<StreamDelay>,
    /// The destinations, in order.
    pub destinations: Vec<DestinationDelay>,
}

impl DelayPlan {
    /// The minimum in force: `None` when off or 0.
    fn minimum_in_force(&self) -> Option<StreamDelay> {
        self.minimum.filter(|minimum| !minimum.is_off())
    }

    /// What every destination plays; see the module documentation.
    #[must_use]
    pub fn resolve(&self) -> ResolvedPlan {
        let minimum = self.minimum_in_force();
        let delays = match self.mode {
            DelayMode::Global(asked) => {
                // Raised for everyone when one public destination must be.
                let raise = minimum.filter(|&minimum| {
                    asked < minimum
                        && self.destinations.iter().any(|destination| {
                            destination.exposure == Exposure::Public
                                && !destination.below_minimum_allowed
                        })
                });
                let target = raise.unwrap_or(asked);
                self.destinations
                    .iter()
                    .map(|destination| {
                        let note = match (destination.exposure, minimum) {
                            (Exposure::Public, Some(minimum)) if asked < minimum => {
                                Some(if target >= minimum {
                                    MinimumNote::Raised { minimum }
                                } else {
                                    MinimumNote::BelowMinimum { minimum }
                                })
                            }
                            _ => None,
                        };
                        ResolvedDelay {
                            destination: destination.destination,
                            exposure: destination.exposure,
                            asked,
                            target,
                            note,
                        }
                    })
                    .collect()
            }
            DelayMode::PerDestination => self
                .destinations
                .iter()
                .map(|destination| {
                    let asked = destination.delay;
                    let (target, note) = match (destination.exposure, minimum) {
                        (Exposure::Public, Some(minimum)) if asked < minimum => {
                            if destination.below_minimum_allowed {
                                (asked, Some(MinimumNote::BelowMinimum { minimum }))
                            } else {
                                (minimum, Some(MinimumNote::Raised { minimum }))
                            }
                        }
                        _ => (asked, None),
                    };
                    ResolvedDelay {
                        destination: destination.destination,
                        exposure: destination.exposure,
                        asked,
                        target,
                        note,
                    }
                })
                .collect(),
        };
        ResolvedPlan { delays }
    }
}
