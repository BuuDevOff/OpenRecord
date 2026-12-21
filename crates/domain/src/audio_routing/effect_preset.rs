//! Effect presets (TASK.md 6.7d, ADR-0071): a named copy of one node's
//! effect chain, kept next to the document like the routing presets.
//!
//! A preset holds the effects only, not the node they came from: it can
//! be applied to any node, which then gets a copy of the chain in place
//! of its own. Nothing ties the copy to the preset afterwards; editing
//! one changes neither the other nor any other node that got it.
//!
//! [`factory_effect_presets`] are the chains Open Record ships with
//! (TASK.md 6.7f): they are applied the same way and cannot be renamed
//! or deleted.

use super::effects::{
    CompressorSettings, DenoiseSettings, Detector, Effect, EffectChain, EqBand, EqSettings,
    FilterKind, GateSettings, LimiterSettings, EQ_BANDS,
};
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

/// An effect chain Open Record ships with.
#[derive(Debug, Clone, PartialEq)]
pub struct FactoryEffectPreset {
    /// User-visible name.
    pub name: &'static str,
    /// The effects, in processing order.
    pub chain: EffectChain,
}

/// An EQ that cuts below `frequency_hz`.
fn high_pass(frequency_hz: f32) -> Effect {
    let mut bands = [None; EQ_BANDS];
    bands[0] = Some(EqBand {
        kind: FilterKind::HighPass,
        frequency_hz,
        q: 0.707,
        gain_db: 0.0,
    });
    Effect::Eq(EqSettings { bands })
}

/// A gentle compressor for speech, with `makeup_db` of gain.
fn speech_compressor(makeup_db: f32) -> Effect {
    Effect::Compressor(CompressorSettings {
        detector: Detector::Rms,
        threshold_db: -20.0,
        ratio: 3.0,
        knee_db: 6.0,
        attack_ms: 10.0,
        release_ms: 120.0,
        makeup_db,
    })
}

/// A limiter whose output never goes above -1 dBFS.
fn safety_limiter() -> Effect {
    Effect::Limiter(LimiterSettings {
        ceiling_db: -1.0,
        ..LimiterSettings::default()
    })
}

/// The chains Open Record ships with, in the order they are listed.
#[must_use]
pub fn factory_effect_presets() -> Vec<FactoryEffectPreset> {
    vec![
        FactoryEffectPreset {
            name: "Voice",
            chain: EffectChain::of(&[
                high_pass(80.0),
                Effect::Gate(GateSettings::default()),
                speech_compressor(4.0),
                safety_limiter(),
            ]),
        },
        FactoryEffectPreset {
            name: "Voice in a noisy room",
            chain: EffectChain::of(&[
                high_pass(100.0),
                Effect::Denoise(DenoiseSettings::default()),
                speech_compressor(4.0),
                safety_limiter(),
            ]),
        },
        FactoryEffectPreset {
            name: "Even levels",
            chain: EffectChain::of(&[speech_compressor(0.0), safety_limiter()]),
        },
        FactoryEffectPreset {
            name: "No clipping",
            chain: EffectChain::of(&[safety_limiter()]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::effects::EffectKind;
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

    #[test]
    fn the_factory_presets_are_well_formed_and_named_once() {
        let factory = factory_effect_presets();
        assert_eq!(factory.len(), 4);
        for (index, shipped) in factory.iter().enumerate() {
            let as_saved = EffectPreset {
                id: EffectPresetId::from_raw(1),
                name: shipped.name.to_owned(),
                chain: shipped.chain.clone(),
            };
            assert!(as_saved.is_well_formed(), "{}", shipped.name);
            assert!(
                factory[index + 1..]
                    .iter()
                    .all(|other| other.name != shipped.name),
                "{} is listed twice",
                shipped.name
            );
            assert_eq!(
                shipped.chain.slots.last().map(|slot| slot.effect.kind()),
                Some(EffectKind::Limiter),
                "{} ends on the limiter",
                shipped.name
            );
        }
    }
}
