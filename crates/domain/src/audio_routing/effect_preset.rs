//! Effect presets (TASK.md 6.7d, ADR-0071): a named copy of one node's
//! effect chain, kept next to the document like the routing presets.
//!
//! A preset holds the effects only, not the node they came from: it can
//! be applied to any node, which then gets a copy of the chain in place
//! of its own. Nothing ties the copy to the preset afterwards; editing
//! one changes neither the other nor any other node that got it.

use super::effects::EffectChain;
use super::ids::EffectPresetId;
use super::limits::is_valid_name;

/// A named effect chain.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectPreset {
    /// Identifier, unique among the effect presets of a profile.
    pub id: EffectPresetId,
    /// User-visible name.
    pub name: String,
    /// The effects, in processing order; never empty.
    pub chain: EffectChain,
}

impl EffectPreset {
    /// Whether the preset may be kept: a non-zero identifier, a valid
    /// name, and a chain that is not empty, not too long, and has every
    /// value in range.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        self.id.get() != 0
            && is_valid_name(&self.name)
            && !self.chain.is_empty()
            && self.chain.check().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::effects::{Effect, EffectKind, LimiterSettings};
    use crate::audio_routing::limits::MAX_CHAIN_EFFECTS;

    fn preset(chain: EffectChain) -> EffectPreset {
        EffectPreset {
            id: EffectPresetId::from_raw(1),
            name: "Voice".into(),
            chain,
        }
    }

    #[test]
    fn a_preset_needs_an_id_a_name_and_a_chain_in_range() {
        let voice = EffectChain::of(&[
            Effect::default_of(EffectKind::Eq),
            Effect::default_of(EffectKind::Compressor),
        ]);
        assert!(preset(voice.clone()).is_well_formed());

        let mut no_id = preset(voice.clone());
        no_id.id = EffectPresetId::from_raw(0);
        assert!(!no_id.is_well_formed());
        let mut no_name = preset(voice);
        no_name.name = String::new();
        assert!(!no_name.is_well_formed());
        assert!(!preset(EffectChain::default()).is_well_formed());

        let loud = Effect::Limiter(LimiterSettings {
            ceiling_db: 12.0,
            ..LimiterSettings::default()
        });
        assert!(!preset(EffectChain::of(&[loud])).is_well_formed());
        let long = vec![Effect::default_of(EffectKind::Gate); MAX_CHAIN_EFFECTS + 1];
        assert!(!preset(EffectChain::of(&long)).is_well_formed());
    }
}
