//! The sources kept live past Instant Delay, as the preferences keep the
//! user's choice (`TASK.md` 17.9b, 17.10b; ADR-0243, ADR-0302): the inputs
//! and buses, the channels that hear them, and the privacy warning the user
//! answered.
//!
//! The answer names the inputs it was given for, by identifier and by
//! name: a bus that gained an input, or another routing whose identifiers
//! mean other inputs, needs a new one. Until then nothing is kept live.

use openrecord_domain::audio_routing::InputId;
use openrecord_domain::ids::DestinationId;

use crate::services::delay_live_audio::{KeptLive, LiveChoice, LiveScope};

/// The most sources, channels or warned inputs kept.
pub const MAX_KEPT_LIVE: usize = 64;

/// An input the user agreed to hear without the delay.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WarnedInput {
    /// The input.
    pub input: InputId,
    /// What it was called in the warning.
    pub name: String,
}

/// The user's choice of sources kept live; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DelayLivePreferences {
    /// The inputs and buses kept live, in the order chosen.
    pub kept: Vec<KeptLive>,
    /// The channels that hear them live; `None` for every delayed one.
    pub channels: Option<Vec<DestinationId>>,
    /// The inputs of the warning the user answered; none when it was not.
    pub warned: Vec<WarnedInput>,
}

fn unique<T: PartialEq>(list: &[T]) -> bool {
    list.len() <= MAX_KEPT_LIVE
        && list
            .iter()
            .enumerate()
            .all(|(index, item)| !list[..index].contains(item))
}

impl DelayLivePreferences {
    /// Whether the lists fit: at most [`MAX_KEPT_LIVE`] entries each, none
    /// twice.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        unique(&self.kept) && self.channels.as_deref().is_none_or(unique) && unique(&self.warned)
    }

    /// The choice as the plan takes it.
    #[must_use]
    pub fn choice(&self) -> LiveChoice {
        LiveChoice {
            kept: self.kept.clone(),
            scope: match &self.channels {
                None => LiveScope::Every,
                Some(channels) => LiveScope::Only(channels.clone()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_are_bounded_and_hold_nothing_twice() {
        let input = |id| KeptLive::Input(InputId::from_raw(id));
        let mut choice = DelayLivePreferences::default();
        assert!(choice.is_valid());
        assert_eq!(choice.choice().scope, LiveScope::Every);
        choice.kept = vec![input(1), input(2)];
        choice.channels = Some(vec![DestinationId::from_raw(3)]);
        assert!(choice.is_valid());
        assert_eq!(
            choice.choice().scope,
            LiveScope::Only(vec![DestinationId::from_raw(3)])
        );
        choice.kept.push(input(1));
        assert!(!choice.is_valid());
        choice.kept = (0..=MAX_KEPT_LIVE as u64).map(input).collect();
        assert!(!choice.is_valid());
    }
}
