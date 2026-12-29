//! Which delay each destination plays, kept with the preferences
//! (`TASK.md` 17.8a, 17.8b; ADR-0235, ADR-0282): one delay for every
//! destination or one each, and Competitive Protection, a minimum delay
//! for public destinations.
//!
//! In the synchronized mode every destination plays the target of
//! [`DelayPreferences`](super::DelayPreferences); with
//! [`DelayPlanPreferences::per_destination`] each plays the delay kept
//! for it here, 0 when none is kept. A destination the user allowed
//! below the minimum is warned about instead of raised, in either mode.
//! Every delay is a [`StreamDelay`], so a whole number of seconds from 0
//! to 1200 by construction.

use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;

/// The most destinations a plan keeps a setting for.
pub const MAX_DESTINATION_DELAYS: usize = 64;

/// What the user set for one destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DestinationDelaySetting {
    /// The destination.
    pub destination: DestinationId,
    /// Its own delay, played when each destination has its own.
    pub delay: StreamDelay,
    /// The user allowed it below the Competitive Protection minimum: it
    /// plays what was asked and is warned about.
    pub below_minimum_allowed: bool,
    /// Whether Competitive Protection covers it, when the user said so
    /// (ADR-0314). `None` follows its platform: every platform of the
    /// catalog is covered, self-hosted ones included, and only the custom
    /// server is not.
    pub protected: Option<bool>,
}

impl DestinationDelaySetting {
    /// `destination` with nothing set: no delay of its own, kept to the
    /// minimum when its platform is covered.
    #[must_use]
    pub const fn unset(destination: DestinationId) -> Self {
        Self {
            destination,
            delay: StreamDelay::OFF,
            below_minimum_allowed: false,
            protected: None,
        }
    }
}

/// Which delay each destination plays; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DelayPlanPreferences {
    /// Each destination plays its own delay rather than the one target.
    pub per_destination: bool,
    /// The Competitive Protection minimum; [`StreamDelay::OFF`] when off.
    pub minimum: StreamDelay,
    /// The destinations the user set something for, in the order set.
    pub destinations: Vec<DestinationDelaySetting>,
}

impl DelayPlanPreferences {
    /// One delay for every destination, no minimum, nothing set per
    /// destination.
    pub const DEFAULT: Self = Self {
        per_destination: false,
        minimum: StreamDelay::OFF,
        destinations: Vec::new(),
    };

    /// Whether the plan fits: at most [`MAX_DESTINATION_DELAYS`]
    /// destinations, none twice.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.destinations.len() <= MAX_DESTINATION_DELAYS
            && self
                .destinations
                .iter()
                .enumerate()
                .all(|(index, setting)| {
                    self.destinations[..index]
                        .iter()
                        .all(|earlier| earlier.destination != setting.destination)
                })
    }

    /// What the user set for `destination`, if anything.
    #[must_use]
    pub fn setting(&self, destination: DestinationId) -> Option<&DestinationDelaySetting> {
        self.destinations
            .iter()
            .find(|setting| setting.destination == destination)
    }

    /// The delay `destination` asks for: its own with
    /// [`Self::per_destination`] (0 when none is set), `target` otherwise.
    #[must_use]
    pub fn asked(&self, destination: DestinationId, target: StreamDelay) -> StreamDelay {
        if self.per_destination {
            self.setting(destination)
                .map_or(StreamDelay::OFF, |setting| setting.delay)
        } else {
            target
        }
    }

    /// Whether `destination` may play below the minimum.
    #[must_use]
    pub fn below_minimum_allowed(&self, destination: DestinationId) -> bool {
        self.setting(destination)
            .is_some_and(|setting| setting.below_minimum_allowed)
    }

    /// Whether Competitive Protection covers `destination`, when the user
    /// said so; `None` follows its platform.
    #[must_use]
    pub fn protected(&self, destination: DestinationId) -> Option<bool> {
        self.setting(destination)?.protected
    }

    /// The longest delay any destination could play with `target` as the
    /// one target: the delay the storage is sized and checked for before
    /// the destinations are known. [`StreamDelay::OFF`] when none can be
    /// delayed.
    #[must_use]
    pub fn longest(&self, target: StreamDelay) -> StreamDelay {
        let asked = if self.per_destination {
            self.destinations
                .iter()
                .map(|setting| setting.delay)
                .max()
                .unwrap_or(StreamDelay::OFF)
        } else {
            target
        };
        asked.max(self.minimum)
    }

    /// Keep `setting`, in place of what was set for its destination.
    /// Returns `false`, changing nothing, when the plan already holds
    /// [`MAX_DESTINATION_DELAYS`] other destinations.
    pub fn set(&mut self, setting: DestinationDelaySetting) -> bool {
        if let Some(kept) = self
            .destinations
            .iter_mut()
            .find(|kept| kept.destination == setting.destination)
        {
            *kept = setting;
            return true;
        }
        if self.destinations.len() >= MAX_DESTINATION_DELAYS {
            return false;
        }
        self.destinations.push(setting);
        true
    }

    /// This plan with what changed from `before` to `after`, the rest as it
    /// is here: a page that showed `before` for a while saves its change
    /// without undoing what was saved elsewhere meanwhile.
    #[must_use]
    pub fn with_edit(&self, before: &Self, after: &Self) -> Self {
        let mut next = self.clone();
        if after.per_destination != before.per_destination {
            next.per_destination = after.per_destination;
        }
        if after.minimum != before.minimum {
            next.minimum = after.minimum;
        }
        for removed in &before.destinations {
            if after.setting(removed.destination).is_none() {
                next.forget(removed.destination);
            }
        }
        for changed in &after.destinations {
            let unset = DestinationDelaySetting::unset(changed.destination);
            let was = before.setting(changed.destination).unwrap_or(&unset);
            if was == changed {
                continue;
            }
            let mut kept = *self.setting(changed.destination).unwrap_or(&unset);
            if changed.delay != was.delay {
                kept.delay = changed.delay;
            }
            if changed.below_minimum_allowed != was.below_minimum_allowed {
                kept.below_minimum_allowed = changed.below_minimum_allowed;
            }
            if changed.protected != was.protected {
                kept.protected = changed.protected;
            }
            next.set(kept);
        }
        next
    }

    /// Drop what was set for `destination`. Returns whether anything was.
    pub fn forget(&mut self, destination: DestinationId) -> bool {
        let before = self.destinations.len();
        self.destinations
            .retain(|kept| kept.destination != destination);
        self.destinations.len() != before
    }
}

