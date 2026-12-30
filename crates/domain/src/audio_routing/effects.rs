//! Effect chains of routing nodes (ADR-0071).
//!
//! A node of the routing graph (an input, a bus, a track or a processor)
//! may carry an [`EffectChain`]: effects run in order on the node's
//! pre-fader signal, each with a bypass and a wet/dry mix. This module is
//! the plain data the document stores and the editor changes; the audio
//! engine builds and runs the real effects from it.
//!
//! Every parameter has a range ([`ranges`]). Values outside it, and
//! values that are not finite, are refused here with an
//! [`EffectError`] that names the effect, the parameter, the value and
//! the range; the engine never sees them. The ranges are the ones the
//! engine's effects accept, so nothing the document holds is silently
//! clamped there.

use std::fmt;
use std::ops::RangeInclusive;

use thiserror::Error;

use super::limits::MAX_CHAIN_EFFECTS;
use super::plugin_effect::PluginEffect;

/// Bands of a parametric EQ.
pub const EQ_BANDS: usize = 8;

/// The range of every effect parameter.
pub mod ranges {
    use std::ops::RangeInclusive;

    /// EQ band frequency, in Hz.
    pub const EQ_FREQUENCY_HZ: RangeInclusive<f32> = 10.0..=20_000.0;
    /// EQ band quality factor.
    pub const EQ_Q: RangeInclusive<f32> = 0.1..=24.0;
    /// EQ band gain, in dB (shelves and peaking).
    pub const EQ_GAIN_DB: RangeInclusive<f32> = -30.0..=30.0;

    /// Compressor threshold, in dBFS.
    pub const COMPRESSOR_THRESHOLD_DB: RangeInclusive<f32> = -80.0..=0.0;
    /// Compressor ratio.
    pub const COMPRESSOR_RATIO: RangeInclusive<f32> = 1.0..=100.0;
    /// Compressor knee width, in dB.
    pub const COMPRESSOR_KNEE_DB: RangeInclusive<f32> = 0.0..=24.0;
    /// Compressor attack, in ms.
    pub const COMPRESSOR_ATTACK_MS: RangeInclusive<f32> = 0.0..=500.0;
    /// Compressor release, in ms.
    pub const COMPRESSOR_RELEASE_MS: RangeInclusive<f32> = 1.0..=5000.0;
    /// Compressor makeup gain, in dB.
    pub const COMPRESSOR_MAKEUP_DB: RangeInclusive<f32> = -24.0..=36.0;

    /// Limiter lookahead, in ms: its latency.
    pub const LIMITER_LOOKAHEAD_MS: RangeInclusive<f32> = 0.0..=50.0;
    /// Limiter ceiling, in dBFS.
    pub const LIMITER_CEILING_DB: RangeInclusive<f32> = -60.0..=0.0;
    /// Limiter release, in ms.
    pub const LIMITER_RELEASE_MS: RangeInclusive<f32> = 1.0..=5000.0;

    /// Gate threshold, in dBFS.
    pub const GATE_THRESHOLD_DB: RangeInclusive<f32> = -100.0..=0.0;
    /// Gate hysteresis, in dB.
    pub const GATE_HYSTERESIS_DB: RangeInclusive<f32> = 0.0..=24.0;
    /// Gate range (largest attenuation), in dB.
    pub const GATE_RANGE_DB: RangeInclusive<f32> = 0.0..=120.0;
    /// Gate attack, in ms.
    pub const GATE_ATTACK_MS: RangeInclusive<f32> = 0.0..=500.0;
    /// Gate hold, in ms.
    pub const GATE_HOLD_MS: RangeInclusive<f32> = 0.0..=5000.0;
    /// Gate release, in ms.
    pub const GATE_RELEASE_MS: RangeInclusive<f32> = 1.0..=5000.0;
    /// Expander ratio.
    pub const EXPANDER_RATIO: RangeInclusive<f32> = 1.0..=100.0;

