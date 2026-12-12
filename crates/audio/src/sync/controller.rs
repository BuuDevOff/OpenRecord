//! Phase controller: steers a source's consumption rate so the audio it
//! renders stays on the media clock (ADR-0020).
//!
//! For each block the source computes the phase error `e`: the device
//! position captured at the block's pts (from the
//! [`DriftEstimator`](super::estimator::DriftEstimator)) minus the device
//! position the resampler will actually output at the block start,
//! expressed in seconds of device time. Positive means the output lags
//! (it plays older audio than it should), so the source must read faster.
//!
//! The source reads at `r̂ · (1 + u)` frames per second, where `r̂` is the
//! estimated device rate (feed-forward) and `u = Kp·e + Ki·∫e dt` a
//! proportional-integral correction. With `ė = δ − u`, where `δ` is the
//! estimate's relative error, the closed loop is
//! `ë + Kp·ė + Ki·e = 0`: the defaults `Kp = 2 s⁻¹` and `Ki = 1 s⁻²` make
//! it critically damped with a 1 s time constant, and the integral term
//! removes any constant estimate error.
//!
//! The rate is clamped to ±0.5 % of nominal; while clamped, the integral
//! only moves in the direction that leaves the clamp (anti-windup). An
//! error beyond 20 ms is not steered: the source realigns at once (a
//! *hard resync*: input skipped or silence inserted), which also resets
//! the integral.

/// Tuning of a [`PhaseController`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControllerConfig {
    /// Proportional gain, per second.
    pub kp: f64,
    /// Integral gain, per second squared.
    pub ki: f64,
    /// Largest relative deviation of the read rate from nominal.
    pub max_correction: f64,
    /// Phase error, in seconds, beyond which the source realigns instead
    /// of steering.
    pub resync_threshold_s: f64,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            kp: 2.0,
            ki: 1.0,
            max_correction: 0.005,
            resync_threshold_s: 0.020,
        }
    }
}

/// What the source should do for this block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Steer {
    /// Read at `ratio` times the nominal rate.
    Rate {
        /// Read rate over nominal rate.
        ratio: f64,
        /// Whether the clamp limited the rate.
        clamped: bool,
    },
    /// The error is too large to steer: realign.
    Resync,
}

/// Proportional-integral controller of a source's phase error.
#[derive(Debug, Clone)]
pub struct PhaseController {
    config: ControllerConfig,
    integral: f64,
}

impl PhaseController {
    /// A controller with `config`.
    #[must_use]
    pub fn new(config: ControllerConfig) -> Self {
        Self {
            config,
            integral: 0.0,
        }
    }

    /// The tuning.
    #[must_use]
    pub fn config(&self) -> ControllerConfig {
        self.config
    }

    /// Forget the integral, after the source realigned.
    pub fn reset(&mut self) {
        self.integral = 0.0;
    }

    /// The accumulated integral of the error, in seconds × seconds.
    #[must_use]
    pub fn integral(&self) -> f64 {
        self.integral
    }

