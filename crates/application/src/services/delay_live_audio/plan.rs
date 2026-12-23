//! Which sources each delayed destination keeps live (`TASK.md` 17.9b,
//! ADR-0243).
//!
//! The user picks inputs, or buses whose inputs all go, to keep live
//! ([`LiveChoice`]), for every delayed destination or for some
//! ([`LiveScope`]). Before anything is kept live the user sees a
//! [`PrivacyWarning`] listing every input that would be heard without
//! the delay, microphones apart, and acknowledges it. [`LiveChoice::resolve`]
//! then says, per destination, what it carries ([`DestinationAudio`]):
//!
//! - **Off in Competitive.** The Competitive profile keeps nothing live:
//!   the choice is refused as a whole ([`LiveRefusal::CompetitiveProfile`]).
//! - **Behind the warning.** With no acknowledgement, or one of another
//!   list of inputs (a bus gained an input since), nothing is kept live.
//! - **Never adds a source.** A destination keeps live only the chosen
//!   inputs that its own mix already carries (its destination mix, or the
//!   streaming mix); a chosen input it does not carry stays out of it.
//! - **Only where there is a delay.** A destination at 0 hears everything
//!   live already and is not split; a destination out of the scope keeps
//!   everything delayed.
//!
//! A split destination needs two mixes from the audio engine: its mix
//! without the kept inputs, encoded and stored with the video (the
//! delayed part), and its mix of the kept inputs only (the live part).
//! The engine does not make either yet (per-destination mixes in the
//! stream are 9.4b); the [`LivePermit`] of a split is what the mixing
//! lane ([`super::mix_lane`]) asks for, so nothing mixes live audio in
//! without this plan.
//!
//! Pure: no clock, no I/O.

use std::collections::{BTreeMap, BTreeSet};

use openrecord_domain::audio_routing::{
    BusId, DestinationMix, InputId, MixRef, NodeRef, RoutingDocument,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use thiserror::Error;

pub use crate::ports::preferences::DelayProfile;
use crate::ports::preferences::{DelayLivePreferences, WarnedInput};

/// A source the user keeps live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeptLive {
    /// One input.
    Input(InputId),
    /// Every input that reaches this bus.
    Bus(BusId),
}

/// Which destinations keep the sources live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveScope {
    /// Every delayed destination.
    Every,
    /// These destinations only.
    Only(Vec<DestinationId>),
}

impl LiveScope {
    fn holds(&self, destination: DestinationId) -> bool {
        match self {
            Self::Every => true,
            Self::Only(list) => list.contains(&destination),
        }
    }
}

/// The user's choice of sources kept live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveChoice {
    /// The sources kept live.
    pub kept: Vec<KeptLive>,
    /// Where.
    pub scope: LiveScope,
}

/// Why nothing is kept live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum LiveRefusal {
    /// The Competitive profile keeps nothing live.
    #[error("the Competitive profile keeps every source delayed")]
    CompetitiveProfile,
    /// The user has not acknowledged the privacy warning.
    #[error("the privacy warning was not acknowledged")]
    NotAcknowledged,
    /// The warning acknowledged listed other inputs than the choice holds
    /// now.
    #[error("the privacy warning acknowledged lists other inputs")]
    WarningOutdated,
    /// The choice names an input the routing does not have.
    #[error("input {0} is not in the routing")]
    UnknownInput(InputId),
    /// The choice names a bus the routing does not have.
    #[error("bus {0} is not in the routing")]
    UnknownBus(BusId),
}

/// What the user must see before a source is kept live: every input that
/// would be heard without the delay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacyWarning {
    inputs: BTreeSet<InputId>,
    microphones: BTreeSet<InputId>,
}

impl PrivacyWarning {
    /// Every input heard live.
    #[must_use]
    pub const fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }

    /// The inputs among them that record a capture endpoint (a microphone
    /// or a line input), named first in the warning.
    #[must_use]
    pub const fn microphones(&self) -> &BTreeSet<InputId> {
        &self.microphones
    }

    /// The warning as it is kept once answered: each input it lists with
    /// its name in `document`.
    #[must_use]
    pub fn listed(&self, document: &RoutingDocument) -> Vec<WarnedInput> {
        document
            .inputs
            .iter()
            .filter(|input| self.inputs.contains(&input.id))
            .map(|input| WarnedInput {
                input: input.id,
                name: input.name.clone(),
            })
            .collect()
    }

    /// The answer the user gave to this warning before, when `answered`
    /// lists the same inputs under the same names; `None` when it does not,
    /// and the user must be asked again.
    #[must_use]
    pub fn answered(
        self,
        document: &RoutingDocument,
        answered: &[WarnedInput],
    ) -> Option<Acknowledged> {
        let listed = self.listed(document);
        let same =
            listed.len() == answered.len() && listed.iter().all(|input| answered.contains(input));
        same.then(|| self.acknowledge())
    }

    /// The user read the warning and keeps these sources live.
    #[must_use]
    pub fn acknowledge(self) -> Acknowledged {
        Acknowledged {
            inputs: self.inputs,
        }
    }
}

