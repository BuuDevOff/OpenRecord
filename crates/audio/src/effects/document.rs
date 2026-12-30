//! From the routing document's effect settings to the engine's
//! (ADR-0071).
//!
//! The document keeps effects as plain domain data
//! ([`openrecord_domain::audio_routing::EffectChain`]); the engine builds
//! its chains from a [`ChainSpec`]. The conversion keeps every value as
//! it is: the domain's ranges are the ones the effects accept, so nothing
//! is clamped on the way (the tests below check both bounds of every
//! range).
//!
//! [`ChainSpec::edits_to`] decides how a running chain follows a new
//! spec: with run-time edits (smoothed, state kept) when only bypasses,
//! mixes and parameters changed, or by being rebuilt otherwise.

use openrecord_domain::audio_routing as doc;

use super::biquad::{BandParams, FilterKind};
use super::chain::{ChainEdit, ChainSpec, EffectConfig, EffectParams, SlotSpec};
use super::compressor::{CompressorParams, Detector};
use super::delay::DelayParams;
use super::denoise::DenoiseParams;
use super::eq::MAX_BANDS;
use super::gate::{GateMode, GateParams};
use super::limiter::LimiterParams;
use super::reverb::ReverbParams;

fn band(band: &doc::EqBand) -> BandParams {
    BandParams {
        kind: match band.kind {
            doc::FilterKind::LowPass => FilterKind::LowPass,
            doc::FilterKind::HighPass => FilterKind::HighPass,
            doc::FilterKind::LowShelf => FilterKind::LowShelf,
            doc::FilterKind::HighShelf => FilterKind::HighShelf,
            doc::FilterKind::Peaking => FilterKind::Peaking,
        },
        frequency_hz: band.frequency_hz,
        q: band.q,
        gain_db: band.gain_db,
    }
}

impl From<&doc::Effect> for EffectConfig {
    fn from(effect: &doc::Effect) -> Self {
        match effect {
            doc::Effect::Eq(eq) => {
                let mut bands = [None; MAX_BANDS];
                for (slot, b) in bands.iter_mut().zip(&eq.bands) {
                    *slot = b.as_ref().map(band);
                }
                Self::Eq { bands }
            }
            doc::Effect::Compressor(s) => Self::Compressor(CompressorParams {
                detector: match s.detector {
                    doc::Detector::Peak => Detector::Peak,
                    doc::Detector::Rms => Detector::Rms,
                },
                threshold_db: s.threshold_db,
                ratio: s.ratio,
                knee_db: s.knee_db,
                attack_ms: s.attack_ms,
                release_ms: s.release_ms,
                makeup_db: s.makeup_db,
            }),
            doc::Effect::Limiter(s) => Self::Limiter {
                lookahead_ms: s.lookahead_ms,
                params: LimiterParams {
                    ceiling_db: s.ceiling_db,
                    release_ms: s.release_ms,
                },
            },
            doc::Effect::Gate(s) => Self::Gate(GateParams {
                mode: match s.mode {
                    doc::GateMode::Gate => GateMode::Gate,
                    doc::GateMode::Expander { ratio } => GateMode::Expander { ratio },
                },
                threshold_db: s.threshold_db,
                hysteresis_db: s.hysteresis_db,
                range_db: s.range_db,
                attack_ms: s.attack_ms,
                hold_ms: s.hold_ms,
                release_ms: s.release_ms,
            }),
            doc::Effect::Delay(s) => Self::Delay {
                max_time_ms: s.max_time_ms,
                params: DelayParams {
                    time_ms: s.time_ms,
                    feedback: s.feedback,
                    mix: s.mix,
                },
            },
            doc::Effect::Reverb(s) => Self::Reverb(ReverbParams {
                room_size: s.room_size,
                damping: s.damping,
                mix: s.mix,
            }),
            doc::Effect::Denoise(s) => Self::Denoise(DenoiseParams {
                reduction_db: s.reduction_db,
                sensitivity_db: s.sensitivity_db,
            }),
            doc::Effect::Plugin(plugin) => Self::Plugin(*plugin),
        }
    }
}

impl From<&doc::EffectChain> for ChainSpec {
    fn from(chain: &doc::EffectChain) -> Self {
        Self {
            slots: chain
                .slots
                .iter()
                .map(|slot| SlotSpec {
                    effect: EffectConfig::from(&slot.effect),
                    bypass: slot.bypass,
                    mix: slot.mix,
                })
                .collect(),
        }
    }
}