    /// One step: `error_s` is the phase error in seconds (positive: the
    /// output lags), `feedforward` the estimated device rate over its
    /// nominal rate, `dt_s` the time since the previous step.
    pub fn update(&mut self, error_s: f64, feedforward: f64, dt_s: f64) -> Steer {
        let config = self.config;
        if !error_s.is_finite()
            || !feedforward.is_finite()
            || error_s.abs() > config.resync_threshold_s
        {
            self.reset();
            return Steer::Resync;
        }
        let integral = self.integral + error_s * dt_s;
        let raw = feedforward * (1.0 + config.kp * error_s + config.ki * integral);
        let low = 1.0 - config.max_correction;
        let high = 1.0 + config.max_correction;
        let ratio = raw.clamp(low, high);
        let clamped = raw > high || raw < low;
        // Integrate unless the error pushes further into the clamp.
        let deeper = (raw > high && error_s > 0.0) || (raw < low && error_s < 0.0);
        if !deeper {
            self.integral = integral;
        }
        Steer::Rate { ratio, clamped }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 0.01;

    /// Run the loop against a device `ppm` fast, with a feed-forward
    /// estimate `estimate_ppm`, for `seconds`. Returns the phase error at
    /// the end, the largest error after `settle` seconds, and resyncs.
    fn simulate(
        controller: &mut PhaseController,
        ppm: f64,
        estimate_ppm: f64,
        initial_error_s: f64,
        seconds: f64,
        settle: f64,
    ) -> (f64, f64, u32) {
        let truth = 1.0 + ppm * 1e-6;
        let feedforward = 1.0 + estimate_ppm * 1e-6;
        let mut error = initial_error_s;
        let mut worst: f64 = 0.0;
        let mut resyncs = 0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (seconds / DT).round() as u64;
        for step in 0..steps {
            match controller.update(error, feedforward, DT) {
                Steer::Rate { ratio, .. } => {
                    // The device advances at `truth`, the reader at `ratio`.
                    error += (truth - ratio) * DT;
                }
                Steer::Resync => {
                    error = 0.0;
                    resyncs += 1;
                }
            }
            #[allow(clippy::cast_precision_loss)]
            if step as f64 * DT >= settle {
                worst = worst.max(error.abs());
            }
        }
        (error, worst, resyncs)
    }

    #[test]
    fn the_integral_removes_a_wrong_estimate() {
        // No estimate at all against a device 1000 ppm fast.
        let mut controller = PhaseController::new(ControllerConfig::default());
        let (end, worst, resyncs) = simulate(&mut controller, 1000.0, 0.0, 0.0, 60.0, 10.0);
        assert_eq!(resyncs, 0);
        assert!(end.abs() < 1e-9, "{end}");
        assert!(worst < 1e-5, "{worst}");
        // The integral carries the 1000 ppm the estimate missed.
        assert!((controller.integral() - 1e-3).abs() < 1e-6);
    }

    #[test]
    fn an_initial_error_decays_with_a_bounded_overshoot() {
        let mut controller = PhaseController::new(ControllerConfig::default());
        let initial = 0.004;
        let mut error: f64 = initial;
        let mut lowest = error;
        for _ in 0..1000 {
            let Steer::Rate { ratio, clamped } = controller.update(error, 1.0, DT) else {
                panic!("no resync expected");
            };
            // Clamped only while the error is large.
            assert!(!clamped || error > 0.002, "{error}");
            error += (1.0 - ratio) * DT;
            lowest = lowest.min(error);
        }
        // A PI loop on an integrator overshoots an initial offset: from
        // rest, e(t) = e₀(1 − t)e^(−t), so at most e^(−2) ≈ 13.5 %.
        assert!(lowest > -0.2 * initial, "{lowest}");
        assert!(error.abs() < 1e-5, "{error}");
    }

    #[test]
    fn the_rate_is_clamped_and_large_errors_resync() {
        let mut controller = PhaseController::new(ControllerConfig::default());
        // 8000 ppm is beyond the ±0.5 % clamp: the error grows by 3 ms/s
        // until a resync realigns it.
        let (_, worst, resyncs) = simulate(&mut controller, 8000.0, 8000.0, 0.0, 60.0, 0.0);
        assert!(worst <= 0.020 + 0.003 * DT, "{worst}");
        assert!((7..=10).contains(&resyncs), "{resyncs} resyncs in 60 s");
        let Steer::Rate { ratio, clamped } = controller.update(0.001, 1.008, DT) else {
            panic!("no resync expected");
        };
        assert!(clamped);
        assert!((ratio - 1.005).abs() < 1e-12);
        assert_eq!(controller.update(0.021, 1.0, DT), Steer::Resync);
        assert_eq!(controller.update(f64::NAN, 1.0, DT), Steer::Resync);
        assert_eq!(controller.integral(), 0.0);
    }

    #[test]
    fn the_integral_does_not_wind_up_while_clamped() {
        let mut controller = PhaseController::new(ControllerConfig::default());
        for _ in 0..500 {
            let _ = controller.update(0.019, 1.0, DT);
        }
        // Without anti-windup the integral would be 0.019 × 5 s = 0.095.
        assert!(controller.integral() < 0.01, "{}", controller.integral());
        // Once the error changes sign, the correction reverses at once.
        let Steer::Rate { ratio, .. } = controller.update(-0.001, 1.0, DT) else {
            panic!("no resync expected");
        };
        assert!(ratio < 1.0 + 0.005);
    }
}
