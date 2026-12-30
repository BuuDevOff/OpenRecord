//! The continuous parameters of an effect as one flat list (TASK.md
//! 6.7d), so that an editor can draw a control for each without knowing
//! the effect: its name, unit, range, scale and current value.
//!
//! Choices that are not numbers stay with the effect's own type and get
//! their own controls: an EQ band's response and whether it is used, a
//! compressor's detector, a gate's mode. An EQ band lists its frequency
//! and Q, and its gain only for the responses that use one (shelves and
//! peaking); an expander lists its ratio.
//!
//! [`Parameter::value_at`] and [`Parameter::position_of`] map a value to
//! a control's position along its scale and back, inside the range.
//! [`Effect::with_parameter`] changes one value and checks nothing: the
//! caller checks the result ([`Effect::check`]) or hands it to the
//! routing service, which refuses a value out of range.

use std::ops::RangeInclusive;

use super::effects::{ranges, Effect, FilterKind, GateMode, EQ_BANDS};

/// Which parameter of an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParameterId {
    /// The frequency of EQ band `n` (from 0).
    EqFrequency(usize),
    /// The Q of EQ band `n`.
    EqQ(usize),
    /// The gain of EQ band `n`.
    EqGain(usize),
    /// Compressor or gate threshold.
    Threshold,
    /// Compressor ratio.
    Ratio,
    /// Compressor knee.
    Knee,
    /// Compressor or gate attack.
    Attack,
    /// Compressor, limiter or gate release.
    Release,
    /// Compressor makeup gain.
    Makeup,
    /// Limiter lookahead.
    Lookahead,
    /// Limiter ceiling.
    Ceiling,
    /// Gate hysteresis.
    Hysteresis,
    /// Gate range.
    Range,
    /// Gate hold.
    Hold,
    /// Expander ratio.
    ExpanderRatio,
    /// Delay: longest time.
    MaxTime,
    /// Delay time.
    Time,
    /// Delay feedback.
    Feedback,
    /// Delay or reverb: wet share of the effect's own output (not the
    /// slot's wet/dry mix).
    Mix,
    /// Reverb room size.
    RoomSize,
    /// Reverb damping.
    Damping,
    /// Noise suppression: largest reduction.
    Reduction,
    /// Noise suppression: margin above the noise floor.
    Sensitivity,
}

/// What a value measures, for its readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Decibels (a level in dBFS or a gain).
    Decibels,
    /// Milliseconds.
    Milliseconds,
    /// Hertz.
    Hertz,
    /// A ratio, such as 4:1.
    Ratio,
    /// A quality factor.
    Q,
    /// A share, `0..=1`, read as a percentage.
    Share,
}

/// How a control spreads its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scale {
    /// Evenly.
    Linear,
    /// Evenly in ratio: every doubling takes the same distance. Only for
    /// ranges above 0.
    Logarithmic,
}

/// One parameter of an effect, with its current value.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    /// Which one.
    pub id: ParameterId,
    /// Its name, such as "Threshold".
    pub name: &'static str,
    /// What it measures.
    pub unit: Unit,
    /// The values it may take. A delay's time is bounded by its longest
    /// time, so its range follows that value.
    pub range: RangeInclusive<f32>,
    /// How a control spreads the range.
    pub scale: Scale,
    /// Whether changing it rebuilds the effect in the engine (a new
    /// chain fades in) instead of moving smoothly.
    pub rebuilds: bool,
    /// The current value.
    pub value: f32,
}