impl Default for DelayPlanPreferences {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delay(seconds: u32) -> StreamDelay {
        StreamDelay::from_seconds(seconds).unwrap()
    }

    fn setting(id: u64, seconds: u32) -> DestinationDelaySetting {
        DestinationDelaySetting {
            delay: delay(seconds),
            ..DestinationDelaySetting::unset(DestinationId::from_raw(id))
        }
    }

    #[test]
    fn the_synchronized_mode_gives_every_destination_the_target() {
        let mut plan = DelayPlanPreferences::default();
        plan.set(setting(1, 300));
        let id = DestinationId::from_raw(1);
        assert_eq!(plan.asked(id, delay(30)), delay(30));
        assert_eq!(plan.asked(DestinationId::from_raw(2), delay(30)), delay(30));
        assert_eq!(plan.longest(delay(30)), delay(30));
        assert_eq!(plan.longest(StreamDelay::OFF), StreamDelay::OFF);
    }

    #[test]
    fn each_destination_plays_its_own_and_an_unset_one_none() {
        let mut plan = DelayPlanPreferences {
            per_destination: true,
            ..DelayPlanPreferences::DEFAULT
        };
        plan.set(setting(1, 300));
        plan.set(setting(2, 15));
        assert_eq!(
            plan.asked(DestinationId::from_raw(1), delay(30)),
            delay(300)
        );
        assert_eq!(
            plan.asked(DestinationId::from_raw(3), delay(30)),
            StreamDelay::OFF
        );
        assert_eq!(plan.longest(delay(30)), delay(300));
    }

    #[test]
    fn an_edit_of_an_older_plan_keeps_what_was_saved_since() {
        let id = DestinationId::from_raw;
        let mut before = DelayPlanPreferences {
            per_destination: true,
            ..DelayPlanPreferences::DEFAULT
        };
        before.set(setting(1, 10));
        before.set(setting(9, 10));
        // Meanwhile: one delay for all again, and another one for channel 1.
        let mut now = before.clone();
        now.per_destination = false;
        now.set(setting(1, 300));
        now.set(setting(2, 60));
        // The page: channel 1 allowed below a minimum, channel 9 gone.
        let mut after = before.clone();
        after.minimum = delay(120);
        after.forget(id(9));
        after.set(DestinationDelaySetting {
            below_minimum_allowed: true,
            ..setting(1, 10)
        });
        let saved = now.with_edit(&before, &after);
        assert!(!saved.per_destination);
        assert_eq!(saved.minimum, delay(120));
        assert_eq!(saved.setting(id(1)).unwrap().delay, delay(300));
        assert!(saved.below_minimum_allowed(id(1)));
        assert_eq!(saved.setting(id(2)), now.setting(id(2)));
        assert_eq!(saved.setting(id(9)), None);
        assert_eq!(before.with_edit(&before, &after), after);
        assert_eq!(now.with_edit(&before, &before), now);
    }

    #[test]
    fn the_minimum_counts_in_the_longest_delay() {
        let plan = DelayPlanPreferences {
            minimum: delay(120),
            ..DelayPlanPreferences::DEFAULT
        };
        assert_eq!(plan.longest(StreamDelay::OFF), delay(120));
        assert_eq!(plan.longest(delay(600)), delay(600));
    }

    #[test]
    fn a_setting_replaces_the_one_of_its_destination_and_the_list_is_bounded() {
        let mut plan = DelayPlanPreferences::default();
        assert!(plan.set(setting(1, 10)));
        assert!(plan.set(DestinationDelaySetting {
            below_minimum_allowed: true,
            ..setting(1, 20)
        }));
        assert_eq!(plan.destinations.len(), 1);
        assert!(plan.below_minimum_allowed(DestinationId::from_raw(1)));
        assert!(!plan.below_minimum_allowed(DestinationId::from_raw(2)));
        // Who is covered follows the platform until the user says so.
        assert_eq!(plan.protected(DestinationId::from_raw(1)), None);
        assert_eq!(plan.protected(DestinationId::from_raw(2)), None);
        assert!(plan.set(DestinationDelaySetting {
            protected: Some(false),
            ..setting(1, 20)
        }));
        assert_eq!(plan.protected(DestinationId::from_raw(1)), Some(false));
        for id in 2..=u64::try_from(MAX_DESTINATION_DELAYS).unwrap() {
            assert!(plan.set(setting(id, 5)));
        }
        assert!(!plan.set(setting(999, 5)));
        assert!(
            plan.set(setting(1, 30)),
            "an existing one is still replaced"
        );
        assert!(plan.is_valid());
        plan.destinations.push(setting(1, 5));
        assert!(!plan.is_valid(), "a destination twice");
    }
}
