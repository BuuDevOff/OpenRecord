//! Feedback delay (ADR-0071).
//!
//! One delay line per channel. The wet signal is the line read `time`
//! samples back; what enters the line is the input plus `feedback` times
//! the wet signal, so an impulse repeats every `time` samples, each echo
//! `feedback` times the one before. With `feedback < 1` the echoes decay
//! geometrically; [`MAX_FEEDBACK`] keeps it below 1.
//!
//! The time is in milliseconds (no tempo) and is rounded to a whole
//! number of samples, so an echo lands exactly on a sample. A new time
//! does not move the read point (which would sweep the pitch): the
//! output crossfades from the old tap to the new one over
//! [`SMOOTHING_SECONDS`]. A time set while a crossfade runs waits for it
//! to end. Feedback and mix are smoothed.
//!
//! The longest time is configuration ([`Delay::new`]): it sizes the
//! delay lines, which `prepare` allocates. The delay itself is the
//! effect, not latency: [`Effect::latency`] is 0, and the dry signal
//! passes at once.

use super::smooth::Smoothed;
use super::{flush, sanitize, AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS};

/// Longest delay line, in ms.
pub const MAX_TIME_MS: f32 = 5000.0;

/// Largest feedback. Below 1, so the echoes always decay.
pub const MAX_FEEDBACK: f32 = 0.98;

/// Parameters of a [`Delay`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DelayParams {
    /// Delay time in ms (`0..=` the longest time of the delay; at least
    /// one sample).
    pub time_ms: f32,
    /// Share of the wet signal fed back (`0..=`[`MAX_FEEDBACK`]).
    pub feedback: f32,
    /// Wet share of the output (`0..=1`): `0` is the dry signal only,
    /// `1` the echoes only.
    pub mix: f32,
}

impl Default for DelayParams {
    fn default() -> Self {
        Self {
            time_ms: 250.0,
            feedback: 0.35,
            mix: 0.3,
        }
    }
}

impl DelayParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            time_ms: sanitize(self.time_ms, 0.0, MAX_TIME_MS, d.time_ms),
            feedback: sanitize(self.feedback, 0.0, MAX_FEEDBACK, d.feedback),
            mix: sanitize(self.mix, 0.0, 1.0, d.mix),
        }
    }
}

/// A feedback delay.
#[derive(Debug, Clone)]
pub struct Delay {
    params: DelayParams,
    max_time_ms: f32,
    feedback: Smoothed,
    mix: Smoothed,
    /// Tap read now, in samples.
    tap: usize,
    /// Tap being faded to, when a crossfade runs.
    next_tap: usize,
    /// Tap asked for while a crossfade runs.
    pending: Option<usize>,
    /// Position in the crossfade, 0 when none runs.
    fade_pos: u32,
    fade_len: u32,
    sample_rate: f64,
    channels: usize,
    /// Planar delay lines, `line_len` samples per channel.
    lines: Vec<f32>,
    line_len: usize,
    write: usize,
}

impl Delay {
    /// A delay whose time can reach `max_time_ms` (`1..=`[`MAX_TIME_MS`]),
    /// with `params`.
    #[must_use]
    pub fn new(max_time_ms: f32, params: DelayParams) -> Self {
        let params = params.sanitized();
        let max_time_ms = sanitize(max_time_ms, 1.0, MAX_TIME_MS, 1000.0);
        let params = DelayParams {
            time_ms: params.time_ms.min(max_time_ms),
            ..params
        };
        Self {
            params,
            max_time_ms,
            feedback: Smoothed::new(f64::from(params.feedback)),
            mix: Smoothed::new(f64::from(params.mix)),
            tap: 1,
            next_tap: 1,
            pending: None,
            fade_pos: 0,
            fade_len: 1,
            sample_rate: 0.0,
            channels: 0,
            lines: Vec::new(),
            line_len: 0,
            write: 0,
        }
    }

    /// The parameters.
    #[must_use]
    pub fn params(&self) -> DelayParams {
        self.params
    }

    /// The longest time, in ms.
    #[must_use]
    pub fn max_time_ms(&self) -> f32 {
        self.max_time_ms
    }

    /// The tap the output reads (or is fading to), in samples.
    #[must_use]
    pub fn time_samples(&self) -> usize {
        if self.fade_pos > 0 {
            self.next_tap
        } else {
            self.tap
        }
    }

