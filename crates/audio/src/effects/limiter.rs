//! Lookahead peak limiter (ADR-0071).
//!
//! The signal is delayed by `L` lookahead samples. For every input frame
//! the limiter computes the gain that would bring its loudest channel to
//! the ceiling, `g_req[n] = min(1, ceiling / peak[n])`, and:
//!
//! 1. takes the minimum of `g_req` over the last `L + 1` frames;
//! 2. lets that minimum rise back with the release time constant, but
//!    never lets it exceed the minimum: `r[n] ≤ min(g_req[n−L..=n])`;
//! 3. averages `r` over the last `L + 1` frames, which turns every gain
//!    step into a ramp of `L + 1` samples (the attack).
//!
//! Every `r[k]` with `k` in `n−L..=n` is at most `g_req[n−L]`, because
//! each of those windows contains frame `n−L`. Their average is too, so
//! the delayed frame `x[n−L]` leaves at or below the ceiling: the
//! guarantee is structural, not tuned.
//!
//! The ceiling a frame is held to is the one in force when it **entered**
//! the delay line (ADR-0111): each frame keeps its entry ceiling beside
//! it in the line. A ceiling change therefore reaches the output one
//! latency later, on the same frames it reached at the input, and a
//! frame already in the line when the ceiling is lowered leaves at the
//! ceiling it was limited for instead of being clipped. A final clamp to
//! that entry ceiling absorbs floating-point rounding of the product;
//! [`Limiter::backstop_samples`] and [`Limiter::backstop_excess`] count
//! what it touches.
//!
//! The lookahead is configuration, fixed at [`Limiter::new`]: it sets the
//! latency and the size of the delay lines that [`Effect::prepare`]
//! allocates. The ceiling (smoothed) and the release change at run time.

use super::smooth::Smoothed;
use super::{
    db_to_gain, one_pole, sanitize, AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS,
};

/// Longest lookahead, in ms.
pub const MAX_LOOKAHEAD_MS: f32 = 50.0;

/// Parameters of a [`Limiter`] that change at run time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimiterParams {
    /// Ceiling in dBFS (`-60..=0`): no output sample peak exceeds the
    /// ceiling in force when its frame entered the limiter, one latency
    /// earlier.
    pub ceiling_db: f32,
    /// Release time in ms (`1..=5000`).
    pub release_ms: f32,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self {
            ceiling_db: -1.0,
            release_ms: 100.0,
        }
    }
}

impl LimiterParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            ceiling_db: sanitize(self.ceiling_db, -60.0, 0.0, d.ceiling_db),
            release_ms: sanitize(self.release_ms, 1.0, 5000.0, d.release_ms),
        }
    }
}

/// A fixed-capacity sliding-window minimum (monotonic deque in a ring).
#[derive(Debug, Clone, Default)]
struct SlidingMin {
    index: Vec<u64>,
    value: Vec<f64>,
    head: usize,
    len: usize,
    window: u64,
}

impl SlidingMin {
    fn prepare(&mut self, window: usize) {
        self.index = vec![0; window];
        self.value = vec![0.0; window];
        self.window = window as u64;
        self.clear();
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn slot(&self, i: usize) -> usize {
        (self.head + i) % self.index.len()
    }

    /// Add `value` at frame `n` and return the minimum of the last
    /// `window` frames.
    fn push(&mut self, n: u64, value: f64) -> f64 {
        let capacity = self.index.len();
        while self.len > 0 && self.index[self.head] + self.window <= n {
            self.head = (self.head + 1) % capacity;
            self.len -= 1;
        }
        while self.len > 0 && self.value[self.slot(self.len - 1)] >= value {
            self.len -= 1;
        }
        let back = self.slot(self.len);
        self.index[back] = n;
        self.value[back] = value;
        self.len += 1;
        self.value[self.head]
    }
}

/// A lookahead limiter.
#[derive(Debug, Clone)]
pub struct Limiter {
    params: LimiterParams,
    lookahead_ms: f32,
    lookahead: usize,
    ceiling_db: Smoothed,
    ceiling: f64,
    /// The ceiling being moved to, as a gain.
    ceiling_target: f64,
    release: f64,
    sample_rate: f64,
    channels: usize,
    /// Planar delay lines, `lookahead` samples per channel.
    delay: Vec<f32>,
    /// The ceiling (a gain) each frame in the delay line entered with.
    delay_ceiling: Vec<f64>,
    delay_pos: usize,
    minimum: SlidingMin,
    /// The last `lookahead + 1` released gains and their sum.
    average: Vec<f64>,
    average_pos: usize,
    sum: f64,
    released: f64,
    frame: u64,
    gain: f64,
    backstop: u64,
    backstop_excess: f64,
}

impl Limiter {
    /// A limiter with `lookahead_ms` of lookahead (`0..=`
    /// [`MAX_LOOKAHEAD_MS`]) and `params`.
    #[must_use]
    pub fn new(lookahead_ms: f32, params: LimiterParams) -> Self {
        let params = params.sanitized();
        Self {
            params,
            lookahead_ms: sanitize(lookahead_ms, 0.0, MAX_LOOKAHEAD_MS, 5.0),
            lookahead: 0,
            ceiling_db: Smoothed::new(f64::from(params.ceiling_db)),
            ceiling: db_to_gain(f64::from(params.ceiling_db)),
            ceiling_target: db_to_gain(f64::from(params.ceiling_db)),
            release: 0.0,
            sample_rate: 0.0,
            channels: 0,
            delay: Vec::new(),
            delay_ceiling: Vec::new(),
            delay_pos: 0,
            minimum: SlidingMin::default(),
            average: Vec::new(),
            average_pos: 0,
            sum: 0.0,
            released: 1.0,
            frame: 0,
            gain: 1.0,
            backstop: 0,
            backstop_excess: 0.0,
        }
    }