    /// Longest delay time, in ms: it sizes the delay lines.
    pub const DELAY_MAX_TIME_MS: RangeInclusive<f32> = 1.0..=5000.0;
    /// Delay feedback.
    pub const DELAY_FEEDBACK: RangeInclusive<f32> = 0.0..=0.98;

    /// Reverb room size, damping and mix.
    pub const UNIT: RangeInclusive<f32> = 0.0..=1.0;

    /// Noise suppression: largest reduction, in dB.
    pub const DENOISE_REDUCTION_DB: RangeInclusive<f32> = 0.0..=60.0;
    /// Noise suppression: margin above the noise floor, in dB.
    pub const DENOISE_SENSITIVITY_DB: RangeInclusive<f32> = 0.0..=20.0;
}

/// Which effect a slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    /// Parametric EQ.
    Eq,
    /// Compressor.
    Compressor,
    /// Lookahead limiter.
    Limiter,
    /// Noise gate or downward expander.
    Gate,
    /// Feedback delay.
    Delay,
    /// Reverb.
    Reverb,
    /// Spectral noise suppression.
    Denoise,
    /// Made by this plugin (ADR-0449).
    Plugin(PluginEffect),
}

impl fmt::Display for EffectKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Eq => "EQ",
            Self::Compressor => "compressor",
            Self::Limiter => "limiter",
            Self::Gate => "gate",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
            Self::Denoise => "noise suppression",
            Self::Plugin(_) => "plugin effect",
        })
    }
}

/// Response of an EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterKind {
    /// Low pass.
    LowPass,
    /// High pass.
    HighPass,
    /// Low shelf.
    LowShelf,
    /// High shelf.
    HighShelf,
    /// Peaking (bell).
    Peaking,
}

/// One band of a parametric EQ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    /// Response.
    pub kind: FilterKind,
    /// Cutoff, corner or center frequency in Hz ([`ranges::EQ_FREQUENCY_HZ`]).
    pub frequency_hz: f32,
    /// Quality factor ([`ranges::EQ_Q`]).
    pub q: f32,
    /// Gain in dB, for shelves and peaking ([`ranges::EQ_GAIN_DB`]).
    pub gain_db: f32,
}

/// A parametric EQ.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EqSettings {
    /// The bands, `None` for an unused one.
    pub bands: [Option<EqBand>; EQ_BANDS],
}

/// Level detector of a compressor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Detector {
    /// Sample peaks.
    Peak,
    /// Mean square over 10 ms.
    Rms,
}

/// A compressor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorSettings {
    /// Level detector.
    pub detector: Detector,
    /// Threshold in dBFS.
    pub threshold_db: f32,
    /// Ratio.
    pub ratio: f32,
    /// Soft knee width in dB.
    pub knee_db: f32,
    /// Attack in ms.
    pub attack_ms: f32,
    /// Release in ms.
    pub release_ms: f32,
    /// Makeup gain in dB.
    pub makeup_db: f32,
}

impl Default for CompressorSettings {
    fn default() -> Self {
        Self {
            detector: Detector::Peak,
            threshold_db: -18.0,
            ratio: 4.0,
            knee_db: 6.0,
            attack_ms: 5.0,
            release_ms: 100.0,
            makeup_db: 0.0,
        }
    }
}

/// A lookahead limiter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterSettings {
    /// Lookahead in ms: the limiter's latency. Changing it rebuilds the
    /// chain.
    pub lookahead_ms: f32,
    /// Ceiling in dBFS.
    pub ceiling_db: f32,
    /// Release in ms.
    pub release_ms: f32,
}

impl Default for LimiterSettings {
    fn default() -> Self {
        Self {
            lookahead_ms: 5.0,
            ceiling_db: -1.0,
            release_ms: 100.0,
        }
    }
}

