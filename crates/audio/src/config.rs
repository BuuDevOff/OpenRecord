//! Engine configuration and the fixed internal format (ADR-0019).

use std::time::Duration;

use openrecord_application::ports::audio_engine::{
    AudioEngineError, GraphPlan, MixPlan, ENGINE_BLOCK_FRAMES, ENGINE_SAMPLE_RATE,
};

/// Internal sample rate.
pub const SAMPLE_RATE: u32 = ENGINE_SAMPLE_RATE;

/// Frames per block.
pub const BLOCK_FRAMES: usize = ENGINE_BLOCK_FRAMES as usize;

/// Frames per block, as a pts step.
pub(crate) const BLOCK_PTS: i64 = ENGINE_BLOCK_FRAMES as i64;

/// Channels of a source after its channel map (input nodes are stereo).
pub const MIX_CHANNELS: usize = 2;

/// Gain parameter slots (faders, connection gains, balances): room for
/// three graphs of the largest size, the running one, one waiting in the
/// command ring and the one being compiled (ADR-0021).
pub const PARAM_SLOTS: usize = 3 * (2 * GraphPlan::MAX_NODES + GraphPlan::MAX_CONNECTIONS);

/// Meter slots: one per metered node, for three graphs of the largest
/// size.
pub const METER_SLOTS: usize = 3 * GraphPlan::MAX_NODES;

/// Effect chains the engine can run at once, one per node (ADR-0071).
pub const EFFECT_CHAIN_SLOTS: usize = 32;

/// Nanoseconds per second.
pub(crate) const NANOS_PER_SECOND: i64 = 1_000_000_000;

/// Sinc resampler settings (rubato `Async`, ADR-0019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResamplerQuality {
    /// Length of the windowed sinc filter, in taps.
    pub sinc_len: usize,
    /// Intermediate points per input sample.
    pub oversampling: usize,
}

impl Default for ResamplerQuality {
    fn default() -> Self {
        Self {
            sinc_len: 128,
            oversampling: 256,
        }
    }
}

/// Options of an [`AudioEngine`](crate::AudioEngine).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioEngineConfig {
    /// Fixed delay between the capture time of a sample and the moment
    /// the mixer processes it. Blocks are stamped with their capture
    /// time, so this adds to monitoring latency but never shifts A/V
    /// sync. 30 ms by default, 20 to 200 ms allowed. Never adaptive.
    pub latency: Duration,
    /// Most taps open at once.
    pub max_taps: usize,
    /// Resampler settings for sources not at 48 kHz.
    pub resampler: ResamplerQuality,
    /// Run 48 kHz sources through the resampler even when drift
    /// correction is off, instead of the exact passthrough.
    pub always_resample: bool,
    /// Steer every source's read rate so its audio follows the media
    /// clock (ADR-0020). On by default. Every source then goes through
    /// the resampler, 48 kHz ones included; off, 48 kHz sources pass
    /// through bit-exact and every source is read at its nominal rate,
    /// so a device whose clock drifts slowly leaves the timeline until a
    /// gap or a re-anchor.
    pub drift_correction: bool,
    /// How often the control thread wakes up without a device event.
    pub control_period: Duration,
    /// How often the tap pump moves blocks to the tap channels.
    pub tap_period: Duration,
    /// How often the control thread logs the counters (debug level).
    pub log_period: Duration,
}

impl Default for AudioEngineConfig {
    fn default() -> Self {
        Self {
            latency: Duration::from_millis(30),
            max_taps: 16,
            resampler: ResamplerQuality::default(),
            always_resample: false,
            drift_correction: true,
            control_period: Duration::from_millis(50),
            tap_period: Duration::from_millis(10),
            log_period: Duration::from_secs(10),
        }
    }
}

impl AudioEngineConfig {
    /// Shortest latency allowed.
    pub const MIN_LATENCY: Duration = Duration::from_millis(20);
    /// Longest latency allowed.
    pub const MAX_LATENCY: Duration = Duration::from_millis(200);

    /// Most sources an engine mixes.
    pub const MAX_SOURCES: usize = MixPlan::MAX_SOURCES;

    /// Check the options.
    pub fn validate(&self) -> Result<(), AudioEngineError> {
        if !(Self::MIN_LATENCY..=Self::MAX_LATENCY).contains(&self.latency) {
            return Err(AudioEngineError::InvalidPlan(format!(
                "latency {:?} is outside {:?}..={:?}",
                self.latency,
                Self::MIN_LATENCY,
                Self::MAX_LATENCY
            )));
        }
        if self.max_taps == 0 || self.resampler.sinc_len == 0 || self.resampler.oversampling == 0 {
            return Err(AudioEngineError::InvalidPlan(
                "max_taps, sinc_len and oversampling must be positive".into(),
            ));
        }
        Ok(())
    }

    /// The latency in nanoseconds.
    pub(crate) fn latency_ns(&self) -> i64 {
        i64::try_from(self.latency.as_nanos()).unwrap_or(i64::MAX)
    }
}

/// Media-clock nanoseconds of a sample index in the 48 kHz grid.
pub(crate) fn samples_to_ns(samples: i64) -> i64 {
    let ns = i128::from(samples) * i128::from(NANOS_PER_SECOND) / i128::from(SAMPLE_RATE);
    i64::try_from(ns).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
}

/// Index of the 48 kHz grid sample at or before `ns`.
pub(crate) fn ns_to_samples_floor(ns: i64) -> i64 {
    let samples =
        (i128::from(ns) * i128::from(SAMPLE_RATE)).div_euclid(i128::from(NANOS_PER_SECOND));
    i64::try_from(samples).unwrap_or(if samples < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_bounds_are_enforced() {
        let mut config = AudioEngineConfig::default();
        config.validate().unwrap();
        config.latency = Duration::from_millis(10);
        assert!(config.validate().is_err());
        config.latency = Duration::from_millis(201);
        assert!(config.validate().is_err());
        config.latency = Duration::from_millis(200);
        config.validate().unwrap();
    }

    #[test]
    fn grid_conversions_are_exact_on_the_grid() {
        assert_eq!(samples_to_ns(48_000), 1_000_000_000);
        assert_eq!(samples_to_ns(480), 10_000_000);
        assert_eq!(ns_to_samples_floor(10_000_000), 480);
        assert_eq!(ns_to_samples_floor(10_000_020), 480);
        assert_eq!(ns_to_samples_floor(-1), -1);
        assert_eq!(ns_to_samples_floor(-20_833), -1);
        assert_eq!(ns_to_samples_floor(-20_834), -2);
    }
}