impl Parameter {
    /// Where `value` sits on a control of this parameter, from 0 at the
    /// start of the range to 1 at its end, along its scale. A value
    /// outside the range is placed at the nearer end.
    #[must_use]
    pub fn position_of(&self, value: f32) -> f32 {
        let (low, high) = (*self.range.start(), *self.range.end());
        let value = if value.is_nan() {
            low
        } else {
            value.clamp(low, high)
        };
        let position = match self.scale {
            Scale::Logarithmic if low > 0.0 => (value / low).ln() / (high / low).ln(),
            _ => (value - low) / (high - low),
        };
        if position.is_finite() {
            position.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Where the current value sits ([`position_of`](Self::position_of)).
    #[must_use]
    pub fn position(&self) -> f32 {
        self.position_of(self.value)
    }

    /// The value at `position` (`0..=1`, clamped; NaN reads as 0), always
    /// inside the range: rounding at the ends cannot step out of it.
    #[must_use]
    pub fn value_at(&self, position: f32) -> f32 {
        let (low, high) = (*self.range.start(), *self.range.end());
        let position = if position.is_nan() {
            0.0
        } else {
            position.clamp(0.0, 1.0)
        };
        // The ends exactly, whatever the rounding of the scale.
        if position <= 0.0 {
            return low;
        }
        if position >= 1.0 {
            return high;
        }
        let value = match self.scale {
            Scale::Logarithmic if low > 0.0 => low * (high / low).powf(position),
            _ => low + (high - low) * position,
        };
        value.clamp(low, high)
    }

    /// The value `steps` hundredths of the control away from the current
    /// one (negative for down), as a key press moves it.
    #[must_use]
    pub fn stepped(&self, steps: i16) -> f32 {
        self.value_at(self.position() + f32::from(steps) / 100.0)
    }
}

impl Effect {
    /// Every continuous parameter of the effect, in the order an editor
    /// shows them: EQ bands in order, then each effect's own order.
    #[must_use]
    pub fn parameters(&self) -> Vec<Parameter> {
        let mut effect = *self;
        let limits = *self;
        fields(&mut effect)
            .into_iter()
            .map(|(id, value)| describe(id, *value, &limits))
            .collect()
    }

    /// The effect with parameter `id` set to `value`, or `None` when the
    /// effect has no such parameter (another effect's, an unused EQ band,
    /// an EQ gain on a pass filter, a ratio on a gate). The value is not
    /// checked.
    #[must_use]
    pub fn with_parameter(&self, id: ParameterId, value: f32) -> Option<Effect> {
        let mut effect = *self;
        {
            let mut fields = fields(&mut effect);
            let (_, slot) = fields.iter_mut().find(|(field, _)| *field == id)?;
            **slot = value;
        }
        Some(effect)
    }
}

/// The parameters of `effect` with the values they live in.
fn fields(effect: &mut Effect) -> Vec<(ParameterId, &mut f32)> {
    use ParameterId as P;
    match effect {
        Effect::Eq(eq) => {
            let mut fields = Vec::with_capacity(EQ_BANDS * 3);
            for (index, band) in eq.bands.iter_mut().enumerate() {
                if let Some(band) = band {
                    let has_gain = matches!(
                        band.kind,
                        FilterKind::LowShelf | FilterKind::HighShelf | FilterKind::Peaking
                    );
                    fields.push((P::EqFrequency(index), &mut band.frequency_hz));
                    fields.push((P::EqQ(index), &mut band.q));
                    if has_gain {
                        fields.push((P::EqGain(index), &mut band.gain_db));
                    }
                }
            }
            fields
        }
        Effect::Compressor(s) => vec![
            (P::Threshold, &mut s.threshold_db),
            (P::Ratio, &mut s.ratio),
            (P::Knee, &mut s.knee_db),
            (P::Attack, &mut s.attack_ms),
            (P::Release, &mut s.release_ms),
            (P::Makeup, &mut s.makeup_db),
        ],
        Effect::Limiter(s) => vec![
            (P::Ceiling, &mut s.ceiling_db),
            (P::Release, &mut s.release_ms),
            (P::Lookahead, &mut s.lookahead_ms),
        ],
        Effect::Gate(s) => {
            let mut fields = vec![
                (P::Threshold, &mut s.threshold_db),
                (P::Hysteresis, &mut s.hysteresis_db),
                (P::Range, &mut s.range_db),
                (P::Attack, &mut s.attack_ms),
                (P::Hold, &mut s.hold_ms),
                (P::Release, &mut s.release_ms),
            ];
            if let GateMode::Expander { ratio } = &mut s.mode {
                fields.push((P::ExpanderRatio, ratio));
            }
            fields
        }
        Effect::Delay(s) => vec![
            (P::Time, &mut s.time_ms),
            (P::Feedback, &mut s.feedback),
            (P::Mix, &mut s.mix),
            (P::MaxTime, &mut s.max_time_ms),
        ],
        Effect::Reverb(s) => vec![
            (P::RoomSize, &mut s.room_size),
            (P::Damping, &mut s.damping),
            (P::Mix, &mut s.mix),
        ],
        // A plugin keeps its own settings.
        Effect::Plugin(_) => Vec::new(),
        Effect::Denoise(s) => vec![
            (P::Reduction, &mut s.reduction_db),
            (P::Sensitivity, &mut s.sensitivity_db),
        ],
    }
}

/// Parameter `id` of `effect`, holding `value`.
// One arm per parameter: splitting it would only scatter the table.
#[allow(clippy::too_many_lines)]
fn describe(id: ParameterId, value: f32, effect: &Effect) -> Parameter {
    use ParameterId as P;
    use Scale::{Linear, Logarithmic};
    use Unit::{Decibels, Hertz, Milliseconds, Ratio, Share, Q};
    let (name, unit, range, scale) = match id {
        P::EqFrequency(_) => ("Frequency", Hertz, ranges::EQ_FREQUENCY_HZ, Logarithmic),
        P::EqQ(_) => ("Q", Q, ranges::EQ_Q, Logarithmic),
        P::EqGain(_) => ("Gain", Decibels, ranges::EQ_GAIN_DB, Linear),
        P::Threshold => match effect {
            Effect::Gate(_) => ("Threshold", Decibels, ranges::GATE_THRESHOLD_DB, Linear),
            _ => (
                "Threshold",
                Decibels,
                ranges::COMPRESSOR_THRESHOLD_DB,
                Linear,
            ),
        },
        P::Ratio => ("Ratio", Ratio, ranges::COMPRESSOR_RATIO, Logarithmic),
        P::Knee => ("Knee", Decibels, ranges::COMPRESSOR_KNEE_DB, Linear),
        P::Attack => match effect {
            Effect::Gate(_) => ("Attack", Milliseconds, ranges::GATE_ATTACK_MS, Linear),
            _ => ("Attack", Milliseconds, ranges::COMPRESSOR_ATTACK_MS, Linear),
        },
        P::Release => (
            "Release",
            Milliseconds,
            match effect {
                Effect::Gate(_) => ranges::GATE_RELEASE_MS,
                Effect::Limiter(_) => ranges::LIMITER_RELEASE_MS,
                _ => ranges::COMPRESSOR_RELEASE_MS,
            },
            Logarithmic,
        ),
        P::Makeup => ("Makeup", Decibels, ranges::COMPRESSOR_MAKEUP_DB, Linear),
        P::Lookahead => (
            "Lookahead",
            Milliseconds,
            ranges::LIMITER_LOOKAHEAD_MS,
            Linear,
        ),
        P::Ceiling => ("Ceiling", Decibels, ranges::LIMITER_CEILING_DB, Linear),
        P::Hysteresis => ("Hysteresis", Decibels, ranges::GATE_HYSTERESIS_DB, Linear),
        P::Range => ("Range", Decibels, ranges::GATE_RANGE_DB, Linear),
        P::Hold => ("Hold", Milliseconds, ranges::GATE_HOLD_MS, Linear),
        P::ExpanderRatio => ("Ratio", Ratio, ranges::EXPANDER_RATIO, Logarithmic),
        P::MaxTime => (
            "Longest time",
            Milliseconds,
            ranges::DELAY_MAX_TIME_MS,
            Logarithmic,
        ),
        P::Time => {
            let longest = match effect {
                Effect::Delay(s) => s.max_time_ms,
                _ => *ranges::DELAY_MAX_TIME_MS.end(),
            };
            ("Time", Milliseconds, 0.0..=longest, Linear)
        }
        P::Feedback => ("Feedback", Share, ranges::DELAY_FEEDBACK, Linear),
        P::Mix => ("Mix", Share, ranges::UNIT, Linear),
        P::RoomSize => ("Room size", Share, ranges::UNIT, Linear),
        P::Damping => ("Damping", Share, ranges::UNIT, Linear),
        P::Reduction => ("Reduction", Decibels, ranges::DENOISE_REDUCTION_DB, Linear),
        P::Sensitivity => (
            "Sensitivity",
            Decibels,
            ranges::DENOISE_SENSITIVITY_DB,
            Linear,
        ),
    };
    Parameter {
        id,
        name,
        unit,
        range,
        scale,
        rebuilds: matches!(id, P::Lookahead | P::MaxTime),
        value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::effects::{EffectKind, EqBand, EqSettings, GateSettings};

    const KINDS: [EffectKind; 7] = [
        EffectKind::Eq,
        EffectKind::Compressor,
        EffectKind::Limiter,
        EffectKind::Gate,
        EffectKind::Delay,
        EffectKind::Reverb,
        EffectKind::Denoise,
    ];

    fn eq() -> Effect {
        let band = |kind, frequency_hz| {
            Some(EqBand {
                kind,
                frequency_hz,
                q: 0.7,
                gain_db: 0.0,
            })
        };
        let mut settings = EqSettings::default();
        settings.bands[0] = band(FilterKind::HighPass, 80.0);
        settings.bands[2] = band(FilterKind::Peaking, 3000.0);
        Effect::Eq(settings)
    }

    fn expander() -> Effect {
        Effect::Gate(GateSettings {
            mode: GateMode::Expander { ratio: 2.0 },
            ..GateSettings::default()
        })
    }

    fn every_effect() -> Vec<Effect> {
        let mut effects: Vec<Effect> = KINDS.iter().map(|k| Effect::default_of(*k)).collect();
        effects.push(eq());
        effects.push(expander());
        effects
    }

    #[test]
    fn every_parameter_is_listed_with_its_value_in_range() {
        for effect in every_effect() {
            for parameter in effect.parameters() {
                assert!(
                    parameter.range.contains(&parameter.value),
                    "{:?} of {:?}",
                    parameter.id,
                    effect.kind()
                );
                if parameter.scale == Scale::Logarithmic {
                    assert!(*parameter.range.start() > 0.0, "{:?}", parameter.id);
                }
            }
        }
        // Defaults: an EQ without bands has nothing to set.
        let count = |effect: Effect| effect.parameters().len();
        assert_eq!(count(Effect::default_of(EffectKind::Eq)), 0);
        assert_eq!(count(Effect::default_of(EffectKind::Compressor)), 6);
        assert_eq!(count(Effect::default_of(EffectKind::Limiter)), 3);
        assert_eq!(count(Effect::default_of(EffectKind::Gate)), 6);
        assert_eq!(count(expander()), 7);
        assert_eq!(count(Effect::default_of(EffectKind::Delay)), 4);
        assert_eq!(count(Effect::default_of(EffectKind::Reverb)), 3);
        assert_eq!(count(Effect::default_of(EffectKind::Denoise)), 2);
    }

    #[test]
    fn an_eq_lists_its_used_bands_and_a_gain_only_where_it_acts() {
        let ids: Vec<ParameterId> = eq().parameters().iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                ParameterId::EqFrequency(0),
                ParameterId::EqQ(0),
                ParameterId::EqFrequency(2),
                ParameterId::EqQ(2),
                ParameterId::EqGain(2),
            ]
        );
        assert_eq!(eq().with_parameter(ParameterId::EqGain(0), 3.0), None);
        assert_eq!(eq().with_parameter(ParameterId::EqQ(1), 1.0), None);
    }

    #[test]
    fn both_ends_of_every_range_are_set_and_checked() {
        for effect in every_effect() {
            for parameter in effect.parameters() {
                for value in [*parameter.range.start(), *parameter.range.end()] {
                    let changed = effect
                        .with_parameter(parameter.id, value)
                        .expect("a listed parameter");
                    let read = changed
                        .parameters()
                        .into_iter()
                        .find(|p| p.id == parameter.id)
                        .expect("still listed");
                    assert_eq!(read.value.to_bits(), value.to_bits());
                    // A delay's longest time below its time is refused:
                    // the time is bounded by the longest time.
                    let delay_shrunk = matches!(
                        effect,
                        Effect::Delay(d) if parameter.id == ParameterId::MaxTime && value < d.time_ms
                    );
                    assert_eq!(
                        changed.check().is_ok(),
                        !delay_shrunk,
                        "{:?} = {value} on {:?}",
                        parameter.id,
                        effect.kind()
                    );
                }
            }
        }
    }

    fn parameter(effect: Effect, id: ParameterId) -> Parameter {
        effect
            .parameters()
            .into_iter()
            .find(|p| p.id == id)
            .expect("listed")
    }

    #[test]
    fn positions_follow_the_scale_and_stay_in_range() {
        let frequency = parameter(eq(), ParameterId::EqFrequency(2));
        // A logarithmic control puts the geometric mean in the middle.
        let middle = frequency.value_at(0.5);
        assert!(
            (middle - (10.0_f32 * 20_000.0).sqrt()).abs() < 0.01,
            "{middle}"
        );
        assert!((frequency.position_of(middle) - 0.5).abs() < 1e-5);
        let threshold = parameter(
            Effect::default_of(EffectKind::Compressor),
            ParameterId::Threshold,
        );
        // A linear one, the arithmetic mean.
        assert!((threshold.value_at(0.5) + 40.0).abs() < 1e-4);

        for effect in every_effect() {
            for parameter in effect.parameters() {
                let (low, high) = (*parameter.range.start(), *parameter.range.end());
                assert_eq!(parameter.value_at(0.0).to_bits(), low.to_bits());
                assert_eq!(parameter.value_at(1.0).to_bits(), high.to_bits());
                assert!(parameter.position_of(low).abs() < 1e-6);
                assert!((parameter.position_of(high) - 1.0).abs() < 1e-6);
                for position in [-1.0, f32::NAN, 2.0, f32::INFINITY] {
                    assert!(parameter.range.contains(&parameter.value_at(position)));
                }
                for tenth in 0_u8..=10 {
                    let position = f32::from(tenth) / 10.0;
                    let value = parameter.value_at(position);
                    assert!(parameter.range.contains(&value), "{:?}", parameter.id);
                    assert!(
                        (parameter.position_of(value) - position).abs() < 1e-4,
                        "{:?} at {position}",
                        parameter.id
                    );
                }
                // Keys move by hundredths and stop at the ends.
                let mut at_end = parameter.clone();
                at_end.value = high;
                assert_eq!(at_end.stepped(5).to_bits(), high.to_bits());
                let mut at_start = parameter.clone();
                at_start.value = low;
                assert_eq!(at_start.stepped(-5).to_bits(), low.to_bits());
                assert!(at_start.stepped(1) > low);
            }
        }
    }

    #[test]
    fn a_parameter_of_another_effect_is_not_set() {
        let limiter = Effect::default_of(EffectKind::Limiter);
        assert_eq!(limiter.with_parameter(ParameterId::Ratio, 4.0), None);
        let gate = Effect::default_of(EffectKind::Gate);
        assert_eq!(gate.with_parameter(ParameterId::ExpanderRatio, 2.0), None);
        let rebuilding: Vec<ParameterId> = every_effect()
            .iter()
            .flat_map(Effect::parameters)
            .filter(|p| p.rebuilds)
            .map(|p| p.id)
            .collect();
        assert_eq!(rebuilding, [ParameterId::Lookahead, ParameterId::MaxTime]);
    }
}
