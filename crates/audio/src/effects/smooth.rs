//! Parameter smoothing (ADR-0071).
//!
//! A [`Smoothed`] value moves linearly from where it is to a new target
//! over a fixed number of samples, then stays exactly on the target. A
//! linear ramp ends: once settled, the effect can skip the work a moving
//! parameter needs (recomputing filter coefficients, converting dB to
//! gain), and an unchanged parameter costs nothing.

/// A parameter that ramps linearly to its target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Smoothed {
    current: f64,
    target: f64,
    step: f64,
    remaining: u32,
    ramp: u32,
}

impl Smoothed {
    /// A value settled on `value`, with a ramp of one sample until
    /// [`prepare`](Self::prepare) is called.
    #[must_use]
    pub fn new(value: f64) -> Self {
        Self {
            current: value,
            target: value,
            step: 0.0,
            remaining: 0,
            ramp: 1,
        }
    }

    /// Set the ramp to `seconds` at `sample_rate` and land on the target.
    pub fn prepare(&mut self, sample_rate: f64, seconds: f64) {
        let samples = (seconds * sample_rate).round();
        self.ramp = if samples >= 1.0 {
            samples.min(f64::from(u32::MAX)) as u32
        } else {
            1
        };
        self.snap();
    }

    /// Move to `target` over the ramp, starting from the current value.
    pub fn set_target(&mut self, target: f64) {
        #[allow(clippy::float_cmp)]
        if target == self.target {
            return;
        }
        self.target = target;
        self.remaining = self.ramp;
        self.step = (target - self.current) / f64::from(self.ramp);
    }

    /// Jump to the target.
    pub fn snap(&mut self) {
        self.current = self.target;
        self.remaining = 0;
        self.step = 0.0;
    }

    /// Advance one sample and return the new value.
    #[inline]
    pub fn next_value(&mut self) -> f64 {
        self.advance(1)
    }

    /// Advance `samples` samples and return the value reached.
    #[inline]
    pub fn advance(&mut self, samples: u32) -> f64 {
        if self.remaining > 0 {
            if samples >= self.remaining {
                self.snap();
            } else {
                self.remaining -= samples;
                self.current += self.step * f64::from(samples);
            }
        }
        self.current
    }

    /// The current value.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.current
    }

    /// The target.
    #[must_use]
    pub fn target(&self) -> f64 {
        self.target
    }

    /// Whether the value sits on its target.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.remaining == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ramp_is_linear_and_ends_exactly_on_its_target() {
        let mut value = Smoothed::new(0.0);
        value.prepare(1000.0, 0.004);
        value.set_target(1.0);
        let ramp: Vec<f64> = (0..5).map(|_| value.next_value()).collect();
        assert_eq!(ramp, [0.25, 0.5, 0.75, 1.0, 1.0]);
        assert!(value.is_settled());

        // A new target mid-ramp starts from where the value is.
        value.set_target(0.0);
        assert!((value.advance(2) - 0.5).abs() < 1e-12);
        value.set_target(1.0);
        assert!((value.next_value() - 0.625).abs() < 1e-12);
        assert!((value.advance(100) - 1.0).abs() < f64::EPSILON);
        assert!((value.target() - 1.0).abs() < f64::EPSILON);
    }
}