/// A [`PrivacyWarning`] the user acknowledged; only
/// [`PrivacyWarning::acknowledge`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acknowledged {
    inputs: BTreeSet<InputId>,
}

impl Acknowledged {
    /// The inputs the user agreed to hear live.
    #[must_use]
    pub const fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }
}

/// Leave to mix these inputs live into this destination's audio; only
/// [`LiveChoice::resolve`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePermit {
    destination: DestinationId,
    inputs: BTreeSet<InputId>,
}

impl LivePermit {
    /// The destination.
    #[must_use]
    pub const fn destination(&self) -> DestinationId {
        self.destination
    }

    /// The inputs it may hear live, never empty.
    #[must_use]
    pub const fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }
}

/// A destination's audio split in a delayed part and a live part.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveSplit {
    /// The destination's mix, which the two parts add up to: its
    /// destination mix, or the streaming mix it follows.
    pub mix: DestinationMix,
    /// The leave to mix the live part in.
    pub permit: LivePermit,
}

impl LiveSplit {
    /// The inputs of the live part: the mix with only these; the delayed
    /// part is the mix without them.
    #[must_use]
    pub const fn live_inputs(&self) -> &BTreeSet<InputId> {
        &self.permit.inputs
    }
}

/// What one destination carries.
#[derive(Debug, Clone, PartialEq)]
pub enum DestinationAudio {
    /// No delay: everything is live already, nothing is split.
    NotDelayed,
    /// Every source delayed with the video (the default, 17.9a).
    AllDelayed,
    /// The kept sources live, the rest delayed.
    Split(LiveSplit),
}

/// What each destination carries.
#[derive(Debug, Clone, PartialEq)]
pub struct LivePlan {
    /// One entry per destination, in the order given.
    pub destinations: Vec<(DestinationId, DestinationAudio)>,
}

impl LivePlan {
    /// What `destination` carries, if it was planned.
    #[must_use]
    pub fn audio_of(&self, destination: DestinationId) -> Option<&DestinationAudio> {
        self.destinations
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, audio)| audio)
    }

    /// Every input heard live by at least one destination.
    #[must_use]
    pub fn live_inputs(&self) -> BTreeSet<InputId> {
        self.destinations
            .iter()
            .filter_map(|(_, audio)| match audio {
                DestinationAudio::Split(split) => Some(split.live_inputs().iter().copied()),
                DestinationAudio::NotDelayed | DestinationAudio::AllDelayed => None,
            })
            .flatten()
            .collect()
    }
}

/// The inputs from which `target` is reached over the document's
/// connections, muted ones included: a muted connection can be unmuted
/// while live, so the split treats the input as carried.
fn inputs_reaching(document: &RoutingDocument, target: NodeRef) -> BTreeSet<InputId> {
    let mut incoming: BTreeMap<NodeRef, Vec<NodeRef>> = BTreeMap::new();
    for connection in &document.connections {
        incoming
            .entry(connection.to)
            .or_default()
            .push(connection.from);
    }
    let mut seen = BTreeSet::from([target]);
    let mut stack = vec![target];
    let mut inputs = BTreeSet::new();
    while let Some(node) = stack.pop() {
        for from in incoming.get(&node).into_iter().flatten() {
            if seen.insert(*from) {
                if let NodeRef::Input(input) = from {
                    inputs.insert(*input);
                }
                stack.push(*from);
            }
        }
    }
    inputs
}

/// The inputs a mix carries.
fn mix_inputs(document: &RoutingDocument, mix: &DestinationMix) -> BTreeSet<InputId> {
    match mix {
        DestinationMix::Follow(MixRef::Bus(bus)) => inputs_reaching(document, NodeRef::Bus(*bus)),
        DestinationMix::Follow(MixRef::Track(track)) => {
            inputs_reaching(document, NodeRef::Track(*track))
        }
        // A muted entry can be unmuted while live: carried, as above.
        DestinationMix::Custom(entries) => entries.iter().map(|entry| entry.input).collect(),
    }
}