impl EffectConfig {
    /// Whether an effect built from `self` can become one built from
    /// `other` through its setters: the same effect, with the same
    /// buffer-sizing configuration (a limiter's lookahead, a delay's
    /// longest time).
    fn builds_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Eq { .. }, Self::Eq { .. })
            | (Self::Compressor(_), Self::Compressor(_))
            | (Self::Gate(_), Self::Gate(_))
            | (Self::Reverb(_), Self::Reverb(_))
            | (Self::Denoise(_), Self::Denoise(_)) => true,
            (
                Self::Limiter {
                    lookahead_ms: a, ..
                },
                Self::Limiter {
                    lookahead_ms: b, ..
                },
            )
            | (Self::Delay { max_time_ms: a, .. }, Self::Delay { max_time_ms: b, .. }) => {
                a.to_bits() == b.to_bits()
            }
            (Self::Plugin(a), Self::Plugin(b)) => a == b,
            _ => false,
        }
    }

    /// The parameter edits of slot `slot` from `self` to `other`, which
    /// [`builds_like`](Self::builds_like) `self`.
    fn param_edits(&self, other: &Self, slot: usize, out: &mut Vec<ChainEdit>) {
        let mut push = |params| out.push(ChainEdit::Params { slot, params });
        match (self, other) {
            (Self::Eq { bands: old }, Self::Eq { bands: new }) => {
                for (index, (old, new)) in old.iter().zip(new).enumerate() {
                    if old != new {
                        push(EffectParams::EqBand { index, band: *new });
                    }
                }
            }
            (Self::Compressor(old), Self::Compressor(new)) if old != new => {
                push(EffectParams::Compressor(*new));
            }
            (Self::Limiter { params: old, .. }, Self::Limiter { params: new, .. })
                if old != new =>
            {
                push(EffectParams::Limiter(*new));
            }
            (Self::Gate(old), Self::Gate(new)) if old != new => push(EffectParams::Gate(*new)),
            (Self::Delay { params: old, .. }, Self::Delay { params: new, .. }) if old != new => {
                push(EffectParams::Delay(*new));
            }
            (Self::Reverb(old), Self::Reverb(new)) if old != new => {
                push(EffectParams::Reverb(*new));
            }
            (Self::Denoise(old), Self::Denoise(new)) if old != new => {
                push(EffectParams::Denoise(*new));
            }
            _ => {}
        }
    }
}

