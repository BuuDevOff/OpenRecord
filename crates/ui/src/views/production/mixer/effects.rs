//! What the effects editor shows of a node's chain (TASK.md 6.7d,
//! ADR-0071): one row per effect, with its title, bypass, wet/dry mix and
//! one control per parameter ([`Effect::parameters`]), and the keys those
//! controls take.
//!
//! As for the strips ([`super::rows`]), every text is built when the
//! chain is read or changes, never while drawing.

// Drawn by the effects editor, which comes next; until then only the
// tests use it.
#![cfg_attr(not(test), allow(dead_code))]

use gpui::SharedString;
use openrecord_domain::audio_routing::{
    Effect, EffectChain, GateMode, Parameter, ParameterId, Unit,
};

/// The title of `effect`: its kind, or "Expander" for a gate in expander
/// mode.
pub(super) fn title(effect: &Effect) -> &'static str {
    match effect {
        Effect::Eq(_) => "EQ",
        Effect::Compressor(_) => "Compressor",
        Effect::Limiter(_) => "Limiter",
        Effect::Gate(gate) => match gate.mode {
            GateMode::Gate => "Gate",
            GateMode::Expander { .. } => "Expander",
        },
        Effect::Delay(_) => "Delay",
        Effect::Reverb(_) => "Reverb",
        Effect::Denoise(_) => "Noise suppression",
    }
}

/// The readout of `value` in `unit`: "-18.0 dB", "+2.5 dB", "5.0 ms",
/// "250 ms", "1.20 s", "80 Hz", "3.15 kHz", "4.0:1", "0.71", "35 %".
pub(super) fn readout(unit: Unit, value: f32) -> SharedString {
    match unit {
        Unit::Decibels => {
            let tenths = (value * 10.0).round();
            if tenths == 0.0 {
                SharedString::new_static("0.0 dB")
            } else if tenths > 0.0 {
                format!("+{:.1} dB", tenths / 10.0).into()
            } else {
                format!("{:.1} dB", tenths / 10.0).into()
            }
        }
        Unit::Milliseconds if value < 10.0 => format!("{value:.1} ms").into(),
        Unit::Milliseconds if value < 1000.0 => format!("{value:.0} ms").into(),
        Unit::Milliseconds => format!("{:.2} s", value / 1000.0).into(),
        Unit::Hertz if value < 1000.0 => format!("{value:.0} Hz").into(),
        Unit::Hertz if value < 10_000.0 => format!("{:.2} kHz", value / 1000.0).into(),
        Unit::Hertz => format!("{:.1} kHz", value / 1000.0).into(),
        Unit::Ratio => format!("{value:.1}:1").into(),
        Unit::Q => format!("{value:.2}").into(),
        Unit::Share => format!("{:.0} %", value * 100.0).into(),
    }
}

/// The value a key moves `parameter` to, or `None` for keys its control
/// does not take. Up and Right move a hundredth of the control, Down and
/// Left back, the Page keys a tenth, Home to the start of the range and
/// End to its end.
pub(super) fn step_for_key(parameter: &Parameter, key: &str) -> Option<f32> {
    match key {
        "up" | "right" => Some(parameter.stepped(1)),
        "down" | "left" => Some(parameter.stepped(-1)),
        "pageup" => Some(parameter.stepped(10)),
        "pagedown" => Some(parameter.stepped(-10)),
        "home" => Some(*parameter.range.start()),
        "end" => Some(*parameter.range.end()),
        _ => None,
    }
}

/// One control of an effect.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ParameterRow {
    /// The parameter, with its value.
    pub(super) parameter: Parameter,
    /// Its label, such as "Threshold" or "Band 2 frequency".
    pub(super) name: SharedString,
    /// Its value as read, such as "-18.0 dB".
    pub(super) readout: SharedString,
    /// What a screen reader says of the control, such as "Compressor
    /// threshold".
    pub(super) spoken: SharedString,
    /// Where the value sits on the control, `0..=1`.
    pub(super) position: f32,
}

impl ParameterRow {
    fn new(title: &str, parameter: Parameter) -> Self {
        // "Q" stays a capital inside a phrase.
        let lowered = if parameter.name == "Q" {
            parameter.name.to_owned()
        } else {
            parameter.name.to_lowercase()
        };
        let (name, spoken): (SharedString, SharedString) = match parameter.id {
            ParameterId::EqFrequency(band) | ParameterId::EqQ(band) | ParameterId::EqGain(band) => {
                (
                    format!("Band {} {lowered}", band + 1).into(),
                    format!("{title} band {} {lowered}", band + 1).into(),
                )
            }
            _ => (
                SharedString::new_static(parameter.name),
                format!("{title} {lowered}").into(),
            ),
        };
        Self {
            spoken,
            readout: readout(parameter.unit, parameter.value),
            position: parameter.position(),
            name,
            parameter,
        }
    }
}

/// One effect of the chain.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EffectRow {
    /// The effect as the routing holds it.
    pub(super) effect: Effect,
    /// Its title, such as "Compressor".
    pub(super) title: SharedString,
    /// Whether it is bypassed.
    pub(super) bypass: bool,
    /// What a screen reader says of the bypass button.
    pub(super) bypass_spoken: SharedString,
    /// The slot's wet share, `0..=1`.
    pub(super) mix: f32,
    /// Its readout, such as "100 %".
    pub(super) mix_readout: SharedString,
    /// What a screen reader says of the mix control.
    pub(super) mix_spoken: SharedString,
    /// One control per parameter.
    pub(super) parameters: Vec<ParameterRow>,
}

