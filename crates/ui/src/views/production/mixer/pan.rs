//! The pan control's scale, key steps and readout (TASK.md 6.5,
//! ADR-0074).
//!
//! A pan runs from -1 (hard left) through 0 (the centre) to 1 (hard
//! right), with the balance law of the routing: the side panned away from
//! is scaled by `1 - |pan|`, the other stays at unity. The control stores
//! whole hundredths only, and the centre exactly as `0.0`. The arrow keys
//! move it by five hundredths, the Page keys by a quarter, and Home
//! centres it.

use std::cmp::Ordering;

use gpui::SharedString;

use crate::locale::{fill, text, Key, Language};

/// Hundredths the arrow keys move.
const STEP: i16 = 5;

/// Hundredths the Page keys move.
const PAGE: i16 = 25;

/// Hundredths at either end.
const END: i16 = 100;

/// `pan` on whole hundredths within `-1.0..=1.0`; the centre, and
/// anything that is not a number, is exactly `0.0`.
#[must_use]
pub fn snap(pan: f32) -> f32 {
    from_hundredths(hundredths(pan))
}

/// `pan` in whole hundredths, from -100 to 100.
#[allow(clippy::cast_possible_truncation)]
fn hundredths(pan: f32) -> i16 {
    if pan.is_nan() {
        return 0;
    }
    // Within -100..=100 once clamped and rounded: the cast is exact.
    (pan.clamp(-1.0, 1.0) * 100.0).round() as i16
}

/// The pan of `at` hundredths, the centre exactly `0.0`.
fn from_hundredths(at: i16) -> f32 {
    let at = at.clamp(-END, END);
    if at == 0 {
        0.0
    } else {
        f32::from(at) / 100.0
    }
}

/// Where `pan` sits across the control: 0 at the left end, 0.5 at the
/// centre, 1 at the right end.
#[must_use]
pub fn position(pan: f32) -> f32 {
    f32::midpoint(snap(pan), 1.0)
}

/// The pan at `position` across the control (0 at the left end, 1 at the
/// right), on whole hundredths.
#[must_use]
pub fn pan_at(position: f32) -> f32 {
    if position.is_nan() {
        return 0.0;
    }
    snap(position.clamp(0.0, 1.0).mul_add(2.0, -1.0))
}

/// The pan a key moves the control to from `pan`, or `None` for keys it
/// does not take. Right and Up move right by five hundredths, Left and
/// Down move left, Page Up and Page Down move a quarter right and left,
/// and Home centres it. A pan between two steps moves to the next whole
/// step; the ends hold.
#[must_use]
pub fn step_for_key(pan: f32, key: &str) -> Option<f32> {
    let at = hundredths(pan);
    let right = |by: i16| at.div_euclid(by) * by + by;
    let left = |by: i16| -((-at).div_euclid(by) * by + by);
    let next = match key {
        "right" | "up" => right(STEP),
        "left" | "down" => left(STEP),
        "pageup" => right(PAGE),
        "pagedown" => left(PAGE),
        "home" => 0,
        _ => return None,
    };
    Some(from_hundredths(next))
}

/// The readout of `pan` in `language`: "C", "L25", "R100" in English. It
/// formats, so a view builds it when the pan changes, not per frame.
#[must_use]
pub fn label(pan: f32, language: Language) -> SharedString {
    said(
        pan,
        language,
        [Key::PanLeftShort, Key::PanCentreShort, Key::PanRightShort],
    )
}

/// What a screen reader says of `pan` in `language`: "Centre", "25% left",
/// "100% right" in English.
#[must_use]
pub fn spoken(pan: f32, language: Language) -> SharedString {
    said(pan, language, [Key::PanLeft, Key::PanCentre, Key::PanRight])
}