/// What a gate does below its threshold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GateMode {
    /// The gain drops to the range.
    Gate,
    /// The gain drops by `ratio − 1` dB per dB below the threshold, at
    /// most to the range.
    Expander {
        /// Expansion ratio ([`ranges::EXPANDER_RATIO`]).
        ratio: f32,
    },
}

/// A noise gate or downward expander.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateSettings {
    /// Gate or expander.
    pub mode: GateMode,
    /// Threshold in dBFS.
    pub threshold_db: f32,
    /// The gate closes this many dB below the threshold.
    pub hysteresis_db: f32,
    /// Largest attenuation in dB.
    pub range_db: f32,
    /// Attack in ms.
    pub attack_ms: f32,
    /// Hold in ms.
    pub hold_ms: f32,
    /// Release in ms.
    pub release_ms: f32,
}

impl Default for GateSettings {
    fn default() -> Self {
        Self {
            mode: GateMode::Gate,
            threshold_db: -45.0,
            hysteresis_db: 6.0,
            range_db: 80.0,
            attack_ms: 1.0,
            hold_ms: 50.0,
            release_ms: 100.0,
        }
    }
}

/// A feedback delay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DelaySettings {
    /// Longest time in ms: it sizes the delay lines. Changing it
    /// rebuilds the chain.
    pub max_time_ms: f32,
    /// Time in ms, in `0..=max_time_ms`.
    pub time_ms: f32,
    /// Feedback.
    pub feedback: f32,
    /// Wet share of the delay's own output.
    pub mix: f32,
}

impl Default for DelaySettings {
    fn default() -> Self {
        Self {
            max_time_ms: 1000.0,
            time_ms: 250.0,
            feedback: 0.35,
            mix: 0.3,
        }
    }
}

/// A Freeverb-style reverb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbSettings {
    /// Room size, `0..=1`.
    pub room_size: f32,
    /// High-frequency damping, `0..=1`.
    pub damping: f32,
    /// Wet share of the reverb's own output, `0..=1`.
    pub mix: f32,
}

impl Default for ReverbSettings {
    fn default() -> Self {
        Self {
            room_size: 0.5,
            damping: 0.5,
            mix: 0.25,
        }
    }
}

/// Spectral noise suppression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DenoiseSettings {
    /// Largest reduction in dB.
    pub reduction_db: f32,
    /// Margin above the noise floor in dB.
    pub sensitivity_db: f32,
}

impl Default for DenoiseSettings {
    fn default() -> Self {
        Self {
            reduction_db: 20.0,
            sensitivity_db: 6.0,
        }
    }
}

/// One effect and its settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Effect {
    /// Parametric EQ.
    Eq(EqSettings),
    /// Compressor.
    Compressor(CompressorSettings),
    /// Lookahead limiter.
    Limiter(LimiterSettings),
    /// Noise gate or downward expander.
    Gate(GateSettings),
    /// Feedback delay.
    Delay(DelaySettings),
    /// Reverb.
    Reverb(ReverbSettings),
    /// Spectral noise suppression.
    Denoise(DenoiseSettings),
    /// Made by a plugin, which keeps its own settings.
    Plugin(PluginEffect),
}

/// A parameter value outside its range, or not finite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutOfRange {
    /// The effect.
    pub effect: EffectKind,
    /// The EQ band, for a band parameter.
    pub band: Option<usize>,
    /// The parameter.
    pub parameter: &'static str,
    /// The refused value.
    pub value: f32,
    /// Lowest accepted value.
    pub min: f32,
    /// Highest accepted value.
    pub max: f32,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.effect)?;
        if let Some(band) = self.band {
            write!(f, " band {}", band + 1)?;
        }
        write!(
            f,
            " {} {} is outside {}..={}",
            self.parameter, self.value, self.min, self.max
        )
    }
}