impl ChainSpec {
    /// The run-time edits that turn a chain built from `self` into one
    /// built from `target`, appended to `out`: bypasses, mixes and
    /// parameters, each applied smoothly with the effects' state kept.
    /// `false`, with `out` unchanged, when that is not possible (effects
    /// added, removed, moved or replaced, a lookahead or a longest delay
    /// time changed): the chain must then be rebuilt.
    pub fn edits_to(&self, target: &Self, out: &mut Vec<ChainEdit>) -> bool {
        if self.slots.len() != target.slots.len()
            || self
                .slots
                .iter()
                .zip(&target.slots)
                .any(|(a, b)| !a.effect.builds_like(&b.effect))
        {
            return false;
        }
        for (slot, (old, new)) in self.slots.iter().zip(&target.slots).enumerate() {
            if old.bypass != new.bypass {
                out.push(ChainEdit::Bypass {
                    slot,
                    bypass: new.bypass,
                });
            }
            if old.mix.to_bits() != new.mix.to_bits() {
                out.push(ChainEdit::Mix { slot, mix: new.mix });
            }
            old.effect.param_edits(&new.effect, slot, out);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use doc::effects::ranges;

    use super::*;

    fn bounds(range: &std::ops::RangeInclusive<f32>) -> [f32; 2] {
        [*range.start(), *range.end()]
    }

    /// Every bound of every domain range survives the conversion and the
    /// effects' own sanitising unchanged: the engine never clamps a value
    /// the document accepts.
    #[test]
    fn domain_ranges_match_the_effects_ranges() {
        for frequency_hz in bounds(&ranges::EQ_FREQUENCY_HZ) {
            for q in bounds(&ranges::EQ_Q) {
                for gain_db in bounds(&ranges::EQ_GAIN_DB) {
                    let b = band(&doc::EqBand {
                        kind: doc::FilterKind::Peaking,
                        frequency_hz,
                        q,
                        gain_db,
                    });
                    assert_eq!(b.sanitized(), b);
                }
            }
        }
        for i in 0..2 {
            let compressor = doc::CompressorSettings {
                detector: doc::Detector::Rms,
                threshold_db: bounds(&ranges::COMPRESSOR_THRESHOLD_DB)[i],
                ratio: bounds(&ranges::COMPRESSOR_RATIO)[i],
                knee_db: bounds(&ranges::COMPRESSOR_KNEE_DB)[i],
                attack_ms: bounds(&ranges::COMPRESSOR_ATTACK_MS)[i],
                release_ms: bounds(&ranges::COMPRESSOR_RELEASE_MS)[i],
                makeup_db: bounds(&ranges::COMPRESSOR_MAKEUP_DB)[i],
            };
            let EffectConfig::Compressor(p) = (&doc::Effect::Compressor(compressor)).into() else {
                unreachable!()
            };
            assert_eq!(p.sanitized(), p);

            let limiter = doc::LimiterSettings {
                lookahead_ms: bounds(&ranges::LIMITER_LOOKAHEAD_MS)[i],
                ceiling_db: bounds(&ranges::LIMITER_CEILING_DB)[i],
                release_ms: bounds(&ranges::LIMITER_RELEASE_MS)[i],
            };
            let EffectConfig::Limiter {
                lookahead_ms,
                params,
            } = (&doc::Effect::Limiter(limiter)).into()
            else {
                unreachable!()
            };
            assert_eq!(params.sanitized(), params);
            assert!(lookahead_ms <= super::super::limiter::MAX_LOOKAHEAD_MS);

            let gate = doc::GateSettings {
                mode: doc::GateMode::Expander {
                    ratio: bounds(&ranges::EXPANDER_RATIO)[i],
                },
                threshold_db: bounds(&ranges::GATE_THRESHOLD_DB)[i],
                hysteresis_db: bounds(&ranges::GATE_HYSTERESIS_DB)[i],
                range_db: bounds(&ranges::GATE_RANGE_DB)[i],
                attack_ms: bounds(&ranges::GATE_ATTACK_MS)[i],
                hold_ms: bounds(&ranges::GATE_HOLD_MS)[i],
                release_ms: bounds(&ranges::GATE_RELEASE_MS)[i],
            };
            let EffectConfig::Gate(p) = (&doc::Effect::Gate(gate)).into() else {
                unreachable!()
            };
            assert_eq!(p.sanitized(), p);

            let max_time_ms = bounds(&ranges::DELAY_MAX_TIME_MS)[i];
            let delay = doc::DelaySettings {
                max_time_ms,
                time_ms: [0.0, max_time_ms][i],
                feedback: bounds(&ranges::DELAY_FEEDBACK)[i],
                mix: bounds(&ranges::UNIT)[i],
            };
            let EffectConfig::Delay { params, .. } = (&doc::Effect::Delay(delay)).into() else {
                unreachable!()
            };
            assert_eq!(params.sanitized(), params);
            assert!(max_time_ms <= super::super::delay::MAX_TIME_MS);

            let unit = bounds(&ranges::UNIT)[i];
            let reverb = doc::ReverbSettings {
                room_size: unit,
                damping: unit,
                mix: unit,
            };
            let EffectConfig::Reverb(p) = (&doc::Effect::Reverb(reverb)).into() else {
                unreachable!()
            };
            assert_eq!(p.sanitized(), p);

            let denoise = doc::DenoiseSettings {
                reduction_db: bounds(&ranges::DENOISE_REDUCTION_DB)[i],
                sensitivity_db: bounds(&ranges::DENOISE_SENSITIVITY_DB)[i],
            };
            let EffectConfig::Denoise(p) = (&doc::Effect::Denoise(denoise)).into() else {
                unreachable!()
            };
            assert_eq!(p.sanitized(), p);
        }
    }

    #[test]
    fn the_limits_match_the_engine() {
        use openrecord_domain::audio_routing::limits::{MAX_CHAIN_EFFECTS, MAX_EFFECT_CHAINS};
        assert_eq!(MAX_CHAIN_EFFECTS, super::super::chain::MAX_SLOTS);
        assert_eq!(MAX_EFFECT_CHAINS, crate::config::EFFECT_CHAIN_SLOTS);
        assert_eq!(doc::EQ_BANDS, MAX_BANDS);
    }

    #[test]
    fn parameter_changes_are_edits_and_structure_changes_rebuild() {
        let eq = doc::Effect::default_of(doc::EffectKind::Eq);
        let limiter = doc::Effect::default_of(doc::EffectKind::Limiter);
        let delay = doc::Effect::default_of(doc::EffectKind::Delay);
        let chain = doc::EffectChain::of(&[eq, limiter, delay]);
        let spec = ChainSpec::from(&chain);
        let mut out = Vec::new();
        assert!(spec.edits_to(&spec, &mut out));
        assert_eq!(out, []);

        let mut changed = chain.clone();
        changed.slots[0].bypass = true;
        changed.slots[1].mix = 0.5;
        let doc::Effect::Eq(mut settings) = eq else {
            unreachable!()
        };
        settings.bands[4] = Some(doc::EqBand {
            kind: doc::FilterKind::HighShelf,
            frequency_hz: 8000.0,
            q: 0.7,
            gain_db: 3.0,
        });
        changed.slots[0].effect = doc::Effect::Eq(settings);
        let doc::Effect::Delay(mut d) = delay else {
            unreachable!()
        };
        d.time_ms = 400.0;
        changed.slots[2].effect = doc::Effect::Delay(d);
        let target = ChainSpec::from(&changed);
        assert!(spec.edits_to(&target, &mut out));
        assert_eq!(out.len(), 4, "{out:?}");
        let mut applied = spec.clone();
        for edit in &out {
            assert!(applied.apply(*edit));
        }
        assert_eq!(applied, target);

        // Moved, added or rebuilt effects need a new chain.
        let mut out = Vec::new();
        let moved = ChainSpec::from(&doc::EffectChain::of(&[limiter, eq, delay]));
        assert!(!spec.edits_to(&moved, &mut out));
        let shorter = ChainSpec::from(&doc::EffectChain::of(&[eq, limiter]));
        assert!(!spec.edits_to(&shorter, &mut out));
        let mut longer_lookahead = chain;
        longer_lookahead.slots[1].effect = doc::Effect::Limiter(doc::LimiterSettings {
            lookahead_ms: 10.0,
            ..doc::LimiterSettings::default()
        });
        assert!(!spec.edits_to(&ChainSpec::from(&longer_lookahead), &mut out));
        assert_eq!(out, []);
    }
}
