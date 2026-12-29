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
//! - **Public or exempt.** As the user said for that destination
//!   ([`DelayPlanPreferences::protected`], ADR-0314), else by its platform
//!   ([`Exposure::of_platform`]): only the custom server is exempt. A
//!   destination whose target could not be read counts as public.
//! - **The relay.** It forwards to every enabled channel, so it is public
//!   and plays the longest delay any destination could ask
//!   ([`DelayPlanPreferences::longest`]).
//! - **One channel at a time.** The first delay set on one channel gives
//!   every channel its own ([`with_own_delay`], ADR-0420), so that none
//!   plays less than before.
//!
//! Pure: no clock, no I/O.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;

use crate::ports::preferences::{DelayPlanPreferences, DelayPreferences, DestinationDelaySetting};
use crate::services::delay_multistream::{
    DelayMode, DelayPlan, DestinationDelay, Exposure, ResolvedDelay, ResolvedPlan,
};

/// One destination a stream starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StreamedDestination {
    /// The destination.
    pub destination: DestinationId,
    /// Whether it is public, by its platform.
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
                        exposure(plan, id, streamed.exposure)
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

/// One channel the user has, whether Go Live starts it or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Channel {
    /// The channel, as a stream starts it.
    pub streamed: StreamedDestination,
    /// It is on: Go Live starts it.
    pub enabled: bool,
}

/// What each of `channels` plays in the next stream, in their order: one
/// that is off as if it were turned on beside those that are.
#[must_use]
pub fn next_stream(
    settings: &DelayPreferences,
    plan: &DelayPlanPreferences,
    channels: &[Channel],
) -> Vec<ResolvedDelay> {
    channels
        .iter()
        .filter_map(|channel| {
            let started: Vec<StreamedDestination> = channels
                .iter()
                .filter(|other| other.enabled || other.streamed == channel.streamed)
                .map(|other| other.streamed)
                .collect();
            resolve(settings, plan, &started)
                .of(channel.streamed.destination)
                .copied()
        })
        .collect()
}

/// `plan` with `delay` as the delay of `destination`, each of `channels`
/// having its own (ADR-0420). When they shared one, each starts from the
/// delay it is asked now; one raised only to stay in step with the others
/// keeps the delay it plays. What is kept beside a delay stays. `None` when
/// a plan cannot keep that many channels.
#[must_use]
pub fn with_own_delay(
    settings: &DelayPreferences,
    plan: &DelayPlanPreferences,
    channels: &[Channel],
    destination: DestinationId,
    delay: StreamDelay,
) -> Option<DelayPlanPreferences> {
    let mut next = plan.clone();
    if !plan.per_destination {
        next.per_destination = true;
        next.destinations.retain(|setting| {
            channels
                .iter()
                .any(|channel| channel.streamed.destination == setting.destination)
        });
        let now = next_stream(settings, plan, channels);
        for played in &now {
            keep(&mut next, played.destination, played.asked)?;
        }
        let then = next_stream(settings, &next, channels);
        for (now, then) in now.iter().zip(then) {
            if then.target < now.target {
                keep(&mut next, now.destination, now.target)?;
            }
        }
    }
    keep(&mut next, destination, delay)?;
    Some(next)
}

/// Keep `delay` as the delay of `destination` in `plan`; `None` when it is
/// full. No delay is what a channel without a setting has.
fn keep(
    plan: &mut DelayPlanPreferences,
    destination: DestinationId,
    delay: StreamDelay,
) -> Option<()> {
    let kept = plan.setting(destination).copied();
    if kept.is_none() && delay.is_off() {
        return Some(());
    }
    plan.set(DestinationDelaySetting {
        delay,
        ..kept.unwrap_or(DestinationDelaySetting::unset(destination))
    })
    .then_some(())
}