/// Why an effect or a chain edit is refused. Nothing changed.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum EffectError {
    /// A parameter is out of range.
    #[error("{0}")]
    OutOfRange(OutOfRange),
    /// The chain already holds [`MAX_CHAIN_EFFECTS`] effects.
    #[error("a chain holds at most {max} effects")]
    ChainFull {
        /// The limit.
        max: usize,
    },
    /// No effect at this position. The message counts effects from 1,
    /// as the other effect messages do.
    #[error("there is no effect {} (the chain holds {len})", .index + 1)]
    NoSuchEffect {
        /// The position, from 0.
        index: usize,
        /// Effects in the chain.
        len: usize,
    },
    /// The new settings are for another kind of effect. The message
    /// counts effects from 1.
    #[error("effect {} is of kind {found}, not {expected}", .index + 1)]
    WrongKind {
        /// The position, from 0.
        index: usize,
        /// Kind of the effect in the chain.
        found: EffectKind,
        /// Kind of the new settings.
        expected: EffectKind,
    },
    /// Every effect chain the engine can run is in use.
    #[error("at most {max} nodes may carry effects")]
    TooManyChains {
        /// The limit.
        max: usize,
    },
}

struct Checker {
    effect: EffectKind,
    band: Option<usize>,
}

impl Checker {
    fn check(
        &self,
        parameter: &'static str,
        value: f32,
        range: &RangeInclusive<f32>,
    ) -> Result<(), EffectError> {
        if range.contains(&value) {
            Ok(())
        } else {
            Err(EffectError::OutOfRange(OutOfRange {
                effect: self.effect,
                band: self.band,
                parameter,
                value,
                min: *range.start(),
                max: *range.end(),
            }))
        }
    }
}

impl Effect {
    /// Which effect this is.
    #[must_use]
    pub fn kind(&self) -> EffectKind {
        match self {
            Self::Eq(_) => EffectKind::Eq,
            Self::Compressor(_) => EffectKind::Compressor,
            Self::Limiter(_) => EffectKind::Limiter,
            Self::Gate(_) => EffectKind::Gate,
            Self::Delay(_) => EffectKind::Delay,
            Self::Reverb(_) => EffectKind::Reverb,
            Self::Denoise(_) => EffectKind::Denoise,
            Self::Plugin(plugin) => EffectKind::Plugin(*plugin),
        }
    }

    /// The effect of `kind` with its default settings (an EQ without
    /// bands, which passes its input unchanged).
    #[must_use]
    pub fn default_of(kind: EffectKind) -> Self {
        match kind {
            EffectKind::Eq => Self::Eq(EqSettings::default()),
            EffectKind::Compressor => Self::Compressor(CompressorSettings::default()),
            EffectKind::Limiter => Self::Limiter(LimiterSettings::default()),
            EffectKind::Gate => Self::Gate(GateSettings::default()),
            EffectKind::Delay => Self::Delay(DelaySettings::default()),
            EffectKind::Reverb => Self::Reverb(ReverbSettings::default()),
            EffectKind::Denoise => Self::Denoise(DenoiseSettings::default()),
            EffectKind::Plugin(plugin) => Self::Plugin(plugin),
        }
    }

