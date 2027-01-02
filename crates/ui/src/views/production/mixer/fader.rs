//! The fader's scale: linear gain to decibels and back, the fader's
//! travel, its key steps and its readout (TASK.md 6.5, ADR-0074).
//!
//! The travel is linear in decibels from [`FLOOR_DB`] at the bottom to
//! the highest gain the routing allows ([`MAX_GAIN`], +24 dB) at the top;
//! the very bottom is silence (a gain of 0, minus infinity). Keys move
//! the fader by whole decibels; 0 dB is stored as exactly `1.0` and the
//! bottom as exactly `0.0`.

use gpui::SharedString;
use openrecord_domain::audio_routing::limits::MAX_GAIN;

use crate::locale::measured;

/// Lowest level of the travel above silence.
pub const FLOOR_DB: f32 = -60.0;

/// Level at the top of the travel: the highest gain the routing allows.
pub const TOP_DB: f32 = 24.0;

/// Decibels the arrow keys move.
const STEP_DB: f32 = 1.0;

/// Decibels the Page keys move.
const PAGE_DB: f32 = 10.0;

/// Steps of a pointer press or drag, in decibels.
const POINTER_STEP_DB: f32 = 0.5;

/// The level of `gain` in decibels; `None` for silence.
#[must_use]
pub fn gain_to_db(gain: f32) -> Option<f32> {
    (gain > 0.0).then(|| 20.0 * gain.log10())
}

/// The gain of `db` decibels, within the routing's range. 0 dB is exactly
/// `1.0`.
#[must_use]
pub fn db_to_gain(db: f32) -> f32 {
    if db >= TOP_DB {
        return MAX_GAIN;
    }
    #[allow(clippy::float_cmp)]
    if db == 0.0 {
        return 1.0;
    }
    10.0_f32.powf(db / 20.0).min(MAX_GAIN)
}

/// Where `gain` sits on the travel, from 0 (silence) to 1 (the top).
#[must_use]
pub fn position(gain: f32) -> f32 {
    match gain_to_db(gain) {
        None => 0.0,
        Some(db) => ((db - FLOOR_DB) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0),
    }
}

/// The gain at `position` (0 at the bottom, 1 at the top), on
/// half-decibel steps. The lowest half step is silence.
#[must_use]
pub fn gain_at(position: f32) -> f32 {
    let db = FLOOR_DB + position.clamp(0.0, 1.0) * (TOP_DB - FLOOR_DB);
    let snapped = (db / POINTER_STEP_DB).round() * POINTER_STEP_DB;
    if snapped < FLOOR_DB + POINTER_STEP_DB / 2.0 {
        0.0
    } else {
        db_to_gain(snapped)
    }
}

/// The gain a key moves the fader to from `gain`, or `None` for keys the
/// fader does not take. Up and Right raise one decibel, Down and Left
/// lower one, the Page keys move ten, Home goes to 0 dB and End to
/// silence. A level between two steps moves to the next whole one; the
/// Page keys land on the whole decibel nearest ten from the level.
#[must_use]
pub fn step_for_key(gain: f32, key: &str) -> Option<f32> {
    let up = |by: f32| match gain_to_db(gain) {
        None => db_to_gain(FLOOR_DB),
        Some(db) => db_to_gain(((db + 0.001) / by).floor().mul_add(by, by).min(TOP_DB)),
    };
    let down = |by: f32| match gain_to_db(gain) {
        None => 0.0,
        Some(db) => {
            let next = ((db - 0.001) / by).ceil().mul_add(by, -by);
            if next < FLOOR_DB {
                0.0
            } else {
                db_to_gain(next)
            }
        }
    };
    // Ten decibels from where it is, to the nearest whole one.
    let page = |by: f32| {
        let db = gain_to_db(gain).unwrap_or(FLOOR_DB - PAGE_DB) + by;
        if db < FLOOR_DB - 0.5 {
            0.0
        } else {
            db_to_gain(db.round().clamp(FLOOR_DB, TOP_DB))
        }
    };
    match key {
        "up" | "right" => Some(up(STEP_DB)),
        "down" | "left" => Some(down(STEP_DB)),
        "pageup" => Some(page(PAGE_DB)),
        "pagedown" => Some(page(-PAGE_DB)),
        "home" => Some(1.0),
        "end" => Some(0.0),
        _ => None,
    }
}

