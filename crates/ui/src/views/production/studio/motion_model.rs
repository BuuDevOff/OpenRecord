//! What the settings of a motion offer and the curve typed in them
//! (ADR-0463). Pure: no view, no service.

use openrecord_domain::studio::{Bezier, Easing, MotionPreset, Passage, Side, Turn};

use crate::locale::Key;

/// The speeds offered, in the order of the list; the last is a curve of
/// the user's, whose points are kept beside.
pub(super) const EASINGS: [Easing; 5] = [
    Easing::Linear,
    Easing::In,
    Easing::Out,
    Easing::InOut,
    Easing::Curve(Bezier::DEFAULT),
];

/// The place of `easing` in [`EASINGS`], whatever its curve.
pub(super) fn easing_index(easing: Easing) -> usize {
    match easing {
        Easing::Linear => 0,
        Easing::In => 1,
        Easing::Out => 2,
        Easing::InOut => 3,
        Easing::Curve(_) => 4,
    }
}

pub(super) const fn easing_key(easing: Easing) -> Key {
    match easing {
        Easing::Linear => Key::MotionEasingLinear,
        Easing::In => Key::MotionEasingIn,
        Easing::Out => Key::MotionEasingOut,
        Easing::InOut => Key::MotionEasingInOut,
        Easing::Curve(_) => Key::MotionEasingCurve,
    }
}

pub(super) const fn preset_key(preset: MotionPreset) -> Key {
    match preset {
        MotionPreset::Smooth => Key::MotionPresetSmooth,
        MotionPreset::Quick => Key::MotionPresetQuick,
        MotionPreset::Spring => Key::MotionPresetSpring,
        MotionPreset::Push => Key::MotionPresetPush,
    }
}

pub(super) const fn turn_key(turn: Turn) -> Key {
    match turn {
        Turn::Shortest => Key::MotionTurnShortest,
        Turn::Clockwise => Key::MotionTurnClockwise,
        Turn::Counterclockwise => Key::MotionTurnCounterclockwise,
    }
}

pub(super) const fn passage_key(passage: Passage) -> Key {
    match passage {
        Passage::Fade => Key::MotionFade,
        Passage::Slide(Side::Left) => Key::MotionLeft,
        Passage::Slide(Side::Right) => Key::MotionRight,
        Passage::Slide(Side::Top) => Key::MotionTop,
        Passage::Slide(Side::Bottom) => Key::MotionBottom,
        Passage::Scale => Key::MotionScale,
    }
}

/// `curve` as its field shows it: "0.4 0 0.2 1".
pub(super) fn curve_text(curve: Bezier) -> String {
    let points = curve
        .points()
        .map(|point| (f64::from(point) / 1000.0).to_string());
    points.join(" ")
}

/// The curve typed: four numbers between spaces, commas or semicolons, a
/// comma being also a decimal one between spaces, and the `cubic-bezier()`
/// of a style sheet.
pub(super) fn parse_curve(typed: &str) -> Option<Bezier> {
    let typed = typed.trim();
    let typed = typed
        .strip_prefix("cubic-bezier(")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(typed);
    let parts = |cut: fn(char) -> bool| -> Vec<String> {
        let parts = typed.split(cut).map(|part| part.trim_end_matches(','));
        let parts = parts.filter(|part| !part.is_empty());
        parts.map(|part| part.replace(',', ".")).collect()
    };
    let mut numbers = parts(|c| c.is_whitespace() || c == ';');
    if numbers.len() != 4 {
        numbers = parts(|c| c.is_whitespace() || c == ';' || c == ',');
    }
    let points: Vec<i16> = numbers
        .iter()
        .map(|number| thousandths(number))
        .collect::<Option<_>>()?;
    Bezier::new(points.try_into().ok()?).ok()
}

/// `number` in thousandths, rounded.
#[allow(clippy::cast_possible_truncation)] // checked just before
fn thousandths(number: &str) -> Option<i16> {
    let value = number.parse::<f64>().ok()? * 1000.0;
    (value.abs() <= 10_000.0).then(|| value.round() as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_is_read_however_it_is_written() {
        let curve = Bezier::new([300, 1400, 600, 1000]).unwrap();
        for typed in [
            "0.3 1.4 0.6 1",
            " .3, 1.4, .6, 1 ",
            "0.3,1.4,0.6,1",
            "0,3 1,4 0,6 1",
            "0,3; 1,4; 0,6; 1",
            "cubic-bezier(0.3, 1.4, 0.6, 1)",
        ] {
            assert_eq!(parse_curve(typed), Some(curve), "{typed}");
        }
        assert_eq!(parse_curve(&curve_text(curve)), Some(curve));
        assert_eq!(curve_text(curve), "0.3 1.4 0.6 1");
        for typed in [
            "",
            "1 2 3",
            "0 0 0 0 0",
            "2 0 0 0",
            "0 0 0 3",
            "a b c d",
            "nan 0 0 0",
        ] {
            assert_eq!(parse_curve(typed), None, "{typed}");
        }
    }

    #[test]
    fn every_easing_offered_is_at_its_place() {
        for (index, easing) in EASINGS.into_iter().enumerate() {
            assert_eq!(easing_index(easing), index);
        }
    }
}
