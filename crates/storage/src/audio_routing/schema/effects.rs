//! Effect chains in the routing file, added in version 2, and effect
//! presets, added in version 3 (ADR-0071).
//!
//! ```json
//! "effects": [
//!   { "node": { "bus": 8 },
//!     "chain": [
//!       { "bypass": false, "mix": 1.0,
//!         "effect": { "type": "eq", "bands": [
//!           { "kind": "high_pass", "frequency_hz": 80.0, "q": 0.707, "gain_db": 0.0 },
//!           null,
//!           { "kind": "peaking", "frequency_hz": 3000.0, "q": 1.2, "gain_db": 2.5 } ] } },
//!       { "bypass": true, "mix": 0.5,
//!         "effect": { "type": "gate", "mode": { "expander": { "ratio": 2.0 } },
//!                     "threshold_db": -50.0, "hysteresis_db": 6.0, "range_db": 40.0,
//!                     "attack_ms": 1.0, "hold_ms": 50.0, "release_ms": 100.0 } }
//!     ] }
//! ]
//! ```
//!
//! Version 3 adds the effect presets next to the document, each a named
//! chain in the same form:
//!
//! ```json
//! "effect_presets": [
//!   { "id": 1, "name": "Voice",
//!     "chain": [ { "bypass": false, "mix": 1.0, "effect": { "type": "limiter", ... } } ] }
//! ]
//! ```
//!
//! An EQ lists its bands in order, `null` for an unused one; trailing
//! unused bands are not written. Effect types are `eq`, `compressor`,
//! `limiter`, `gate`, `delay`, `reverb` and `denoise`; the values are
//! the domain's, unconverted (dB, ms, Hz, linear shares). Version 15 adds
//! `plugin`, the effect a plugin makes:
//! `{ "type": "plugin", "plugin": "org.example.gain" }`.

use std::collections::BTreeMap;

use openrecord_domain::audio_routing::limits::MAX_EFFECT_PRESETS;
use openrecord_domain::audio_routing::{
    CompressorSettings, DelaySettings, DenoiseSettings, Detector, Effect, EffectChain,
    EffectPreset, EffectPresetId, EffectSlot, EqBand, EqSettings, FilterKind, GateMode,
    GateSettings, LimiterSettings, NodeRef, PluginEffect, ReverbSettings, EQ_BANDS,
};
use openrecord_domain::plugin::PluginId;
use serde::{Deserialize, Serialize};

use super::{node_from, node_to, NodeV1};

#[derive(Serialize, Deserialize)]
pub(super) struct ChainEntryV2 {
    node: NodeV1,
    chain: Vec<SlotV2>,
}

/// An effect preset, since version 3.
#[derive(Serialize, Deserialize)]
pub(super) struct EffectPresetV3 {
    id: u64,
    name: String,
    chain: Vec<SlotV2>,
}

