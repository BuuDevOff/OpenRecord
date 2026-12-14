//! Noise gate and downward expander (ADR-0071).
//!
//! The detector follows the loudest channel: it jumps up to each new
//! peak and decays with [`DETECTOR_RELEASE_SECONDS`]. Below the
//! threshold, after the hold time, the gain falls to the range (gate) or
//! by `ratio − 1` dB per dB under the threshold, at most to the range
//! (expander). The gain moves in dB with the attack time when it rises
//! and the release time when it falls. The gate has hysteresis: it opens
//! at the threshold and closes [`GateParams::hysteresis_db`] below it,
//! so a level sitting at the threshold does not chatter.

use super::smooth::Smoothed;
use super::{
    db_to_gain, flush, gain_to_db, one_pole, sanitize, AudioBlockMut, Effect, ProcessSpec,
    SMOOTHING_SECONDS,
};

/// Decay time constant of the level detector.
pub const DETECTOR_RELEASE_SECONDS: f64 = 0.02;

/// What happens below the threshold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GateMode {
    /// The gain drops to the range.
    Gate,
    /// The gain drops by `ratio − 1` dB per dB below the threshold
    /// (`ratio` in `1..=100`), at most to the range.
    Expander {
        /// Expansion ratio.
        ratio: f32,
    },
}

/// Parameters of a [`Gate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateParams {
    /// Gate or expander.
    pub mode: GateMode,
    /// Threshold in dBFS (`-100..=0`): the gate opens at this level.
    pub threshold_db: f32,
    /// The gate closes this many dB below the threshold (`0..=24`; gate
    /// mode only).
    pub hysteresis_db: f32,
    /// Largest attenuation in dB (`0..=120`).
    pub range_db: f32,
    /// Time for the gain to rise, in ms (`0..=500`).
    pub attack_ms: f32,
    /// Time the gain stays up after the level falls below the threshold,
    /// in ms (`0..=5000`).
    pub hold_ms: f32,
    /// Time for the gain to fall, in ms (`1..=5000`).
    pub release_ms: f32,
}

impl Default for GateParams {
    fn default() -> Self {
        Self {
            mode: GateMode::Gate,
            threshold_db: -45.0,
            hysteresis_db: 6.0,
            range_db: 80.0,
            attack_ms: 1.0,
            hold_ms: 50.0,
            release_ms: 100.0,
        }
    }
}

impl GateParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        let mode = match self.mode {
            GateMode::Gate => GateMode::Gate,
            GateMode::Expander { ratio } => GateMode::Expander {
                ratio: sanitize(ratio, 1.0, 100.0, 2.0),
            },
        };
        Self {
            mode,
            threshold_db: sanitize(self.threshold_db, -100.0, 0.0, d.threshold_db),
            hysteresis_db: sanitize(self.hysteresis_db, 0.0, 24.0, d.hysteresis_db),
            range_db: sanitize(self.range_db, 0.0, 120.0, d.range_db),
            attack_ms: sanitize(self.attack_ms, 0.0, 500.0, d.attack_ms),
            hold_ms: sanitize(self.hold_ms, 0.0, 5000.0, d.hold_ms),
            release_ms: sanitize(self.release_ms, 1.0, 5000.0, d.release_ms),
        }
    }
}

/// A noise gate or downward expander.
#[derive(Debug, Clone)]
pub struct Gate {
    params: GateParams,
    threshold: Smoothed,
    range: Smoothed,
    detector: f64,
    envelope: f64,
    attack: f64,
    release: f64,
    hold: u64,
    hold_left: u64,
    open: bool,
    /// Gain applied, in dB (0 or less).
    gain_db: f64,
    sample_rate: f64,
    channels: usize,
}

impl Gate {
    /// A gate with `params`, closed.
    #[must_use]
    pub fn new(params: GateParams) -> Self {
        let params = params.sanitized();
        Self {
            params,
            threshold: Smoothed::new(f64::from(params.threshold_db)),
            range: Smoothed::new(f64::from(params.range_db)),
            detector: 0.0,
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            hold: 0,
            hold_left: 0,
            open: false,
            gain_db: -f64::from(params.range_db),
            sample_rate: 0.0,
            channels: 0,
        }
    }

