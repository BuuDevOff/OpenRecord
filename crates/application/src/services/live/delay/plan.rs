//! The delay each destination of a stream plays (TASK.md 17.8a, 17.8b;
//! ADR-0235, ADR-0282): the saved settings and the destinations Go Live
//! starts, made into a [`DelayPlan`] and resolved.
//!
//! - **Synchronized or per destination.** Every destination plays the
//!   saved target, or the delay saved for it
//!   ([`DelayPlanPreferences::asked`]).
//! - **Competitive Protection.** A public destination asked below the
//!   minimum plays the minimum, unless the user allowed it below: it then
//!   plays what was asked and its readout carries the warning.
//! - **Public or exempt.** By the destination's platform
//!   ([`Exposure::of_platform`]): only the custom server is exempt. A
//!   destination whose target could not be read counts as public.
//! - **The relay.** It forwards to every enabled channel, so it is public
//!   and plays the longest delay any destination could ask
//!   ([`DelayPlanPreferences::longest`]).
//!
//! Pure: no clock, no I/O.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;

use crate::ports::preferences::{DelayPlanPreferences, DelayPreferences};
use crate::services::delay_multistream::{
    DelayMode, DelayPlan, DestinationDelay, Exposure, ResolvedPlan,
};

/// One destination a stream starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamedDestination {
    /// The destination.
    pub destination: DestinationId,
    /// Whether it is public.
    pub exposure: Exposure,
    /// It is the relay, which forwards to every enabled channel.
    pub relay: bool,
}

/// What every destination of `destinations` plays under `settings` and
/// `plan`; see the module documentation.
#[must_use]
pub fn resolve(
    settings: &DelayPreferences,
    plan: &DelayPlanPreferences,
    destinations: &[StreamedDestination],
) -> ResolvedPlan {
    let longest = plan.longest(settings.target);
    DelayPlan {
        mode: if plan.per_destination {
            DelayMode::PerDestination
        } else {
            DelayMode::Global(settings.target)
        },
        minimum: (!plan.minimum.is_off()).then_some(plan.minimum),
        destinations: destinations
            .iter()
            .map(|streamed| {
                let id = streamed.destination;
                DestinationDelay {
                    destination: id,
                    exposure: if streamed.relay {
                        Exposure::Public
                    } else {
                        streamed.exposure
                    },
                    delay: if streamed.relay {
                        longest
                    } else {
                        plan.asked(id, settings.target)
                    },
                    below_minimum_allowed: !streamed.relay && plan.below_minimum_allowed(id),
                }
            })
            .collect(),
    }
    .resolve()
}

/// The longest delay of `plan`; [`StreamDelay::OFF`] when every
/// destination streams live.
#[must_use]
pub fn longest(plan: &ResolvedPlan) -> StreamDelay {
    plan.delays
        .iter()
        .map(|resolved| resolved.target)
        .max()
        .unwrap_or(StreamDelay::OFF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::preferences::DestinationDelaySetting;
    use crate::services::delay_multistream::MinimumNote;

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    fn id(raw: u64) -> DestinationId {
        DestinationId::from_raw(raw)
    }

    fn streamed(raw: u64, exposure: Exposure) -> StreamedDestination {
        StreamedDestination {
            destination: id(raw),
            exposure,
            relay: false,
        }
    }

    fn target(seconds: u32) -> DelayPreferences {
        DelayPreferences {
            target: delay(seconds),
            ..DelayPreferences::DEFAULT
        }
    }

    #[test]
    fn without_a_plan_every_destination_plays_the_target() {
        let resolved = resolve(
            &target(30),
            &DelayPlanPreferences::DEFAULT,
            &[streamed(1, Exposure::Public), streamed(2, Exposure::Exempt)],
        );
        assert!(resolved.delays.iter().all(|d| d.target == delay(30)));
        assert_eq!(longest(&resolved), delay(30));
        let off = resolve(
            &target(0),
            &DelayPlanPreferences::DEFAULT,
            &[streamed(1, Exposure::Public)],
        );
        assert_eq!(longest(&off), StreamDelay::OFF);
    }

    #[test]
    fn the_minimum_raises_public_destinations_and_leaves_the_custom_server() {
        let plan = DelayPlanPreferences {
            per_destination: true,
            minimum: delay(120),
            destinations: vec![
                DestinationDelaySetting {
                    destination: id(1),
                    delay: delay(10),
                    below_minimum_allowed: false,
                },
                DestinationDelaySetting {
                    destination: id(2),
                    delay: delay(5),
                    below_minimum_allowed: true,
                },
            ],
        };
        let resolved = resolve(
            &target(0),
            &plan,
            &[
                streamed(1, Exposure::Public),
                streamed(2, Exposure::Public),
                streamed(3, Exposure::Exempt),
            ],
        );
        let of = |raw| *resolved.of(id(raw)).unwrap();
        assert_eq!(of(1).target, delay(120));
        assert_eq!(
            of(1).note,
            Some(MinimumNote::Raised {
                minimum: delay(120)
            })
        );
        assert_eq!(of(2).target, delay(5));
        assert!(of(2).warns());
        assert_eq!(of(3).target, StreamDelay::OFF);
        assert_eq!(of(3).note, None);
        assert_eq!(longest(&resolved), delay(120));
    }

    #[test]
    fn the_relay_is_public_and_plays_the_longest_delay_asked() {
        let mut plan = DelayPlanPreferences {
            per_destination: true,
            ..DelayPlanPreferences::DEFAULT
        };
        plan.set(DestinationDelaySetting {
            destination: id(4),
            delay: delay(300),
            below_minimum_allowed: true,
        });
        let relay = StreamedDestination {
            destination: id(9),
            exposure: Exposure::Exempt,
            relay: true,
        };
        let resolved = resolve(&target(0), &plan, &[relay]);
        assert_eq!(resolved.delays[0].target, delay(300));
        assert_eq!(resolved.delays[0].exposure, Exposure::Public);
    }
}
