//! Test doubles for the engine: signal helpers, a fake device backend
//! and a simulated device clock.
//!
//! They let the engine, its hotplug handling and its real-time rules be
//! tested without audio hardware. They are public so integration tests
//! and other crates' tests can use them; production code never does.

pub mod fake_backend;
pub mod sim_device;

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