    /// The parameters.
    #[must_use]
    pub fn params(&self) -> GateParams {
        self.params
    }

    /// Change the parameters. Real time; threshold and range are
    /// smoothed.
    pub fn set_params(&mut self, params: GateParams) {
        self.params = params.sanitized();
        self.threshold
            .set_target(f64::from(self.params.threshold_db));
        self.range.set_target(f64::from(self.params.range_db));
        self.update_times();
    }

    /// Whether the gate is open (gate mode), or the level is above the
    /// threshold or in its hold time (expander mode).
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The gain applied to the last frame, in dB (0 or less).
    #[must_use]
    pub fn gain_db(&self) -> f64 {
        self.gain_db
    }

    /// The detector level after the last frame, in dBFS.
    #[must_use]
    pub fn level_db(&self) -> f64 {
        gain_to_db(self.envelope)
    }

    /// Whether no state is subnormal.
    #[must_use]
    pub fn state_is_normal(&self) -> bool {
        !(self.envelope.is_subnormal() || self.gain_db.is_subnormal())
    }

    fn update_times(&mut self) {
        self.detector = one_pole(DETECTOR_RELEASE_SECONDS, self.sample_rate);
        self.attack = one_pole(f64::from(self.params.attack_ms) / 1000.0, self.sample_rate);
        self.release = one_pole(f64::from(self.params.release_ms) / 1000.0, self.sample_rate);
        self.hold = (f64::from(self.params.hold_ms) / 1000.0 * self.sample_rate).round() as u64;
    }

    fn clear(&mut self) {
        self.threshold.snap();
        self.range.snap();
        self.envelope = 0.0;
        self.hold_left = 0;
        self.open = false;
        self.gain_db = -self.range.value();
    }

    /// The gain the gate moves to for detector level `level` (dB).
    fn target_db(&mut self, level: f64, threshold: f64, range: f64) -> f64 {
        match self.params.mode {
            GateMode::Gate => {
                let close = threshold - f64::from(self.params.hysteresis_db);
                if level >= threshold || (self.open && level >= close) {
                    self.open = true;
                    self.hold_left = self.hold;
                } else if self.open {
                    if self.hold_left > 0 {
                        self.hold_left -= 1;
                    } else {
                        self.open = false;
                    }
                }
                if self.open {
                    0.0
                } else {
                    -range
                }
            }
            GateMode::Expander { ratio } => {
                if level >= threshold {
                    self.open = true;
                    self.hold_left = self.hold;
                } else if self.hold_left > 0 {
                    self.hold_left -= 1;
                } else {
                    self.open = false;
                }
                if self.open {
                    0.0
                } else {
                    ((level - threshold) * (f64::from(ratio) - 1.0)).max(-range)
                }
            }
        }
    }
}

impl Effect for Gate {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels;
        self.threshold.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.range.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.update_times();
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        0
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        for n in 0..block.frames() {
            let threshold = self.threshold.next_value();
            let range = self.range.next_value();
            let peak = block.frame_peak(n, channels);
            self.envelope = if peak >= self.envelope {
                peak
            } else {
                flush(peak + self.detector * (self.envelope - peak))
            };
            let target = self.target_db(gain_to_db(self.envelope), threshold, range);
            let coefficient = if target > self.gain_db {
                self.attack
            } else {
                self.release
            };
            self.gain_db = target + flush(coefficient * (self.gain_db - target));
            let gain = db_to_gain(self.gain_db);
            for c in 0..channels {
                let x = f64::from(block.get(c, n));
                block.set(c, n, (x * gain) as f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_clamped_and_a_new_gate_is_closed() {
        let gate = Gate::new(GateParams {
            mode: GateMode::Expander { ratio: f32::NAN },
            range_db: 500.0,
            ..GateParams::default()
        });
        assert_eq!(gate.params().mode, GateMode::Expander { ratio: 2.0 });
        assert!((gate.params().range_db - 120.0).abs() < f32::EPSILON);
        assert!(!gate.is_open());
        assert!((gate.gain_db() + 120.0).abs() < f64::EPSILON);
    }
}