/// Whether Competitive Protection covers `destination` under `plan`: as
/// the user said, else as its platform says.
#[must_use]
pub fn exposure(
    plan: &DelayPlanPreferences,
    destination: DestinationId,
    of_platform: Exposure,
) -> Exposure {
    match plan.protected(destination) {
        Some(true) => Exposure::Public,
        Some(false) => Exposure::Exempt,
        None => of_platform,
    }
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
                    delay: delay(10),
                    ..DestinationDelaySetting::unset(id(1))
                },
                DestinationDelaySetting {
                    destination: id(2),
                    delay: delay(5),
                    below_minimum_allowed: true,
                    protected: None,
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
    fn the_users_word_on_a_destination_goes_before_its_platforms() {
        let mut plan = DelayPlanPreferences {
            minimum: delay(120),
            ..DelayPlanPreferences::DEFAULT
        };
        let destinations = [streamed(1, Exposure::Public), streamed(2, Exposure::Exempt)];
        let played = |plan: &DelayPlanPreferences| {
            let resolved = resolve(&target(0), plan, &destinations);
            [1, 2].map(|raw| resolved.of(id(raw)).unwrap().exposure)
        };
        assert_eq!(played(&plan), [Exposure::Public, Exposure::Exempt]);
        // A self-hosted channel only friends watch, and a custom server
        // anyone does.
        for (raw, protected) in [(1, false), (2, true)] {
            plan.set(DestinationDelaySetting {
                protected: Some(protected),
                ..DestinationDelaySetting::unset(id(raw))
            });
        }
        assert_eq!(played(&plan), [Exposure::Exempt, Exposure::Public]);
        plan.per_destination = true;
        let resolved = resolve(&target(0), &plan, &destinations);
        assert_eq!(resolved.of(id(1)).unwrap().target, StreamDelay::OFF);
        assert_eq!(resolved.of(id(2)).unwrap().target, delay(120));
    }

    fn on(streamed: StreamedDestination) -> Channel {
        Channel {
            streamed,
            enabled: true,
        }
    }

    #[test]
    fn separate_delays_start_from_what_each_channel_is_asked_now() {
        // What was kept from an earlier time is not what is asked now.
        let mut plan = DelayPlanPreferences::DEFAULT;
        plan.set(DestinationDelaySetting {
            delay: delay(5),
            protected: Some(false),
            ..DestinationDelaySetting::unset(id(2))
        });
        plan.set(DestinationDelaySetting::unset(id(9)));
        let channels = [
            on(streamed(1, Exposure::Public)),
            on(streamed(2, Exposure::Public)),
            Channel {
                streamed: streamed(3, Exposure::Exempt),
                enabled: false,
            },
        ];
        let next = with_own_delay(&target(90), &plan, &channels, id(1), delay(300)).unwrap();
        assert!(next.per_destination);
        let own = |raw| next.asked(id(raw), StreamDelay::OFF);
        assert_eq!([own(1), own(2), own(3)], [delay(300), delay(90), delay(90)]);
        assert_eq!(
            next.protected(id(2)),
            Some(false),
            "what else is kept stays"
        );
        assert_eq!(next.setting(id(9)), None, "a channel that is gone");
        // The next one changes nothing but its own.
        let again = with_own_delay(&target(90), &next, &channels, id(2), delay(0)).unwrap();
        assert_eq!(again.asked(id(1), StreamDelay::OFF), delay(300));
        assert_eq!(again.asked(id(2), StreamDelay::OFF), StreamDelay::OFF);
        assert_eq!(again.asked(id(3), StreamDelay::OFF), delay(90));
    }

    #[test]
    fn a_channel_raised_to_stay_in_step_keeps_the_delay_it_plays() {
        let mut plan = DelayPlanPreferences {
            minimum: delay(120),
            ..DelayPlanPreferences::DEFAULT
        };
        plan.set(DestinationDelaySetting {
            below_minimum_allowed: true,
            ..DestinationDelaySetting::unset(id(3))
        });
        let channels = [1, 2, 3].map(|raw| {
            let exposure = if raw == 2 {
                Exposure::Exempt
            } else {
                Exposure::Public
            };
            on(streamed(raw, exposure))
        });
        let before = next_stream(&target(10), &plan, &channels);
        assert!(before.iter().all(|played| played.target == delay(120)));
        let next = with_own_delay(&target(10), &plan, &channels, id(4), delay(0)).unwrap();
        let after = next_stream(&target(10), &next, &channels);
        assert!(after.iter().all(|played| played.target == delay(120)));
        // The one the minimum raises keeps what it is asked.
        assert_eq!(after[0].asked, delay(10));
    }

    #[test]
    fn more_channels_than_a_plan_keeps_are_refused_not_left_without_a_delay() {
        let channels: Vec<Channel> = (1..=65)
            .map(|raw| on(streamed(raw, Exposure::Public)))
            .collect();
        let plan = DelayPlanPreferences::DEFAULT;
        let own = |seconds| with_own_delay(&target(seconds), &plan, &channels, id(1), delay(30));
        assert_eq!(own(60), None);
        assert!(own(0).is_some(), "no delay needs no setting");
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
            protected: None,
        });
        // The user cannot take the relay out: it feeds every channel.
        plan.set(DestinationDelaySetting {
            protected: Some(false),
            ..DestinationDelaySetting::unset(id(9))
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