    /// Check every parameter against its range. The first value out of
    /// range is reported.
    pub fn check(&self) -> Result<(), EffectError> {
        let c = Checker {
            effect: self.kind(),
            band: None,
        };
        match self {
            Self::Eq(eq) => {
                for (index, band) in eq.bands.iter().enumerate() {
                    if let Some(band) = band {
                        let c = Checker {
                            effect: EffectKind::Eq,
                            band: Some(index),
                        };
                        c.check(
                            "frequency (Hz)",
                            band.frequency_hz,
                            &ranges::EQ_FREQUENCY_HZ,
                        )?;
                        c.check("Q", band.q, &ranges::EQ_Q)?;
                        c.check("gain (dB)", band.gain_db, &ranges::EQ_GAIN_DB)?;
                    }
                }
                Ok(())
            }
            Self::Compressor(s) => {
                c.check(
                    "threshold (dB)",
                    s.threshold_db,
                    &ranges::COMPRESSOR_THRESHOLD_DB,
                )?;
                c.check("ratio", s.ratio, &ranges::COMPRESSOR_RATIO)?;
                c.check("knee (dB)", s.knee_db, &ranges::COMPRESSOR_KNEE_DB)?;
                c.check("attack (ms)", s.attack_ms, &ranges::COMPRESSOR_ATTACK_MS)?;
                c.check("release (ms)", s.release_ms, &ranges::COMPRESSOR_RELEASE_MS)?;
                c.check("makeup (dB)", s.makeup_db, &ranges::COMPRESSOR_MAKEUP_DB)
            }
            Self::Limiter(s) => {
                c.check(
                    "lookahead (ms)",
                    s.lookahead_ms,
                    &ranges::LIMITER_LOOKAHEAD_MS,
                )?;
                c.check("ceiling (dB)", s.ceiling_db, &ranges::LIMITER_CEILING_DB)?;
                c.check("release (ms)", s.release_ms, &ranges::LIMITER_RELEASE_MS)
            }
            Self::Gate(s) => {
                if let GateMode::Expander { ratio } = s.mode {
                    c.check("ratio", ratio, &ranges::EXPANDER_RATIO)?;
                }
                c.check("threshold (dB)", s.threshold_db, &ranges::GATE_THRESHOLD_DB)?;
                c.check(
                    "hysteresis (dB)",
                    s.hysteresis_db,
                    &ranges::GATE_HYSTERESIS_DB,
                )?;
                c.check("range (dB)", s.range_db, &ranges::GATE_RANGE_DB)?;
                c.check("attack (ms)", s.attack_ms, &ranges::GATE_ATTACK_MS)?;
                c.check("hold (ms)", s.hold_ms, &ranges::GATE_HOLD_MS)?;
                c.check("release (ms)", s.release_ms, &ranges::GATE_RELEASE_MS)
            }
            Self::Delay(s) => {
                c.check(
                    "longest time (ms)",
                    s.max_time_ms,
                    &ranges::DELAY_MAX_TIME_MS,
                )?;
                // The time may not exceed the lines the longest time sizes.
                c.check("time (ms)", s.time_ms, &(0.0..=s.max_time_ms))?;
                c.check("feedback", s.feedback, &ranges::DELAY_FEEDBACK)?;
                c.check("mix", s.mix, &ranges::UNIT)
            }
            Self::Reverb(s) => {
                c.check("room size", s.room_size, &ranges::UNIT)?;
                c.check("damping", s.damping, &ranges::UNIT)?;
                c.check("mix", s.mix, &ranges::UNIT)
            }
            Self::Denoise(s) => {
                c.check(
                    "reduction (dB)",
                    s.reduction_db,
                    &ranges::DENOISE_REDUCTION_DB,
                )?;
                c.check(
                    "sensitivity (dB)",
                    s.sensitivity_db,
                    &ranges::DENOISE_SENSITIVITY_DB,
                )
            }
            Self::Plugin(_) => Ok(()),
        }
    }
}

/// One effect of a chain, with its bypass and wet/dry mix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectSlot {
    /// The effect.
    pub effect: Effect,
    /// Whether it is bypassed: the slot passes its input, delayed by the
    /// effect's latency.
    pub bypass: bool,
    /// Wet share of the slot's output, `0..=1`.
    pub mix: f32,
}

impl EffectSlot {
    /// `effect`, active and fully wet.
    #[must_use]
    pub fn new(effect: Effect) -> Self {
        Self {
            effect,
            bypass: false,
            mix: 1.0,
        }
    }

    /// Check the effect's parameters and the mix.
    pub fn check(&self) -> Result<(), EffectError> {
        Checker {
            effect: self.effect.kind(),
            band: None,
        }
        .check("wet/dry mix", self.mix, &ranges::UNIT)?;
        self.effect.check()
    }
}