#[derive(Serialize, Deserialize)]
struct SlotV2 {
    bypass: bool,
    mix: f32,
    effect: EffectV2,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum FilterKindV2 {
    LowPass,
    HighPass,
    LowShelf,
    HighShelf,
    Peaking,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct BandV2 {
    kind: FilterKindV2,
    frequency_hz: f32,
    q: f32,
    gain_db: f32,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum DetectorV2 {
    Peak,
    Rms,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum GateModeV2 {
    Gate,
    Expander { ratio: f32 },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum EffectV2 {
    Eq {
        bands: Vec<Option<BandV2>>,
    },
    Compressor {
        detector: DetectorV2,
        threshold_db: f32,
        ratio: f32,
        knee_db: f32,
        attack_ms: f32,
        release_ms: f32,
        makeup_db: f32,
    },
    Limiter {
        lookahead_ms: f32,
        ceiling_db: f32,
        release_ms: f32,
    },
    Gate {
        mode: GateModeV2,
        threshold_db: f32,
        hysteresis_db: f32,
        range_db: f32,
        attack_ms: f32,
        hold_ms: f32,
        release_ms: f32,
    },
    Delay {
        max_time_ms: f32,
        time_ms: f32,
        feedback: f32,
        mix: f32,
    },
    Reverb {
        room_size: f32,
        damping: f32,
        mix: f32,
    },
    Denoise {
        reduction_db: f32,
        sensitivity_db: f32,
    },
    /// Since version 15: the effect a plugin makes, by its identifier.
    Plugin {
        plugin: String,
    },
}

// ---- domain to file ------------------------------------------------------

pub(super) fn effects_to(effects: &BTreeMap<NodeRef, EffectChain>) -> Vec<ChainEntryV2> {
    effects
        .iter()
        .map(|(node, chain)| ChainEntryV2 {
            node: node_to(*node),
            chain: chain_to(chain),
        })
        .collect()
}

pub(super) fn effect_presets_to(presets: &[EffectPreset]) -> Vec<EffectPresetV3> {
    presets
        .iter()
        .map(|preset| EffectPresetV3 {
            id: preset.id.get(),
            name: preset.name.clone(),
            chain: chain_to(&preset.chain),
        })
        .collect()
}

fn chain_to(chain: &EffectChain) -> Vec<SlotV2> {
    chain
        .slots
        .iter()
        .map(|slot| SlotV2 {
            bypass: slot.bypass,
            mix: slot.mix,
            effect: effect_to(&slot.effect),
        })
        .collect()
}

fn filter_to(kind: FilterKind) -> FilterKindV2 {
    match kind {
        FilterKind::LowPass => FilterKindV2::LowPass,
        FilterKind::HighPass => FilterKindV2::HighPass,
        FilterKind::LowShelf => FilterKindV2::LowShelf,
        FilterKind::HighShelf => FilterKindV2::HighShelf,
        FilterKind::Peaking => FilterKindV2::Peaking,
    }
}

fn effect_to(effect: &Effect) -> EffectV2 {
    match *effect {
        Effect::Eq(eq) => {
            let used = eq
                .bands
                .iter()
                .rposition(Option::is_some)
                .map_or(0, |i| i + 1);
            EffectV2::Eq {
                bands: eq.bands[..used]
                    .iter()
                    .map(|band| {
                        band.map(|b| BandV2 {
                            kind: filter_to(b.kind),
                            frequency_hz: b.frequency_hz,
                            q: b.q,
                            gain_db: b.gain_db,
                        })
                    })
                    .collect(),
            }
        }
        Effect::Compressor(s) => EffectV2::Compressor {
            detector: match s.detector {
                Detector::Peak => DetectorV2::Peak,
                Detector::Rms => DetectorV2::Rms,
            },
            threshold_db: s.threshold_db,
            ratio: s.ratio,
            knee_db: s.knee_db,
            attack_ms: s.attack_ms,
            release_ms: s.release_ms,
            makeup_db: s.makeup_db,
        },
        Effect::Limiter(s) => EffectV2::Limiter {
            lookahead_ms: s.lookahead_ms,
            ceiling_db: s.ceiling_db,
            release_ms: s.release_ms,
        },
        Effect::Gate(s) => EffectV2::Gate {
            mode: match s.mode {
                GateMode::Gate => GateModeV2::Gate,
                GateMode::Expander { ratio } => GateModeV2::Expander { ratio },
            },
            threshold_db: s.threshold_db,
            hysteresis_db: s.hysteresis_db,
            range_db: s.range_db,
            attack_ms: s.attack_ms,
            hold_ms: s.hold_ms,
            release_ms: s.release_ms,
        },
        Effect::Delay(s) => EffectV2::Delay {
            max_time_ms: s.max_time_ms,
            time_ms: s.time_ms,
            feedback: s.feedback,
            mix: s.mix,
        },
        Effect::Reverb(s) => EffectV2::Reverb {
            room_size: s.room_size,
            damping: s.damping,
            mix: s.mix,
        },
        Effect::Denoise(s) => EffectV2::Denoise {
            reduction_db: s.reduction_db,
            sensitivity_db: s.sensitivity_db,
        },
        Effect::Plugin(effect) => EffectV2::Plugin {
            plugin: effect.as_str().to_owned(),
        },
    }
}

// ---- file to domain ------------------------------------------------------

/// The chains of a file. `None` when a node has two entries, an EQ
/// more than [`EQ_BANDS`] bands or a plugin no valid identifier; ranges are left to validation. An entry
/// with an empty chain (never written, only hand-made) is dropped: the
/// document keeps no empty chain.
pub(super) fn effects_from(entries: Vec<ChainEntryV2>) -> Option<BTreeMap<NodeRef, EffectChain>> {
    let mut effects = BTreeMap::new();
    for entry in entries {
        let chain = chain_from(entry.chain)?;
        if effects.insert(node_from(entry.node), chain).is_some() {
            return None;
        }
    }
    effects.retain(|_, chain: &mut EffectChain| !chain.is_empty());
    Some(effects)
}

/// The effect presets of a file. Unlike the document's chains they are
/// checked here, as nothing validates them later: `None` when there are
/// more than [`MAX_EFFECT_PRESETS`], two share an identifier, or one is
/// not well formed ([`EffectPreset::is_well_formed`]: an empty chain or a
/// value out of range among others).
pub(super) fn effect_presets_from(entries: Vec<EffectPresetV3>) -> Option<Vec<EffectPreset>> {
    if entries.len() > MAX_EFFECT_PRESETS {
        return None;
    }
    let mut presets: Vec<EffectPreset> = Vec::with_capacity(entries.len());
    for entry in entries {
        let preset = EffectPreset {
            id: EffectPresetId::from_raw(entry.id),
            name: entry.name,
            chain: chain_from(entry.chain)?,
        };
        if !preset.is_well_formed() || presets.iter().any(|p| p.id == preset.id) {
            return None;
        }
        presets.push(preset);
    }
    Some(presets)
}

fn chain_from(slots: Vec<SlotV2>) -> Option<EffectChain> {
    Some(EffectChain {
        slots: slots
            .into_iter()
            .map(|slot| {
                Some(EffectSlot {
                    effect: effect_from(slot.effect)?,
                    bypass: slot.bypass,
                    mix: slot.mix,
                })
            })
            .collect::<Option<_>>()?,
    })
}

fn filter_from(kind: FilterKindV2) -> FilterKind {
    match kind {
        FilterKindV2::LowPass => FilterKind::LowPass,
        FilterKindV2::HighPass => FilterKind::HighPass,
        FilterKindV2::LowShelf => FilterKind::LowShelf,
        FilterKindV2::HighShelf => FilterKind::HighShelf,
        FilterKindV2::Peaking => FilterKind::Peaking,
    }
}

fn effect_from(effect: EffectV2) -> Option<Effect> {
    Some(match effect {
        EffectV2::Eq { bands } => {
            if bands.len() > EQ_BANDS {
                return None;
            }
            let mut eq = EqSettings::default();
            for (slot, band) in eq.bands.iter_mut().zip(bands) {
                *slot = band.map(|b| EqBand {
                    kind: filter_from(b.kind),
                    frequency_hz: b.frequency_hz,
                    q: b.q,
                    gain_db: b.gain_db,
                });
            }
            Effect::Eq(eq)
        }
        EffectV2::Compressor {
            detector,
            threshold_db,
            ratio,
            knee_db,
            attack_ms,
            release_ms,
            makeup_db,
        } => Effect::Compressor(CompressorSettings {
            detector: match detector {
                DetectorV2::Peak => Detector::Peak,
                DetectorV2::Rms => Detector::Rms,
            },
            threshold_db,
            ratio,
            knee_db,
            attack_ms,
            release_ms,
            makeup_db,
        }),
        EffectV2::Limiter {
            lookahead_ms,
            ceiling_db,
            release_ms,
        } => Effect::Limiter(LimiterSettings {
            lookahead_ms,
            ceiling_db,
            release_ms,
        }),
        EffectV2::Gate {
            mode,
            threshold_db,
            hysteresis_db,
            range_db,
            attack_ms,
            hold_ms,
            release_ms,
        } => Effect::Gate(GateSettings {
            mode: match mode {
                GateModeV2::Gate => GateMode::Gate,
                GateModeV2::Expander { ratio } => GateMode::Expander { ratio },
            },
            threshold_db,
            hysteresis_db,
            range_db,
            attack_ms,
            hold_ms,
            release_ms,
        }),
        EffectV2::Delay {
            max_time_ms,
            time_ms,
            feedback,
            mix,
        } => Effect::Delay(DelaySettings {
            max_time_ms,
            time_ms,
            feedback,
            mix,
        }),
        EffectV2::Reverb {
            room_size,
            damping,
            mix,
        } => Effect::Reverb(ReverbSettings {
            room_size,
            damping,
            mix,
        }),
        EffectV2::Denoise {
            reduction_db,
            sensitivity_db,
        } => Effect::Denoise(DenoiseSettings {
            reduction_db,
            sensitivity_db,
        }),
        EffectV2::Plugin { plugin } => {
            Effect::Plugin(PluginEffect::new(&PluginId::parse(&plugin).ok()?))
        }
    })
}