/// The rows of `chain`, in processing order. Effects of the same kind
/// are numbered in what a screen reader says ("Compressor 2"), so that
/// two of them can be told apart.
pub(super) fn rows(chain: &EffectChain) -> Vec<EffectRow> {
    chain
        .slots
        .iter()
        .enumerate()
        .map(|(index, slot)| {
            let base = title(&slot.effect);
            let same_before = chain.slots[..index]
                .iter()
                .filter(|other| title(&other.effect) == base)
                .count();
            let same = chain
                .slots
                .iter()
                .filter(|other| title(&other.effect) == base)
                .count();
            let spoken = if same > 1 {
                format!("{base} {}", same_before + 1)
            } else {
                base.to_owned()
            };
            EffectRow {
                effect: slot.effect,
                title: SharedString::new_static(base),
                bypass: slot.bypass,
                bypass_spoken: format!("Bypass {spoken}").into(),
                mix: slot.mix,
                mix_readout: readout(Unit::Share, slot.mix),
                mix_spoken: format!("Wet and dry mix of {spoken}").into(),
                parameters: slot
                    .effect
                    .parameters()
                    .into_iter()
                    .map(|parameter| ParameterRow::new(&spoken, parameter))
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        EffectKind, EqBand, EqSettings, FilterKind, GateSettings,
    };

    use super::*;

    fn text(value: SharedString) -> String {
        value.to_string()
    }

    #[test]
    fn readouts_name_the_unit_at_a_useful_precision() {
        let cases = [
            (Unit::Decibels, -18.0, "-18.0 dB"),
            (Unit::Decibels, 2.5, "+2.5 dB"),
            (Unit::Decibels, -0.01, "0.0 dB"),
            (Unit::Milliseconds, 5.0, "5.0 ms"),
            (Unit::Milliseconds, 250.0, "250 ms"),
            (Unit::Milliseconds, 1200.0, "1.20 s"),
            (Unit::Hertz, 80.0, "80 Hz"),
            (Unit::Hertz, 3150.0, "3.15 kHz"),
            (Unit::Hertz, 12_500.0, "12.5 kHz"),
            (Unit::Ratio, 4.0, "4.0:1"),
            (Unit::Q, 0.707, "0.71"),
            (Unit::Share, 0.35, "35 %"),
        ];
        for (unit, value, expected) in cases {
            assert_eq!(text(readout(unit, value)), expected, "{unit:?} {value}");
        }
    }

    #[test]
    fn keys_move_hundredths_tenths_and_to_the_ends() {
        let compressor = Effect::default_of(EffectKind::Compressor);
        let threshold = compressor
            .parameters()
            .into_iter()
            .find(|p| p.id == ParameterId::Threshold)
            .unwrap();
        // -80 to 0 dB: a hundredth is 0.8 dB.
        let up = step_for_key(&threshold, "up").unwrap();
        assert!((up - (threshold.value + 0.8)).abs() < 1e-3, "{up}");
        let page = step_for_key(&threshold, "pagedown").unwrap();
        assert!((page - (threshold.value - 8.0)).abs() < 1e-3, "{page}");
        assert_eq!(step_for_key(&threshold, "home"), Some(-80.0));
        assert_eq!(step_for_key(&threshold, "end"), Some(0.0));
        assert_eq!(step_for_key(&threshold, "a"), None);
        assert_eq!(step_for_key(&threshold, "tab"), None);
    }

    #[test]
    fn rows_name_each_control_and_number_effects_of_one_kind() {
        let mut eq = EqSettings::default();
        eq.bands[1] = Some(EqBand {
            kind: FilterKind::Peaking,
            frequency_hz: 3000.0,
            q: 1.0,
            gain_db: 2.5,
        });
        let expander = Effect::Gate(GateSettings {
            mode: GateMode::Expander { ratio: 2.0 },
            ..GateSettings::default()
        });
        let compressor = Effect::default_of(EffectKind::Compressor);
        let mut chain = EffectChain::of(&[Effect::Eq(eq), compressor, expander, compressor]);
        chain.slots[1].bypass = true;
        chain.slots[3].mix = 0.5;
        let rows = rows(&chain);

        let titles: Vec<String> = rows.iter().map(|row| text(row.title.clone())).collect();
        assert_eq!(titles, ["EQ", "Compressor", "Expander", "Compressor"]);
        let names: Vec<String> = rows[0]
            .parameters
            .iter()
            .map(|p| text(p.name.clone()))
            .collect();
        assert_eq!(names, ["Band 2 frequency", "Band 2 Q", "Band 2 gain"]);
        assert_eq!(text(rows[0].parameters[0].readout.clone()), "3.00 kHz");
        assert_eq!(
            text(rows[0].parameters[0].spoken.clone()),
            "EQ band 2 frequency"
        );

        assert!(rows[1].bypass);
        assert_eq!(text(rows[1].bypass_spoken.clone()), "Bypass Compressor 1");
        assert_eq!(
            text(rows[3].mix_spoken.clone()),
            "Wet and dry mix of Compressor 2"
        );
        assert_eq!(text(rows[3].mix_readout.clone()), "50 %");
        assert_eq!(
            text(rows[3].parameters[0].spoken.clone()),
            "Compressor 2 threshold"
        );
        assert_eq!(text(rows[2].bypass_spoken.clone()), "Bypass Expander");
        // Every control sits where its value is.
        for row in &rows {
            for control in &row.parameters {
                assert!((control.position - control.parameter.position()).abs() < f32::EPSILON);
            }
        }
    }
}
