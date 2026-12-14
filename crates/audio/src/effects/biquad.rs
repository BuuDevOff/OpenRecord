//! Second-order sections from the RBJ Audio EQ Cookbook (ADR-0071).
//!
//! Coefficients and state are `f64`: a band at 20 Hz has poles within a
//! few thousandths of the unit circle at 48 kHz, where the 24-bit
//! mantissa of `f32` coefficients leaves few significant digits for the
//! distance that sets the response. The section runs in
//! transposed direct form II, which keeps state small and tolerates
//! coefficients that change between sub-blocks.

use super::{flush, DENORMAL_FLOOR};

/// Lowest band frequency, in Hz.
pub const MIN_FREQUENCY: f32 = 10.0;
/// Highest band frequency, as a fraction of the sample rate.
pub const MAX_FREQUENCY_RATIO: f64 = 0.49;
/// Smallest Q.
pub const MIN_Q: f32 = 0.1;
/// Largest Q.
pub const MAX_Q: f32 = 24.0;
/// Largest boost or cut of a shelf or peaking band, in dB.
pub const MAX_GAIN_DB: f32 = 30.0;

/// The response of a band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// Second-order low pass; `Q` sets the resonance at the cutoff.
    LowPass,
    /// Second-order high pass; `Q` sets the resonance at the cutoff.
    HighPass,
    /// Shelf below the corner frequency (half the gain at the corner).
    LowShelf,
    /// Shelf above the corner frequency (half the gain at the corner).
    HighShelf,
    /// Bell around the center frequency.
    Peaking,
}

impl FilterKind {
    /// Whether the band's gain changes its response.
    #[must_use]
    pub fn uses_gain(self) -> bool {
        matches!(self, Self::LowShelf | Self::HighShelf | Self::Peaking)
    }
}

/// Parameters of one band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandParams {
    /// Response.
    pub kind: FilterKind,
    /// Cutoff, corner or center frequency in Hz.
    pub frequency_hz: f32,
    /// Quality factor (the cookbook's Q, also for shelves).
    pub q: f32,
    /// Gain in dB (shelves and peaking only).
    pub gain_db: f32,
}

impl BandParams {
    /// A band with these parameters.
    #[must_use]
    pub fn new(kind: FilterKind, frequency_hz: f32, q: f32, gain_db: f32) -> Self {
        Self {
            kind,
            frequency_hz,
            q,
            gain_db,
        }
    }

    /// The same band with every value in range (non-finite values fall
    /// back to 1 kHz, a Q of 0.707 and 0 dB).
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            kind: self.kind,
            frequency_hz: super::sanitize(self.frequency_hz, MIN_FREQUENCY, f32::MAX, 1000.0),
            q: super::sanitize(self.q, MIN_Q, MAX_Q, std::f32::consts::FRAC_1_SQRT_2),
            gain_db: super::sanitize(self.gain_db, -MAX_GAIN_DB, MAX_GAIN_DB, 0.0),
        }
    }
}

/// Normalized biquad coefficients (`a0` = 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    /// Feed-forward coefficient of `x[n]`.
    pub b0: f64,
    /// Feed-forward coefficient of `x[n-1]`.
    pub b1: f64,
    /// Feed-forward coefficient of `x[n-2]`.
    pub b2: f64,
    /// Feedback coefficient of `y[n-1]`.
    pub a1: f64,
    /// Feedback coefficient of `y[n-2]`.
    pub a2: f64,
}

impl Coefficients {
    /// A section that passes its input unchanged.
    pub const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// Design a band at `sample_rate`. The frequency is clamped below
    /// [`MAX_FREQUENCY_RATIO`] of the sample rate. Real time: no
    /// allocation.
    #[must_use]
    pub fn design(
        kind: FilterKind,
        frequency_hz: f64,
        q: f64,
        gain_db: f64,
        sample_rate: f64,
    ) -> Self {
        if sample_rate <= 0.0 {
            return Self::IDENTITY;
        }
        let frequency =
            frequency_hz.clamp(f64::from(MIN_FREQUENCY), MAX_FREQUENCY_RATIO * sample_rate);
        let w0 = std::f64::consts::TAU * frequency / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q.max(f64::from(MIN_Q)));
        let a = 10.0_f64.powf(gain_db / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterKind::LowPass => {
                let b = 0.5 * (1.0 - cos);
                (b, 1.0 - cos, b, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            FilterKind::HighPass => {
                let b = f64::midpoint(1.0, cos);
                (b, -(1.0 + cos), b, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            FilterKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            FilterKind::LowShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + k),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - k),
                    (a + 1.0) + (a - 1.0) * cos + k,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - k,
                )
            }
            FilterKind::HighShelf => {
                let k = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + k),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - k),
                    (a + 1.0) - (a - 1.0) * cos + k,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - k,
                )
            }
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

/// The memory of one section on one channel (transposed direct form II).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BiquadState {
    s1: f64,
    s2: f64,
}

impl BiquadState {
    /// Filter one sample.
    #[inline]
    pub fn tick(&mut self, x: f64, c: &Coefficients) -> f64 {
        let y = c.b0 * x + self.s1;
        let s1 = c.b1 * x - c.a1 * y + self.s2;
        let s2 = c.b2 * x - c.a2 * y;
        // Both memories are flushed together. Flushing each on its own
        // nudges a resonant section at every zero crossing of one memory,
        // and the resonance sustains the nudges as a limit cycle.
        if s1.abs() + s2.abs() < DENORMAL_FLOOR {
            self.s1 = 0.0;
            self.s2 = 0.0;
        } else {
            self.s1 = s1;
            self.s2 = s2;
        }
        flush(y)
    }

    /// Clear the memory.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether any memory is subnormal (it never should be).
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.s1.is_subnormal() || self.s2.is_subnormal()
    }

    /// Whether the memory is exactly zero.
    #[must_use]
    pub fn is_clear(&self) -> bool {
        self.s1 == 0.0 && self.s2 == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_passes_and_state_decays_to_exact_zero() {
        let mut state = BiquadState::default();
        assert!((state.tick(0.5, &Coefficients::IDENTITY) - 0.5).abs() < f64::EPSILON);
        let c = Coefficients::design(FilterKind::LowPass, 50.0, 10.0, 0.0, 48_000.0);
        let mut state = BiquadState::default();
        state.tick(1.0, &c);
        for _ in 0..48_000 * 20 {
            let y = state.tick(0.0, &c);
            assert!(!y.is_subnormal());
            assert!(!state.has_subnormal());
        }
        assert!(state.is_clear(), "{state:?}");
    }

    #[test]
    fn out_of_range_parameters_are_clamped() {
        let p = BandParams::new(FilterKind::Peaking, f32::NAN, 1000.0, -99.0).sanitized();
        assert!((p.frequency_hz - 1000.0).abs() < f32::EPSILON);
        assert!((p.q - MAX_Q).abs() < f32::EPSILON);
        assert!((p.gain_db + MAX_GAIN_DB).abs() < f32::EPSILON);
        assert_eq!(
            Coefficients::design(FilterKind::Peaking, 1000.0, 1.0, 0.0, 0.0),
            Coefficients::IDENTITY
        );
        assert!(FilterKind::Peaking.uses_gain() && !FilterKind::LowPass.uses_gain());
    }
}