/// `pan` said with `[left, centre, right]`, whose `{at}` is how far, in
/// hundredths.
fn said(pan: f32, language: Language, [left, centre, right]: [Key; 3]) -> SharedString {
    let at = hundredths(pan);
    let key = match at.cmp(&0) {
        Ordering::Equal => return SharedString::new_static(text(centre, language)),
        Ordering::Less => left,
        Ordering::Greater => right,
    };
    SharedString::from(fill(key, language, &[("at", &at.abs().to_string())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(pan: f32, key: &str) -> f32 {
        step_for_key(pan, key).unwrap()
    }

    #[test]
    fn the_centre_is_exactly_zero_and_values_are_whole_hundredths() {
        assert_eq!(snap(0.004).to_bits(), 0.0_f32.to_bits());
        assert_eq!(snap(-0.004).to_bits(), 0.0_f32.to_bits());
        assert_eq!(snap(f32::NAN).to_bits(), 0.0_f32.to_bits());
        assert!((snap(0.333) - 0.33).abs() < 1e-6);
        assert!((snap(-2.0) + 1.0).abs() < f32::EPSILON);
        assert!((snap(7.0) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_control_runs_from_hard_left_to_hard_right() {
        assert!((position(-1.0)).abs() < 1e-6);
        assert!((position(0.0) - 0.5).abs() < 1e-6);
        assert!((position(1.0) - 1.0).abs() < 1e-6);
        assert!((pan_at(0.0) + 1.0).abs() < 1e-6);
        assert_eq!(pan_at(0.5).to_bits(), 0.0_f32.to_bits());
        assert!((pan_at(1.0) - 1.0).abs() < 1e-6);
        assert!((pan_at(0.625) - 0.25).abs() < 1e-6);
        assert!((pan_at(-3.0) + 1.0).abs() < 1e-6);
        assert_eq!(pan_at(f32::NAN).to_bits(), 0.0_f32.to_bits());
        for pan in [-1.0, -0.4, 0.0, 0.25, 1.0_f32] {
            assert!((pan_at(position(pan)) - pan).abs() < 1e-6, "{pan}");
        }
    }

    #[test]
    fn keys_move_five_hundredths_page_a_quarter_and_home_centres() {
        assert!((step(0.0, "right") - 0.05).abs() < 1e-6);
        assert!((step(0.0, "up") - 0.05).abs() < 1e-6);
        assert!((step(0.0, "left") + 0.05).abs() < 1e-6);
        assert!((step(0.0, "down") + 0.05).abs() < 1e-6);
        assert!((step(0.0, "pageup") - 0.25).abs() < 1e-6);
        assert!((step(0.0, "pagedown") + 0.25).abs() < 1e-6);
        assert_eq!(step(0.6, "home").to_bits(), 0.0_f32.to_bits());
        // Between two steps: to the next whole one each way.
        assert!((step(0.07, "right") - 0.1).abs() < 1e-6);
        assert!((step(0.07, "left") - 0.05).abs() < 1e-6);
        assert!((step(-0.07, "right") + 0.05).abs() < 1e-6);
        assert!((step(-0.07, "left") + 0.1).abs() < 1e-6);
        // Back to the centre lands on exactly zero.
        assert_eq!(step(0.05, "left").to_bits(), 0.0_f32.to_bits());
        assert_eq!(step(-0.03, "right").to_bits(), 0.0_f32.to_bits());
        // The ends hold.
        assert!((step(1.0, "right") - 1.0).abs() < 1e-6);
        assert!((step(0.9, "pageup") - 1.0).abs() < 1e-6);
        assert!((step(-1.0, "pagedown") + 1.0).abs() < 1e-6);
        assert_eq!(step_for_key(0.0, "end"), None);
        assert_eq!(step_for_key(0.0, "tab"), None);
    }

    #[test]
    fn the_readout_names_the_side() {
        assert_eq!(label(0.0, Language::English).as_ref(), "C");
        assert_eq!(label(-0.25, Language::English).as_ref(), "L25");
        assert_eq!(label(1.0, Language::English).as_ref(), "R100");
        assert_eq!(label(0.004, Language::English).as_ref(), "C");
        assert_eq!(spoken(0.0, Language::English).as_ref(), "Centre");
        assert_eq!(spoken(-0.5, Language::English).as_ref(), "50% left");
        assert_eq!(spoken(0.05, Language::English).as_ref(), "5% right");
        assert_eq!(
            spoken(-0.5, Language::French).as_ref(),
            "50\u{a0}% à gauche"
        );
        assert_eq!(spoken(0.05, Language::French).as_ref(), "5\u{a0}% à droite");
        assert_eq!(label(-0.25, Language::French).as_ref(), "G25");
        assert_eq!(label(1.0, Language::French).as_ref(), "D100");
        assert_eq!(label(0.0, Language::French).as_ref(), "C");
    }
}
