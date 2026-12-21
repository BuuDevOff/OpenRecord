//! The input trim control's scale, key steps and readout (TASK.md 6.5,
//! ADR-0110).
//!
//! A trim is the gain of an input's device signal before anything else
//! of the input. The control runs linearly in decibels from [`FLOOR_DB`]
//! at its left end, through 0 dB at its centre, to [`TOP_DB`] at its
//! right end. The pointer sets it on half-decibel steps, the arrow keys
//! move it by whole decibels, the Page keys by [`PAGE_DB`], and Home puts
//! it back to 0 dB, stored as exactly `1.0`. The readout is the fader's
//! ("+6.0 dB").

use super::fader::{db_to_gain, gain_to_db};

/// Level at the left end of the control.
pub const FLOOR_DB: f32 = -24.0;

/// Level at the right end of the control: the highest gain the routing
/// allows.
pub const TOP_DB: f32 = 24.0;

/// Decibels the arrow keys move.
const STEP_DB: f32 = 1.0;

/// Decibels the Page keys move.
pub const PAGE_DB: f32 = 6.0;

/// Steps of a pointer press or drag, in decibels.
const POINTER_STEP_DB: f32 = 0.5;

/// The trim of `db` decibels, within the control's range: 0 dB is
/// exactly `1.0`.
fn trim_of_db(db: f32) -> f32 {
    db_to_gain(db.clamp(FLOOR_DB, TOP_DB))
}

/// The level of `trim` in decibels, within the control's range; silence
/// and anything that is not a number read as the left end.
fn db_of(trim: f32) -> f32 {
    gain_to_db(trim)
        .filter(|db| !db.is_nan())
        .map_or(FLOOR_DB, |db| db.clamp(FLOOR_DB, TOP_DB))
}

/// Where `trim` sits across the control: 0 at the left end, 0.5 at 0 dB,
/// 1 at the right end.
#[must_use]
pub fn position(trim: f32) -> f32 {
    (db_of(trim) - FLOOR_DB) / (TOP_DB - FLOOR_DB)
}

/// The trim at `position` across the control (0 at the left end, 1 at
/// the right), on half-decibel steps.
#[must_use]
pub fn trim_at(position: f32) -> f32 {
    if position.is_nan() {
        return 1.0;
    }
    let db = FLOOR_DB + position.clamp(0.0, 1.0) * (TOP_DB - FLOOR_DB);
    trim_of_db((db / POINTER_STEP_DB).round() * POINTER_STEP_DB)
}

/// The trim a key moves the control to from `trim`, or `None` for keys it
/// does not take. Right and Up raise one decibel, Left and Down lower
/// one, Page Up and Page Down move [`PAGE_DB`], and Home goes back to
/// 0 dB. A level between two steps moves to the next whole step; the
/// ends hold.
#[must_use]
pub fn step_for_key(trim: f32, key: &str) -> Option<f32> {
    let db = db_of(trim);
    // A hair of tolerance, so that a level a rounding away from a step
    // counts as on it.
    let up = |by: f32| ((db + 0.001) / by).floor().mul_add(by, by);
    let down = |by: f32| ((db - 0.001) / by).ceil().mul_add(by, -by);
    let next = match key {
        "right" | "up" => up(STEP_DB),
        "left" | "down" => down(STEP_DB),
        "pageup" => up(PAGE_DB),
        "pagedown" => down(PAGE_DB),
        "home" => 0.0,
        _ => return None,
    };
    Some(trim_of_db(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(trim: f32, key: &str) -> f32 {
        step_for_key(trim, key).unwrap()
    }

    fn db(trim: f32) -> f32 {
        gain_to_db(trim).unwrap()
    }

    #[test]
    fn the_control_runs_from_the_floor_through_unity_to_the_top() {
        assert!(position(db_to_gain(FLOOR_DB)).abs() < 1e-6);
        assert!((position(1.0) - 0.5).abs() < 1e-6);
        assert!((position(db_to_gain(TOP_DB)) - 1.0).abs() < 1e-6);
        // Silence and a number that is not one read as the left end.
        assert!(position(0.0).abs() < 1e-6);
        assert!(position(f32::NAN).abs() < 1e-6);
        assert!((position(1000.0) - 1.0).abs() < 1e-6);
        // The centre under the pointer is exactly unity.
        assert_eq!(trim_at(0.5).to_bits(), 1.0_f32.to_bits());
        assert_eq!(trim_at(f32::NAN).to_bits(), 1.0_f32.to_bits());
        assert!((db(trim_at(0.0)) - FLOOR_DB).abs() < 1e-3);
        assert!((db(trim_at(1.0)) - TOP_DB).abs() < 1e-3);
        assert!((db(trim_at(-3.0)) - FLOOR_DB).abs() < 1e-3);
    }

    #[test]
    fn the_travel_is_linear_in_decibels_on_half_decibel_steps() {
        for level in [-24.0, -12.5, -6.0, 0.0, 3.5, 24.0_f32] {
            let at = position(db_to_gain(level));
            assert!((db(trim_at(at)) - level).abs() < 0.01, "{level} dB");
        }
        // A quarter of the way: -12 dB.
        assert!((db(trim_at(0.25)) + 12.0).abs() < 0.01);
        // Between two half steps: to the nearest.
        let near = position(db_to_gain(6.2));
        assert!((db(trim_at(near)) - 6.0).abs() < 0.01);
        let near = position(db_to_gain(6.3));
        assert!((db(trim_at(near)) - 6.5).abs() < 0.01);
    }

    #[test]
    fn keys_move_whole_decibels_page_six_and_home_is_unity() {
        assert!((db(step(1.0, "up")) - 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "right")) - 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "down")) + 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "left")) + 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "pageup")) - 6.0).abs() < 1e-4);
        assert!((db(step(1.0, "pagedown")) + 6.0).abs() < 1e-4);
        // Between two steps: to the next whole one each way.
        let between = db_to_gain(2.5);
        assert!((db(step(between, "up")) - 3.0).abs() < 1e-4);
        assert!((db(step(between, "down")) - 2.0).abs() < 1e-4);
        assert!((db(step(between, "pageup")) - 6.0).abs() < 1e-4);
        assert!(db(step(between, "pagedown")).abs() < 1e-4);
        // Back to the centre lands on exactly unity.
        assert_eq!(step(step(1.0, "up"), "down").to_bits(), 1.0_f32.to_bits());
        assert_eq!(step(db_to_gain(-7.0), "home").to_bits(), 1.0_f32.to_bits());
        // The ends hold.
        let top = db_to_gain(TOP_DB);
        assert!((db(step(top, "up")) - TOP_DB).abs() < 1e-4);
        assert!((db(step(db_to_gain(21.0), "pageup")) - TOP_DB).abs() < 1e-4);
        let floor = db_to_gain(FLOOR_DB);
        assert!((db(step(floor, "down")) - FLOOR_DB).abs() < 1e-4);
        assert!((db(step(db_to_gain(-20.0), "pagedown")) - FLOOR_DB).abs() < 1e-4);
        // From silence, which no key gives, up to one step above the floor.
        assert!((db(step(0.0, "up")) - (FLOOR_DB + 1.0)).abs() < 1e-4);
        assert_eq!(step_for_key(1.0, "end"), None);
        assert_eq!(step_for_key(1.0, "tab"), None);
    }
}