/// The readout of `gain`: "0.0 dB", "-6.0 dB", "+3.5 dB", "-inf dB". It
/// formats, so a view builds it when the gain changes, not per frame.
#[must_use]
pub fn label(gain: f32) -> SharedString {
    let written = match gain_to_db(gain) {
        None => "-inf dB".to_owned(),
        Some(db) => {
            let tenths = (db * 10.0).round();
            if tenths == 0.0 {
                "0.0 dB".to_owned()
            } else {
                format!("{:+.1} dB", tenths / 10.0)
            }
        }
    };
    measured(written).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(gain: f32) -> f32 {
        gain_to_db(gain).unwrap()
    }

    #[test]
    fn zero_db_is_unity_and_the_bottom_is_silence() {
        assert!((db_to_gain(0.0) - 1.0).abs() < f32::EPSILON);
        assert_eq!(db_to_gain(0.0).to_bits(), 1.0_f32.to_bits());
        assert_eq!(gain_at(0.0).to_bits(), 0.0_f32.to_bits());
        assert_eq!(gain_to_db(0.0), None);
        assert_eq!(position(0.0), 0.0);
        assert!((position(MAX_GAIN) - 1.0).abs() < 1e-6);
        assert_eq!(db_to_gain(TOP_DB + 6.0), MAX_GAIN);
        // 0 dB under the pointer is exactly unity too.
        assert_eq!(gain_at(position(1.0)).to_bits(), 1.0_f32.to_bits());
    }

    #[test]
    fn the_travel_is_linear_in_decibels() {
        for level in [-59.5, -30.0, -6.0, 0.0, 6.0, 24.0_f32] {
            let gain = db_to_gain(level);
            let at = position(gain);
            assert!((db(gain_at(at)) - level).abs() < 0.01, "{level} dB");
        }
        let half = gain_at(0.5);
        assert!((db(half) - (-18.0)).abs() < 0.01, "{}", db(half));
    }

    #[test]
    fn keys_move_whole_decibels_home_is_unity_and_end_is_silence() {
        let step = |gain, key| step_for_key(gain, key).unwrap();
        assert!((db(step(1.0, "up")) - 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "down")) + 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "right")) - 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "left")) + 1.0).abs() < 1e-4);
        assert!((db(step(1.0, "pageup")) - 10.0).abs() < 1e-4);
        assert!((db(step(1.0, "pagedown")) + 10.0).abs() < 1e-4);
        assert!((db(step(db_to_gain(1.0), "pagedown")) + 9.0).abs() < 1e-4);
        assert!((db(step(db_to_gain(-6.3), "pageup")) - 4.0).abs() < 1e-4);
        assert_eq!(step(db_to_gain(-55.0), "pagedown"), 0.0);
        assert!((db(step(0.0, "pageup")) - FLOOR_DB).abs() < 1e-3);
        assert_eq!(step(db_to_gain(20.0), "pageup"), MAX_GAIN);
        // Between two steps: to the next whole decibel each way.
        let between = db_to_gain(-6.3);
        assert!((db(step(between, "up")) + 6.0).abs() < 1e-4);
        assert!((db(step(between, "down")) + 7.0).abs() < 1e-4);
        // Exactly on a step after rounding: one whole step.
        let minus_one = step(1.0, "down");
        assert_eq!(step(minus_one, "up").to_bits(), 1.0_f32.to_bits());
        assert_eq!(step(db_to_gain(-3.0), "home").to_bits(), 1.0_f32.to_bits());
        assert_eq!(step(1.0, "end").to_bits(), 0.0_f32.to_bits());
        // From silence up to the floor, from the floor down to silence.
        assert!((db(step(0.0, "up")) - FLOOR_DB).abs() < 1e-3);
        assert_eq!(step(db_to_gain(FLOOR_DB), "down"), 0.0);
        assert_eq!(step(0.0, "down"), 0.0);
        // The top holds.
        assert_eq!(step(MAX_GAIN, "up"), MAX_GAIN);
        assert_eq!(step(MAX_GAIN, "pageup"), MAX_GAIN);
        assert_eq!(step_for_key(1.0, "a"), None);
        assert_eq!(step_for_key(1.0, "tab"), None);
    }

    #[test]
    fn the_readout_names_the_level() {
        assert_eq!(label(1.0).as_ref(), "0.0 dB");
        assert_eq!(label(0.0).as_ref(), "-inf dB");
        assert_eq!(label(db_to_gain(-6.0)).as_ref(), "-6.0 dB");
        assert_eq!(label(db_to_gain(3.5)).as_ref(), "+3.5 dB");
        assert_eq!(label(MAX_GAIN).as_ref(), "+24.0 dB");
        // A level that rounds to zero reads as 0.0, not -0.0.
        assert_eq!(label(db_to_gain(-0.01)).as_ref(), "0.0 dB");
    }
}
