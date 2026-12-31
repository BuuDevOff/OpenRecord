//! The numbers a setting's slider and its field go through.

/// The numbers a setting takes: from `min` to `max`, `step` apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberRange {
    /// The smallest.
    pub min: f64,
    /// The largest.
    pub max: f64,
    /// From one value to the next.
    pub step: f64,
}

/// Most digits after the point a value is written with.
const MOST_DECIMALS: usize = 6;

/// The digits after the point `number` needs. One that went through 32 bits
/// needs those of the number that was meant.
fn decimals_of(number: f64) -> usize {
    let mut scale = 1.0;
    for decimals in 0..MOST_DECIMALS {
        let scaled = number * scale;
        if (scaled - scaled.round()).abs() <= scaled.abs().max(1.0) * 1e-6 {
            return decimals;
        }
        scale *= 10.0;
    }
    MOST_DECIMALS
}

impl NumberRange {
    /// Steps the Page keys move by.
    const PAGE: f64 = 10.0;

    /// The value it takes that is the nearest to `value`.
    #[must_use]
    pub fn nearest(&self, value: f64) -> f64 {
        if !value.is_finite() {
            return self.min;
        }
        let steps = ((value - self.min) / self.step).round();
        let value = self.min + steps * self.step;
        value.clamp(self.min, self.max)
    }

    /// Where `value` stands, from 0 at the smallest to 1 at the largest.
    #[must_use]
    pub fn position(&self, value: f64) -> f64 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    /// The value at `position`; the ends are always reached.
    #[must_use]
    pub fn at(&self, position: f64) -> f64 {
        if position >= 1.0 {
            return self.max;
        }
        self.nearest(self.min + position.max(0.0) * (self.max - self.min))
    }

    /// The value `key` moves `value` to; `None` for a key a slider leaves.
    #[must_use]
    pub fn for_key(&self, value: f64, key: &str) -> Option<f64> {
        let steps = match key {
            "left" | "down" => -1.0,
            "right" | "up" => 1.0,
            "pagedown" => -Self::PAGE,
            "pageup" => Self::PAGE,
            "home" => return Some(self.min),
            "end" => return Some(self.max),
            _ => return None,
        };
        Some(self.nearest(value + steps * self.step))
    }

    /// `value` in decimal, with the digits its steps need.
    #[must_use]
    pub fn text(&self, value: f64) -> String {
        let needed = [self.min, self.max, self.step].map(decimals_of);
        let decimals = needed.into_iter().max().unwrap_or(0);
        let text = format!("{value:.decimals$}");
        let text = if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.')
        } else {
            &text
        };
        if text == "-0" { "0" } else { text }.to_owned()
    }

    /// The value typed as `text`, with a point or a comma; `None` when it is
    /// no number.
    #[must_use]
    pub fn typed(&self, text: &str) -> Option<f64> {
        let number: f64 = text.trim().replace(',', ".").parse().ok()?;
        number.is_finite().then(|| self.nearest(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: NumberRange = NumberRange {
        min: -10.0,
        max: 10.0,
        step: 0.5,
    };

    fn same(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }

    #[test]
    fn a_value_falls_on_a_step_within_the_ends() {
        same(HALF.nearest(3.3), 3.5);
        same(HALF.nearest(900.0), 10.0);
        same(HALF.nearest(f64::NAN), -10.0);
        same(HALF.at(0.5), 0.0);
        same(HALF.at(2.0), 10.0);
        same(HALF.position(5.0), 0.75);
        // The largest is reached even when no step falls on it.
        let odd = NumberRange {
            min: 0.0,
            max: 10.0,
            step: 3.0,
        };
        same(odd.at(1.0), 10.0);
        same(odd.at(0.9), 9.0);
    }

    #[test]
    fn keys_move_by_steps() {
        let key = |key| HALF.for_key(1.0, key).unwrap();
        same(key("right"), 1.5);
        same(key("down"), 0.5);
        same(key("pageup"), 6.0);
        same(key("home"), -10.0);
        same(key("end"), 10.0);
        assert_eq!(HALF.for_key(1.0, "a"), None);
    }

    #[test]
    fn a_number_is_written_with_the_digits_its_steps_need() {
        assert_eq!(HALF.text(3.5), "3.5");
        assert_eq!(HALF.text(3.0), "3");
        assert_eq!(HALF.text(-0.0), "0");
        // Settings of effects come from 32 bits.
        let fine = NumberRange {
            min: 0.0,
            max: 1.0,
            step: f64::from(0.01_f32),
        };
        assert_eq!(fine.text(fine.nearest(0.37)), "0.37");
        let tens = NumberRange {
            min: 0.0,
            max: 100.0,
            step: 10.0,
        };
        assert_eq!(tens.text(100.0), "100");
    }

    #[test]
    fn a_number_is_typed_with_a_point_or_a_comma() {
        assert_eq!(HALF.typed(" 2,5 "), Some(2.5));
        assert_eq!(HALF.typed("2.4"), Some(2.5));
        for wrong in ["", "two", "NaN", "inf"] {
            assert_eq!(HALF.typed(wrong), None, "{wrong}");
        }
    }
}