/// The effects of one node, in processing order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EffectChain {
    /// The slots, at most [`MAX_CHAIN_EFFECTS`].
    pub slots: Vec<EffectSlot>,
}

impl EffectChain {
    /// A chain of `effects`, each active and fully wet.
    #[must_use]
    pub fn of(effects: &[Effect]) -> Self {
        Self {
            slots: effects.iter().copied().map(EffectSlot::new).collect(),
        }
    }

    /// Whether the chain holds no effect.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn slot_mut(&mut self, index: usize) -> Result<&mut EffectSlot, EffectError> {
        let len = self.slots.len();
        self.slots
            .get_mut(index)
            .ok_or(EffectError::NoSuchEffect { index, len })
    }

    /// Insert `slot` at `index` (the end when `None`).
    pub fn insert(&mut self, index: Option<usize>, slot: EffectSlot) -> Result<(), EffectError> {
        slot.check()?;
        if self.slots.len() >= MAX_CHAIN_EFFECTS {
            return Err(EffectError::ChainFull {
                max: MAX_CHAIN_EFFECTS,
            });
        }
        let len = self.slots.len();
        let index = index.unwrap_or(len);
        if index > len {
            return Err(EffectError::NoSuchEffect { index, len });
        }
        self.slots.insert(index, slot);
        Ok(())
    }

    /// Remove the effect at `index`.
    pub fn remove(&mut self, index: usize) -> Result<EffectSlot, EffectError> {
        self.slot_mut(index)?;
        Ok(self.slots.remove(index))
    }

    /// Move the effect at `from` to position `to` (the others keep their
    /// order).
    pub fn move_effect(&mut self, from: usize, to: usize) -> Result<(), EffectError> {
        let len = self.slots.len();
        if to >= len {
            return Err(EffectError::NoSuchEffect { index: to, len });
        }
        let slot = self.remove(from)?;
        self.slots.insert(to, slot);
        Ok(())
    }

    /// Bypass the effect at `index`, or bring it back.
    pub fn set_bypass(&mut self, index: usize, bypass: bool) -> Result<(), EffectError> {
        self.slot_mut(index)?.bypass = bypass;
        Ok(())
    }

    /// Set the wet share of the effect at `index`.
    pub fn set_mix(&mut self, index: usize, mix: f32) -> Result<(), EffectError> {
        let slot = self.slot_mut(index)?;
        let mut changed = *slot;
        changed.mix = mix;
        changed.check()?;
        *slot = changed;
        Ok(())
    }

    /// Replace the settings of the effect at `index` with `effect`, of
    /// the same kind.
    pub fn set_effect(&mut self, index: usize, effect: Effect) -> Result<(), EffectError> {
        let slot = self.slot_mut(index)?;
        let found = slot.effect.kind();
        if found != effect.kind() {
            return Err(EffectError::WrongKind {
                index,
                found,
                expected: effect.kind(),
            });
        }
        effect.check()?;
        slot.effect = effect;
        Ok(())
    }

    /// Check the length and every slot: the first problem, with the
    /// position of the slot it is in.
    pub fn check(&self) -> Result<(), (Option<usize>, EffectError)> {
        if self.slots.len() > MAX_CHAIN_EFFECTS {
            return Err((
                None,
                EffectError::ChainFull {
                    max: MAX_CHAIN_EFFECTS,
                },
            ));
        }
        for (index, slot) in self.slots.iter().enumerate() {
            slot.check().map_err(|error| (Some(index), error))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compressor() -> Effect {
        Effect::Compressor(CompressorSettings::default())
    }

    #[test]
    fn defaults_are_in_range() {
        for kind in [
            EffectKind::Eq,
            EffectKind::Compressor,
            EffectKind::Limiter,
            EffectKind::Gate,
            EffectKind::Delay,
            EffectKind::Reverb,
            EffectKind::Denoise,
        ] {
            let effect = Effect::default_of(kind);
            assert_eq!(effect.kind(), kind);
            effect.check().unwrap();
        }
    }

    #[test]
    fn out_of_range_values_are_named_with_their_range() {
        let mut settings = CompressorSettings {
            ratio: 150.0,
            ..CompressorSettings::default()
        };
        let error = Effect::Compressor(settings).check().unwrap_err();
        assert_eq!(error.to_string(), "compressor ratio 150 is outside 1..=100");
        settings.ratio = f32::NAN;
        assert!(Effect::Compressor(settings).check().is_err());

        let mut eq = EqSettings::default();
        eq.bands[2] = Some(EqBand {
            kind: FilterKind::Peaking,
            frequency_hz: 1000.0,
            q: 1.0,
            gain_db: 40.0,
        });
        assert_eq!(
            Effect::Eq(eq).check().unwrap_err().to_string(),
            "EQ band 3 gain (dB) 40 is outside -30..=30"
        );

        let delay = DelaySettings {
            max_time_ms: 500.0,
            time_ms: 600.0,
            ..DelaySettings::default()
        };
        assert_eq!(
            Effect::Delay(delay).check().unwrap_err().to_string(),
            "delay time (ms) 600 is outside 0..=500"
        );
        let gate = GateSettings {
            mode: GateMode::Expander { ratio: 0.5 },
            ..GateSettings::default()
        };
        assert!(Effect::Gate(gate).check().is_err());
    }

    #[test]
    fn chain_edits_check_before_changing_anything() {
        let mut chain = EffectChain::of(&[compressor()]);
        chain
            .insert(Some(0), EffectSlot::new(Effect::default_of(EffectKind::Eq)))
            .unwrap();
        assert_eq!(chain.slots[0].effect.kind(), EffectKind::Eq);
        let before = chain.clone();

        assert_eq!(
            chain.set_mix(1, 1.5).unwrap_err().to_string(),
            "compressor wet/dry mix 1.5 is outside 0..=1"
        );
        assert!(matches!(
            chain.set_effect(0, compressor()),
            Err(EffectError::WrongKind {
                index: 0,
                found: EffectKind::Eq,
                expected: EffectKind::Compressor
            })
        ));
        assert!(matches!(
            chain.set_bypass(5, true),
            Err(EffectError::NoSuchEffect { index: 5, len: 2 })
        ));
        // Messages count effects from 1, as validation does.
        assert_eq!(
            chain.set_bypass(2, true).unwrap_err().to_string(),
            "there is no effect 3 (the chain holds 2)"
        );
        assert_eq!(
            chain.set_effect(0, compressor()).unwrap_err().to_string(),
            "effect 1 is of kind EQ, not compressor"
        );
        assert!(chain.move_effect(0, 2).is_err());
        assert_eq!(chain, before);

        chain.move_effect(0, 1).unwrap();
        assert_eq!(chain.slots[1].effect.kind(), EffectKind::Eq);
        chain.set_bypass(1, true).unwrap();
        assert!(chain.slots[1].bypass);
        assert_eq!(chain.remove(0).unwrap().effect, compressor());
        assert_eq!(chain.slots.len(), 1);
    }

    #[test]
    fn a_chain_holds_at_most_the_limit() {
        let mut chain = EffectChain::default();
        for _ in 0..MAX_CHAIN_EFFECTS {
            chain.insert(None, EffectSlot::new(compressor())).unwrap();
        }
        assert_eq!(
            chain.insert(None, EffectSlot::new(compressor())),
            Err(EffectError::ChainFull {
                max: MAX_CHAIN_EFFECTS
            })
        );
        chain.check().unwrap();
        chain.slots.push(EffectSlot::new(compressor()));
        assert!(chain.check().is_err());
    }
}