    /// Change the parameters. Real time: feedback and mix are smoothed,
    /// a new time crossfades between taps.
    pub fn set_params(&mut self, params: DelayParams) {
        let params = params.sanitized();
        self.params = DelayParams {
            time_ms: params.time_ms.min(self.max_time_ms),
            ..params
        };
        self.feedback.set_target(f64::from(self.params.feedback));
        self.mix.set_target(f64::from(self.params.mix));
        if self.sample_rate > 0.0 {
            let tap = self.tap_of(self.params.time_ms);
            self.request_tap(tap);
        }
    }

    fn tap_of(&self, time_ms: f32) -> usize {
        let samples = (f64::from(time_ms) / 1000.0 * self.sample_rate).round() as usize;
        samples.clamp(1, self.line_len.saturating_sub(1).max(1))
    }

    fn request_tap(&mut self, tap: usize) {
        if self.fade_pos > 0 {
            self.pending = if tap == self.next_tap {
                None
            } else {
                Some(tap)
            };
        } else if tap != self.tap {
            self.next_tap = tap;
            self.fade_pos = 1;
        }
    }

    fn clear(&mut self) {
        self.lines.fill(0.0);
        self.write = 0;
        self.feedback.snap();
        self.mix.snap();
        if self.sample_rate > 0.0 {
            self.tap = self.tap_of(self.params.time_ms);
        }
        self.next_tap = self.tap;
        self.pending = None;
        self.fade_pos = 0;
    }

    /// Whether the delay lines hold only zeros.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.lines.iter().all(|&x| x == 0.0)
    }
}

impl Effect for Delay {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels;
        // One sample more than the longest tap: the write position never
        // meets the read position.
        self.line_len =
            (f64::from(self.max_time_ms) / 1000.0 * self.sample_rate).round() as usize + 2;
        self.lines = vec![0.0; self.channels * self.line_len];
        self.fade_len = (SMOOTHING_SECONDS * self.sample_rate).round().max(1.0) as u32;
        self.feedback.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.mix.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        0
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 || self.line_len == 0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        let len = self.line_len;
        for n in 0..block.frames() {
            let feedback = self.feedback.next_value();
            let mix = self.mix.next_value();
            // Crossfade weight of the new tap.
            let fade = if self.fade_pos > 0 {
                f64::from(self.fade_pos) / f64::from(self.fade_len)
            } else {
                0.0
            };
            let old_read = (self.write + len - self.tap) % len;
            let new_read = (self.write + len - self.next_tap) % len;
            for c in 0..channels {
                let line = &mut self.lines[c * len..(c + 1) * len];
                let x = f64::from(block.get(c, n));
                let old = f64::from(line[old_read]);
                let wet = if self.fade_pos > 0 {
                    old + (f64::from(line[new_read]) - old) * fade
                } else {
                    old
                };
                line[self.write] = flush(x + feedback * wet) as f32;
                block.set(c, n, (x * (1.0 - mix) + wet * mix) as f32);
            }
            self.write = (self.write + 1) % len;
            if self.fade_pos > 0 {
                self.fade_pos += 1;
                if self.fade_pos > self.fade_len {
                    self.tap = self.next_tap;
                    self.fade_pos = 0;
                    if let Some(tap) = self.pending.take() {
                        self.request_tap(tap);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impulse_response(params: DelayParams, frames: usize) -> Vec<f32> {
        let mut delay = Delay::new(100.0, params);
        delay.prepare(ProcessSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: frames,
        });
        let mut data = vec![0.0_f32; frames];
        data[0] = 1.0;
        let mut block = AudioBlockMut::new(&mut data, 1).unwrap();
        delay.process(&mut block);
        data
    }

    #[test]
    fn echoes_land_on_the_sample_and_decay_by_the_feedback() {
        let out = impulse_response(
            DelayParams {
                time_ms: 10.0,
                feedback: 0.5,
                mix: 1.0,
            },
            2000,
        );
        for (n, &y) in out.iter().enumerate() {
            let expected: f32 = match n {
                480 => 1.0,
                960 => 0.5,
                1440 => 0.25,
                1920 => 0.125,
                _ => 0.0,
            };
            assert_eq!(y.to_bits(), expected.to_bits(), "sample {n}");
        }
    }

    #[test]
    fn parameters_are_clamped() {
        let p = DelayParams {
            time_ms: -3.0,
            feedback: 1.5,
            mix: f32::NAN,
        }
        .sanitized();
        assert!(p.time_ms.abs() < f32::EPSILON);
        assert!((p.feedback - MAX_FEEDBACK).abs() < f32::EPSILON);
        assert!((p.mix - 0.3).abs() < f32::EPSILON);
        let delay = Delay::new(50.0, DelayParams::default());
        assert!((delay.params().time_ms - 50.0).abs() < f32::EPSILON);
    }
}