    /// The run-time parameters.
    #[must_use]
    pub fn params(&self) -> LimiterParams {
        self.params
    }

    /// Change the run-time parameters. Real time; the ceiling is
    /// smoothed.
    pub fn set_params(&mut self, params: LimiterParams) {
        self.params = params.sanitized();
        self.ceiling_db
            .set_target(f64::from(self.params.ceiling_db));
        self.ceiling_target = db_to_gain(self.ceiling_db.target());
        self.release = one_pole(f64::from(self.params.release_ms) / 1000.0, self.sample_rate);
    }

    /// The gain applied to the last frame.
    #[must_use]
    pub fn gain(&self) -> f64 {
        self.gain
    }

    /// Samples the final clamp has changed since `prepare`.
    #[must_use]
    pub fn backstop_samples(&self) -> u64 {
        self.backstop
    }

    /// The largest excess over the ceiling the final clamp has removed
    /// since `prepare`, relative to the ceiling (`|y| / ceiling − 1`).
    #[must_use]
    pub fn backstop_excess(&self) -> f64 {
        self.backstop_excess
    }

    fn clear(&mut self) {
        self.ceiling_db.snap();
        self.ceiling = db_to_gain(self.ceiling_db.value());
        self.ceiling_target = self.ceiling;
        self.delay.fill(0.0);
        self.delay_ceiling.fill(self.ceiling);
        self.delay_pos = 0;
        self.minimum.clear();
        self.average.fill(1.0);
        self.average_pos = 0;
        self.sum = self.average.len() as f64;
        self.released = 1.0;
        self.frame = 0;
        self.gain = 1.0;
    }
}

impl Effect for Limiter {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels;
        self.lookahead =
            (f64::from(self.lookahead_ms) / 1000.0 * self.sample_rate).round() as usize;
        self.ceiling_db.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.release = one_pole(f64::from(self.params.release_ms) / 1000.0, self.sample_rate);
        self.delay = vec![0.0; self.channels * self.lookahead];
        self.delay_ceiling = vec![1.0; self.lookahead];
        self.average = vec![1.0; self.lookahead + 1];
        self.minimum.prepare(self.lookahead + 1);
        self.backstop = 0;
        self.backstop_excess = 0.0;
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        self.lookahead
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        let lookahead = self.lookahead;
        let window = self.average.len() as f64;
        for n in 0..block.frames() {
            if !self.ceiling_db.is_settled() {
                self.ceiling = db_to_gain(self.ceiling_db.next_value());
            }
            // While the ceiling moves, frames entering the delay line
            // are held to the lower of where it is and where it goes.
            let entry = self.ceiling.min(self.ceiling_target);
            let peak = block.frame_peak(n, channels);
            let required = if peak > entry { entry / peak } else { 1.0 };
            let minimum = self.minimum.push(self.frame, required);
            self.frame += 1;
            self.released = if minimum < self.released {
                minimum
            } else {
                minimum + self.release * (self.released - minimum)
            };
            self.sum += self.released - self.average[self.average_pos];
            self.average[self.average_pos] = self.released;
            self.average_pos += 1;
            if self.average_pos == self.average.len() {
                // Re-add from scratch once per window, so rounding in the
                // running sum cannot build up.
                self.average_pos = 0;
                self.sum = self.average.iter().sum();
            }
            let gain = (self.sum / window).min(1.0);
            self.gain = gain;
            // The frame leaving the line is held to the ceiling it
            // entered with: `gain ≤ entry / peak` for that frame.
            let limit = if lookahead == 0 {
                entry
            } else {
                let held = self.delay_ceiling[self.delay_pos];
                self.delay_ceiling[self.delay_pos] = entry;
                held
            };

            for c in 0..channels {
                let input = block.get(c, n);
                let delayed = if lookahead == 0 {
                    input
                } else {
                    let slot = c * lookahead + self.delay_pos;
                    let out = self.delay[slot];
                    self.delay[slot] = input;
                    out
                };
                let mut y = f64::from(delayed) * gain;
                if y.abs() > limit {
                    self.backstop_excess = self.backstop_excess.max(y.abs() / limit - 1.0);
                    y = limit.copysign(y);
                    self.backstop += 1;
                }
                let mut sample = y as f32;
                // Rounding to `f32` may land one ulp above the ceiling.
                while f64::from(sample.abs()) > limit {
                    sample = f32::from_bits(sample.to_bits() - 1);
                }
                block.set(c, n, sample);
            }
            if lookahead > 0 {
                self.delay_pos = (self.delay_pos + 1) % lookahead;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sliding_minimum_follows_its_window() {
        let mut min = SlidingMin::default();
        min.prepare(3);
        let values = [5.0, 3.0, 4.0, 6.0, 7.0, 1.0, 2.0, 8.0, 9.0, 9.5];
        let expected = [5.0, 3.0, 3.0, 3.0, 4.0, 1.0, 1.0, 1.0, 2.0, 8.0];
        for (n, (value, want)) in values.iter().zip(expected).enumerate() {
            assert!(
                (min.push(n as u64, *value) - want).abs() < f64::EPSILON,
                "frame {n}"
            );
        }
    }

    #[test]
    fn the_lookahead_is_clamped_and_sets_the_latency() {
        let mut limiter = Limiter::new(500.0, LimiterParams::default());
        limiter.prepare(ProcessSpec {
            sample_rate: 48_000,
            channels: 2,
            max_frames: 480,
        });
        assert_eq!(limiter.latency(), 2400);
        let limiter = Limiter::new(f32::NAN, LimiterParams::default());
        assert!((limiter.lookahead_ms - 5.0).abs() < f32::EPSILON);
    }
}
