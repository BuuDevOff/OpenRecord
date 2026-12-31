//! Routing presets (TASK.md 6.1o) and the persisted routing state.
//!
//! A preset is a named copy of a document without its destination
//! mixes: destinations belong to the profile, not to a routing layout.
//! Applying a preset keeps the current destination mixes that still make
//! sense in the preset's document and drops the others (those
//! destinations then receive the streaming mix).
//!
//! A preset keeps its own identifiers. Applying it may therefore bring
//! back an identifier the current document had deleted; that is safe
//! because nothing outside the document keeps routing identifiers across
//! a whole-document replacement (the engine compares inputs by identifier
//! *and* endpoint, and the undo history restores whole documents for
//! replacements). The identifier counter never goes back.

use super::defaults::{default_document, single_track_document};
use super::effect_preset::EffectPreset;
use super::ids::PresetId;
use super::model::RoutingDocument;
use super::validate::validate;

/// A named routing layout.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingPreset {
    /// Identifier, unique among the presets of a profile.
    pub id: PresetId,
    /// User-visible name.
    pub name: String,
    /// The layout, with no destination mix.
    pub document: RoutingDocument,
}

impl RoutingPreset {
    /// A preset of `document` under `name`.
    #[must_use]
    pub fn capture(id: PresetId, name: impl Into<String>, document: &RoutingDocument) -> Self {
        let mut document = document.clone();
        document.routes.destination_mixes.clear();
        Self {
            id,
            name: name.into(),
            document,
        }
    }

    /// The document that applying this preset to `current` produces: the
    /// preset's layout, with the current destination mixes it can keep.
    #[must_use]
    pub fn instantiate(&self, current: &RoutingDocument) -> RoutingDocument {
        let mut document = self.document.clone().with_next_id(current.next_id());
        document.routes.destination_mixes.clear();
        for (destination, mix) in &current.routes.destination_mixes {
            let mut candidate = document.clone();
            candidate
                .routes
                .destination_mixes
                .push((*destination, mix.clone()));
            if adds_no_issue(&candidate) {
                document = candidate;
            }
        }
        document
    }
}

/// Whether the destination mix pushed last onto `candidate` added no
/// validation problem of its own.
fn adds_no_issue(candidate: &RoutingDocument) -> bool {
    match validate(candidate) {
        Ok(_) => true,
        Err(issues) => {
            let mut without = candidate.clone();
            without.routes.destination_mixes.pop();
            issues.len() <= validate(&without).err().map_or(0, |base| base.len())
        }
    }
}

/// Everything persisted for audio routing: the document, the presets and
/// the effect presets.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioRoutingState {
    /// The current routing.
    pub document: RoutingDocument,
    /// Saved presets, in the user's order.
    pub presets: Vec<RoutingPreset>,
    /// Saved effect presets, in the user's order.
    pub effect_presets: Vec<EffectPreset>,
}

impl AudioRoutingState {
    /// What a profile without a stored routing starts with (ADR-0471):
    /// the [one-track document](single_track_document) and no preset.
    #[must_use]
    pub fn first_run() -> Self {
        Self {
            document: single_track_document(),
            presets: Vec::new(),
            effect_presets: Vec::new(),
        }
    }
}

/// The six-track document and no preset: the state tests and tools build
/// on. A profile starts with [`AudioRoutingState::first_run`].
impl Default for AudioRoutingState {
    fn default() -> Self {
        Self {
            document: default_document(),
            presets: Vec::new(),
            effect_presets: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::ids::BusId;
    use crate::audio_routing::model::{InputKind, NodeRef, TapPoint};
    use crate::audio_routing::routes::{CustomMixEntry, DestinationMix, MixRef};
    use crate::ids::DestinationId;

    #[test]
    fn a_preset_carries_no_destination_mix_and_keeps_the_current_valid_ones() {
        let mut current = default_document();
        let desktop = current.inputs[0].id;
        current.routes.destination_mixes = vec![(
            DestinationId::from_raw(1),
            DestinationMix::Follow(MixRef::Track(current.tracks[0].id)),
        )];
        let preset = RoutingPreset::capture(PresetId::from_raw(1), "Default", &current);
        assert_eq!(preset.document.routes.destination_mixes.len(), 0);

        // The current profile gained a microphone, a custom mix that uses
        // it, and a mix following a bus the preset does not have.
        let add = current.add_input_command("Mic", InputKind::DefaultCapture);
        add.apply(&mut current).unwrap();
        let mic = current.inputs[1].id;
        let solo_bus = BusId::from_raw(current.allocate_id());
        current.routes.destination_mixes.push((
            DestinationId::from_raw(2),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: mic,
                gain: 1.0,
                muted: false,
                tap: TapPoint::PostFader,
            }]),
        ));
        current.routes.destination_mixes.push((
            DestinationId::from_raw(3),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: desktop,
                gain: 0.5,
                muted: false,
                tap: TapPoint::PostFader,
            }]),
        ));
        current.routes.destination_mixes.push((
            DestinationId::from_raw(4),
            DestinationMix::Follow(MixRef::Bus(solo_bus)),
        ));

        let applied = preset.instantiate(&current);
        validate(&applied).unwrap();
        let kept: Vec<u64> = applied
            .routes
            .destination_mixes
            .iter()
            .map(|(d, _)| d.get())
            .collect();
        assert_eq!(kept, [1, 3]);
        assert!(!applied.contains(NodeRef::Input(mic)));
        assert!(applied.next_id() >= current.next_id());
    }
}