impl LiveChoice {
    /// The warning to show before keeping these sources live: every input
    /// chosen, and every input of every bus chosen.
    ///
    /// # Errors
    ///
    /// The choice names an input or a bus the routing does not have.
    pub fn warning(&self, document: &RoutingDocument) -> Result<PrivacyWarning, LiveRefusal> {
        let mut inputs = BTreeSet::new();
        for kept in &self.kept {
            match *kept {
                KeptLive::Input(input) => {
                    if !document.inputs.iter().any(|known| known.id == input) {
                        return Err(LiveRefusal::UnknownInput(input));
                    }
                    inputs.insert(input);
                }
                KeptLive::Bus(bus) => {
                    if !document.buses.iter().any(|known| known.id == bus) {
                        return Err(LiveRefusal::UnknownBus(bus));
                    }
                    inputs.extend(inputs_reaching(document, NodeRef::Bus(bus)));
                }
            }
        }
        let microphones = document
            .inputs
            .iter()
            .filter(|input| inputs.contains(&input.id) && input.kind.is_capture())
            .map(|input| input.id)
            .collect();
        Ok(PrivacyWarning {
            inputs,
            microphones,
        })
    }

    /// What each of `destinations` carries by the choice `saved` in the
    /// preferences, with the warning the user answered then.
    ///
    /// # Errors
    ///
    /// As [`Self::resolve`]; [`LiveRefusal::WarningOutdated`] when the
    /// answer was for other inputs than the choice holds now.
    pub fn resolve_saved(
        saved: &DelayLivePreferences,
        document: &RoutingDocument,
        profile: DelayProfile,
        destinations: &[(DestinationId, StreamDelay)],
    ) -> Result<LivePlan, LiveRefusal> {
        let choice = saved.choice();
        let warning = choice.warning(document)?;
        if !warning.inputs.is_empty() && !profile.allows_live_sources() {
            return Err(LiveRefusal::CompetitiveProfile);
        }
        if saved.warned.is_empty() {
            return choice.resolve(document, profile, None, destinations);
        }
        let answer = warning
            .answered(document, &saved.warned)
            .ok_or(LiveRefusal::WarningOutdated)?;
        choice.resolve(document, profile, Some(&answer), destinations)
    }

    /// What each of `destinations` (with the delay it plays) carries; see
    /// the module documentation.
    ///
    /// # Errors
    ///
    /// Why nothing may be kept live: the profile, the warning, or a source
    /// the routing does not have. A choice that keeps nothing never fails
    /// on the warning: everything stays delayed.
    pub fn resolve(
        &self,
        document: &RoutingDocument,
        profile: DelayProfile,
        acknowledged: Option<&Acknowledged>,
        destinations: &[(DestinationId, StreamDelay)],
    ) -> Result<LivePlan, LiveRefusal> {
        let warning = self.warning(document)?;
        let all_delayed = |destination: DestinationId, delay: StreamDelay| {
            if delay.is_off() {
                (destination, DestinationAudio::NotDelayed)
            } else {
                (destination, DestinationAudio::AllDelayed)
            }
        };
        if warning.inputs.is_empty() {
            return Ok(LivePlan {
                destinations: destinations
                    .iter()
                    .map(|(destination, delay)| all_delayed(*destination, *delay))
                    .collect(),
            });
        }
        if !profile.allows_live_sources() {
            return Err(LiveRefusal::CompetitiveProfile);
        }
        let acknowledged = acknowledged.ok_or(LiveRefusal::NotAcknowledged)?;
        if acknowledged.inputs != warning.inputs {
            return Err(LiveRefusal::WarningOutdated);
        }
        let planned = destinations
            .iter()
            .map(|&(destination, delay)| {
                if delay.is_off() || !self.scope.holds(destination) {
                    return all_delayed(destination, delay);
                }
                let mix = match document.routes.destination_mix(destination) {
                    Some(mix) => mix.clone(),
                    None => match document.routes.streaming {
                        Some(streaming) => DestinationMix::Follow(streaming),
                        None => return all_delayed(destination, delay),
                    },
                };
                let live: BTreeSet<InputId> = mix_inputs(document, &mix)
                    .intersection(&warning.inputs)
                    .copied()
                    .collect();
                if live.is_empty() {
                    return all_delayed(destination, delay);
                }
                let permit = LivePermit {
                    destination,
                    inputs: live,
                };
                (
                    destination,
                    DestinationAudio::Split(LiveSplit { mix, permit }),
                )
            })
            .collect();
        Ok(LivePlan {
            destinations: planned,
        })
    }
}

#[cfg(test)]
impl LivePermit {
    /// A permit for the mixing lane's tests.
    pub(crate) fn for_tests(destination: DestinationId, inputs: BTreeSet<InputId>) -> Self {
        Self {
            destination,
            inputs,
        }
    }
}
