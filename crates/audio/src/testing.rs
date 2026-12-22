//! Test doubles for the engine: signal helpers, a fake device backend
//! and a simulated device clock.
//!
//! They let the engine, its hotplug handling and its real-time rules be
//! tested without audio hardware. They are public so integration tests
//! and other crates' tests can use them; production code never does.

pub mod fake_backend;
pub mod sim_device;
pub mod wav_file;

/// A small deterministic pseudo-random generator (SplitMix64), so
/// simulated jitter is reproducible from a seed.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// A generator seeded with `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// An integer uniformly drawn from `-max..=max` (0 when `max <= 0`).
    pub fn symmetric(&mut self, max: i64) -> i64 {
        if max <= 0 {
            return 0;
        }
        let span = max.unsigned_abs() * 2 + 1;
        let draw = i64::try_from(self.next_u64() % span).unwrap_or(0);
        draw - max
    }
}

/// Signal generation and measurement.
pub mod signal {
    use std::f64::consts::TAU;

    /// `len` samples of a sine at `freq` Hz, amplitude `amplitude`,
    /// sampled at `rate` Hz.
    #[must_use]
    pub fn sine(freq: f64, amplitude: f64, rate: u32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|n| {
                #[allow(clippy::cast_precision_loss)]
                let t = n as f64 / f64::from(rate);
                #[allow(clippy::cast_possible_truncation)]
                let sample = (amplitude * (TAU * freq * t).sin()) as f32;
                sample
            })
            .collect()
    }

    /// Amplitude of the `freq` component of `samples` (Goertzel), so a
    /// sine of amplitude `a` at `freq` reads `a` when the window holds a
    /// whole number of periods.
    #[must_use]
    pub fn goertzel_amplitude(samples: &[f32], freq: f64, rate: u32) -> f64 {
        let omega = TAU * freq / f64::from(rate);
        let coefficient = 2.0 * omega.cos();
        let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
        for &sample in samples {
            let s0 = f64::from(sample) + coefficient * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = s1 * s1 + s2 * s2 - coefficient * s1 * s2;
        #[allow(clippy::cast_precision_loss)]
        let n = samples.len() as f64;
        2.0 * power.max(0.0).sqrt() / n
    }

    /// Ratio of two amplitudes in dB.
    #[must_use]
    pub fn db(ratio: f64) -> f64 {
        20.0 * ratio.log10()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn goertzel_reads_the_amplitude_of_a_pure_tone() {
            let tone = sine(1000.0, 0.5, 48_000, 48_000);
            assert!((goertzel_amplitude(&tone, 1000.0, 48_000) - 0.5).abs() < 1e-4);
            assert!(goertzel_amplitude(&tone, 1500.0, 48_000) < 1e-4);
        }
    }
}
