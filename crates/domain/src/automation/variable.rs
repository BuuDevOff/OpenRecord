//! Comparing the values of variables.

use super::condition::Compare;

/// `text` as a number.
fn number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Whether `value` stands to `other` as `how` says. Two numbers compare as
/// numbers; other texts are only the same or not, so [`Compare::Above`] and
/// [`Compare::Below`] are then unknown.
#[must_use]
pub fn compare(value: &str, how: Compare, other: &str) -> Option<bool> {
    let numbers = number(value).zip(number(other));
    match how {
        Compare::Is => Some(numbers.map_or_else(
            || value.trim() == other.trim(),
            |(value, other)| (value - other).abs() < 1e-9,
        )),
        Compare::Above => numbers.map(|(value, other)| value > other),
        Compare::Below => numbers.map(|(value, other)| value < other),
    }
}

/// `value` with `step` added, both numbers. A value that is no number
/// counts from 0.
#[must_use]
pub(super) fn added(value: &str, step: f64) -> String {
    let sum = number(value).unwrap_or(0.0) + step;
    // Many steps of 0.1 should not write 0.30000000000000004.
    let rounded = (sum * 1e6).round() / 1e6;
    format!(
        "{}",
        if rounded.is_finite() {
            rounded + 0.0
        } else {
            0.0
        }
    )
}
