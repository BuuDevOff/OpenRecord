//! Spectral noise suppression (ADR-0071).
//!
//! A short-time Fourier transform, written here: frames of about 10 ms
//! (512 points at 44.1 and 48 kHz, 1024 at 96 kHz), half a frame apart,
//! with a square-root Hann window before the transform and again after
//! the inverse. The two windows multiply to a Hann window, whose copies
//! half a frame apart sum to exactly 1, so with every gain at 1 the
//! output is the input delayed by one frame (the latency).
//!
//! Channels whose samples have been the same bits since the last `prepare`
//! or `reset`, as a mono microphone's two are, are analysed once: the
//! others take the first one's output and, from the first frame where a
//! sample differs, its state. A frame of zeros only is not transformed.
//! Both give the samples of the full work, bit for bit.
//!
//! Per frequency bin and channel:
//!
//! 1. the power, averaged with its two neighbours (weights ¼ ½ ¼), is
//!    smoothed over [`POWER_SMOOTHING_SECONDS`];
//! 2. the noise floor follows that power down at once and rises at most
//!    [`FLOOR_RISE_DB_PER_SECOND`], so it settles on the quiet moments
//!    between words and follows a noise that grows slowly (a minimum
//!    tracker); a sound held for many seconds is taken for noise too;
//! 3. the gain is the Wiener-like `1 − β·floor/power`, at least the
//!    floor gain `−reduction_db`, where `β` is the sensitivity as a
//!    power ratio;
//! 4. the gain falls with [`GAIN_RELEASE_SECONDS`] and rises at once,
//!    which tames the "musical noise" of isolated bins switching on and
//!    off.
//!
//! A frame either half of which is digital silence (below
//! [`SILENCE_MEAN_SQUARE`]: a muted source, one whose stream has not
//! started yet; the zeros a `prepare` or `reset` leaves in the first
//! frame are not counted) is passed as it is and leaves the power, floor and gain
//! of every bin alone. Otherwise the floor would follow the silence down
//! to zero and, rising by a ratio, never leave it, or, from a frame
//! where a sound starts after silence, sit far below that sound and take
//! many seconds to rise. One exception (ADR-0111): a channel that has
//! learnt nothing yet learns from the frame where its first sound starts
//! after silence when that sound fills the frame's newer half from its
//! first sixteenth of a frame on, as it does from the first frame after
//! a `reset`; a source that starts silent on a frame boundary is then
//! treated exactly as one that starts with sound. Skipping that frame
//! put the first floor on the full sound and took 2.7 to 4.1 dB from a
//! first word for its first 250 ms; a sound that starts later in the
//! newer half is still skipped, since a floor learnt from a frame it
//! fills only partly sits far below it and takes seconds to rise. A signal
//! attenuated rather than silenced (a closed gate before the suppressor)
//! is not silence: it pulls the floor down by the attenuation.
//!
//! The reduction is smoothed over [`SMOOTHING_SECONDS`]. Nothing is
//! learnt offline and there is no voice model: this removes steady
//! noise (fans, hum, hiss) under a signal that comes and goes.

use std::f64::consts::PI;

use super::fft::Fft;
use super::smooth::Smoothed;
use super::{db_to_gain, flush, sanitize, AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS};

/// Time constant of the power smoothing.
pub const POWER_SMOOTHING_SECONDS: f64 = 0.02;

/// Fastest rise of the noise floor.
pub const FLOOR_RISE_DB_PER_SECOND: f64 = 5.0;

/// Time constant of a falling gain.
pub const GAIN_RELEASE_SECONDS: f64 = 0.05;

/// Frame length, in seconds, before rounding to a power of two.
pub const FRAME_SECONDS: f64 = 0.01;

/// Mean square, windowed, below which half a frame is digital silence
/// (−160 dBFS, under the noise of 24-bit audio). A frame with a silent
/// half passes unchanged and teaches the noise estimates nothing.
pub const SILENCE_MEAN_SQUARE: f64 = 1e-16;

/// Parts of a frame whose energies decide whether it holds digital
/// silence or a sound's start.
const SEGMENTS: usize = 16;

/// Parameters of a [`Denoise`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DenoiseParams {
    /// Largest attenuation in dB (`0..=60`); 0 passes the signal (one
    /// frame late).
    pub reduction_db: f32,
    /// How far above the noise floor, in dB (`0..=20`), a bin must rise
    /// before it passes untouched: larger removes more noise and more
    /// of a quiet signal.
    pub sensitivity_db: f32,
}

impl Default for DenoiseParams {
    fn default() -> Self {
        Self {
            reduction_db: 20.0,
            sensitivity_db: 6.0,
        }
    }
}

impl DenoiseParams {
    /// The same parameters with every value in range.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let d = Self::default();
        Self {
            reduction_db: sanitize(self.reduction_db, 0.0, 60.0, d.reduction_db),
            sensitivity_db: sanitize(self.sensitivity_db, 0.0, 20.0, d.sensitivity_db),
        }
    }
}

/// Analysis and synthesis state of one channel.
#[derive(Debug, Clone, Default)]
struct ChannelState {
    /// The last frame of input.
    input: Vec<f64>,
    /// Overlap-add accumulator; its first hop is the next output.
    output: Vec<f64>,
    /// Smoothed power per bin.
    power: Vec<f64>,
    /// Noise floor per bin; negative until the first frame.
    floor: Vec<f64>,
    /// Gain per bin.
    gain: Vec<f64>,
    /// Whether a frame has taught the estimates anything since the
    /// last `prepare` or `reset`.
    learned: bool,
}

/// A spectral noise suppressor.
#[derive(Debug, Clone)]
pub struct Denoise {
    params: DenoiseParams,
    floor_gain: Smoothed,
    beta: f64,
    fft: Option<Fft>,
    frame: usize,
    hop: usize,
    window: Vec<f64>,
    re: Vec<f64>,
    im: Vec<f64>,
    /// Power of every bin of the frame being analysed.
    spectrum: Vec<f64>,
    channels: Vec<ChannelState>,
    /// Whether every channel has had the same input as the first since the
    /// last `prepare` or `reset`: only the first one's state is then kept
    /// up, but for the input.
    alike: bool,
    /// Whether a sample taken since the last frame differs between them.
    differs: bool,
    /// Samples taken since the last frame.
    fill: usize,
    /// Whether the older half of the frame holds input, not the zeros
    /// of a `prepare` or `reset` (which are not the input's silence).
    primed: bool,
    power_coeff: f64,
    rise: f64,
    release: f64,
    sample_rate: f64,
}

impl Denoise {
    /// A suppressor with `params`.
    #[must_use]
    pub fn new(params: DenoiseParams) -> Self {
        let params = params.sanitized();
        Self {
            params,
            floor_gain: Smoothed::new(db_to_gain(-f64::from(params.reduction_db))),
            beta: db_to_gain(2.0 * f64::from(params.sensitivity_db)),
            fft: None,
            frame: 0,
            hop: 0,
            window: Vec::new(),
            re: Vec::new(),
            im: Vec::new(),
            spectrum: Vec::new(),
            channels: Vec::new(),
            alike: true,
            differs: false,
            fill: 0,
            primed: false,
            power_coeff: 0.0,
            rise: 1.0,
            release: 0.0,
            sample_rate: 0.0,
        }
    }

    /// The parameters.
    #[must_use]
    pub fn params(&self) -> DenoiseParams {
        self.params
    }

    /// Change the parameters. Real time; the reduction is smoothed.
    pub fn set_params(&mut self, params: DenoiseParams) {
        self.params = params.sanitized();
        self.floor_gain
            .set_target(db_to_gain(-f64::from(self.params.reduction_db)));
        // A power ratio: twice the dB of an amplitude ratio.
        self.beta = db_to_gain(2.0 * f64::from(self.params.sensitivity_db));
    }

    /// Frame length in samples (0 before `prepare`).
    #[must_use]
    pub fn frame_len(&self) -> usize {
        self.frame
    }

    /// Whether no state holds a subnormal value.
    #[must_use]
    pub fn state_is_normal(&self) -> bool {
        self.channels.iter().all(|s| {
            [&s.input, &s.output, &s.power, &s.floor, &s.gain]
                .iter()
                .all(|v| !v.iter().any(|x| x.is_subnormal()))
        })
    }

    fn clear(&mut self) {
        for state in &mut self.channels {
            state.input.fill(0.0);
            state.output.fill(0.0);
            state.power.fill(0.0);
            state.floor.fill(-1.0);
            state.gain.fill(1.0);
            state.learned = false;
        }
        self.alike = true;
        self.differs = false;
        self.fill = 0;
        self.primed = false;
        self.floor_gain.snap();
    }

    /// The channels are analysed apart from now on, each from the state
    /// they shared. Real time: copies between buffers of one size.
    fn part(&mut self) {
        if !std::mem::replace(&mut self.alike, false) {
            return;
        }
        let Some((first, others)) = self.channels.split_first_mut() else {
            return;
        };
        for other in others {
            other.output.copy_from_slice(&first.output);
            other.power.copy_from_slice(&first.power);
            other.floor.copy_from_slice(&first.floor);
            other.gain.copy_from_slice(&first.gain);
            other.learned = first.learned;
        }
    }

    /// Analyse the last frame of every channel and add its resynthesis
    /// to the output.
    fn run_frame(&mut self, channels: usize) {
        if std::mem::take(&mut self.differs) {
            self.part();
        }
        let Some(fft) = &self.fft else {
            return;
        };
        let frame = self.frame;
        let hop = self.hop;
        let bins = frame / 2 + 1;
        let floor_gain = self.floor_gain.advance(hop as u32);
        let analysed = if self.alike { 1 } else { channels };
        for state in self.channels.iter_mut().take(analysed) {
            if state.input.iter().all(|&x| x == 0.0) {
                // Its transform is zeros and it is digital silence, below:
                // nothing to learn, and nothing to add to the output.
                state.output.copy_within(hop.., 0);
                state.output[frame - hop..].fill(0.0);
                state.input.copy_within(hop.., 0);
                continue;
            }
            // Energy of each sixteenth of the frame: the first eight
            // are the older half, the last eight the newer.
            let segment = (frame / SEGMENTS).max(1);
            let mut energy = [0.0; SEGMENTS];
            for i in 0..frame {
                let x = state.input[i] * self.window[i];
                self.re[i] = x;
                self.im[i] = 0.0;
                energy[(i / segment).min(SEGMENTS - 1)] += x * x;
            }
            fft.forward(&mut self.re, &mut self.im);
            // Digital silence (a muted or not yet started source) says
            // nothing about the noise: learning from it would pull the
            // floor to zero, where it stays, and learning from a frame
            // half made of it (where a sound starts or stops) would pull
            // the floor far below the sound, to rise back at 5 dB/s.
            // Such a frame passes as it is and leaves the estimates alone.
            // A channel that has learnt nothing has no floor to pull
            // down: like the first frame after a reset, the frame where
            // its first sound starts teaches it, provided that sound
            // fills every sixteenth of the newer half, so it started
            // within a sixteenth of the frame of the half's start. A
            // sound that starts later would put the first floor far
            // below it (5 dB lower 100 samples into a 256-sample half):
            // that frame is skipped and the next one teaches.
            let quiet = |e: f64, samples: usize| e < SILENCE_MEAN_SQUARE * samples as f64;
            let older: f64 = energy[..SEGMENTS / 2].iter().sum();
            let newer: f64 = energy[SEGMENTS / 2..].iter().sum();
            let onset =
                !state.learned && energy[SEGMENTS / 2..].iter().all(|&e| !quiet(e, segment));
            let silent = quiet(newer, hop) || (self.primed && quiet(older, hop) && !onset);
            if !silent {
                state.learned = true;
                for k in 0..bins {
                    self.spectrum[k] = self.re[k] * self.re[k] + self.im[k] * self.im[k];
                }
                for k in 0..bins {
                    // Neighbouring bins share most of a Hann window's main
                    // lobe: averaging them steadies the estimate.
                    let below = self.spectrum[k.saturating_sub(1)];
                    let above = self.spectrum[(k + 1).min(bins - 1)];
                    let power = 0.25 * below + 0.5 * self.spectrum[k] + 0.25 * above;
                    let smoothed =
                        flush(self.power_coeff * state.power[k] + (1.0 - self.power_coeff) * power);
                    state.power[k] = smoothed;
                    // A floor of zero is unset too: `0 · rise` would never
                    // leave it.
                    let floor = if state.floor[k] <= 0.0 || smoothed < state.floor[k] {
                        smoothed
                    } else {
                        state.floor[k] * self.rise
                    };
                    state.floor[k] = flush(floor);
                    let target = if smoothed > 1e-24 {
                        (1.0 - self.beta * state.floor[k] / smoothed).max(floor_gain)
                    } else {
                        floor_gain
                    };
                    let gain = if target >= state.gain[k] {
                        target
                    } else {
                        target + (state.gain[k] - target) * self.release
                    };
                    state.gain[k] = gain;
                    self.re[k] *= gain;
                    self.im[k] *= gain;
                    if k > 0 && k < frame - k {
                        self.re[frame - k] *= gain;
                        self.im[frame - k] *= gain;
                    }
                }
            }
            fft.inverse(&mut self.re, &mut self.im);
            state.output.copy_within(hop.., 0);
            state.output[frame - hop..].fill(0.0);
            for i in 0..frame {
                state.output[i] = flush(state.output[i] + self.re[i] * self.window[i]);
            }
            state.input.copy_within(hop.., 0);
        }
        for state in self.channels.iter_mut().take(channels).skip(analysed) {
            state.input.copy_within(hop.., 0);
        }
        self.primed = true;
    }
}

impl Effect for Denoise {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        let fft = Fft::new((FRAME_SECONDS * self.sample_rate).round() as usize);
        self.frame = fft.size();
        self.hop = self.frame / 2;
        let frame = self.frame;
        self.window = (0..frame)
            .map(|i| (0.5 * (1.0 - (2.0 * PI * i as f64 / frame as f64).cos())).sqrt())
            .collect();
        self.re = vec![0.0; frame];
        self.im = vec![0.0; frame];
        let bins = frame / 2 + 1;
        self.spectrum = vec![0.0; bins];
        self.channels = (0..spec.channels)
            .map(|_| ChannelState {
                input: vec![0.0; frame],
                output: vec![0.0; frame],
                power: vec![0.0; bins],
                floor: vec![-1.0; bins],
                gain: vec![1.0; bins],
                learned: false,
            })
            .collect();
        self.fft = Some(fft);
        let hop_seconds = self.hop as f64 / self.sample_rate;
        self.power_coeff = (-hop_seconds / POWER_SMOOTHING_SECONDS).exp();
        self.release = (-hop_seconds / GAIN_RELEASE_SECONDS).exp();
        self.rise = 10.0_f64.powf(FLOOR_RISE_DB_PER_SECOND * hop_seconds / 10.0);
        self.floor_gain.prepare(self.sample_rate, SMOOTHING_SECONDS);
        self.clear();
    }

    fn reset(&mut self) {
        self.clear();
    }

    fn latency(&self) -> usize {
        self.frame
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.fft.is_none() {
            return;
        }
        let channels = self.channels.len().min(block.channels());
        if channels < self.channels.len() {
            // The channels left out do not go on with the first.
            self.part();
        }
        let start = self.frame - self.hop;
        for n in 0..block.frames() {
            let first = if channels > 0 { block.get(0, n) } else { 0.0 };
            for c in 0..channels {
                let sample = block.get(c, n);
                self.differs |= sample.to_bits() != first.to_bits();
                self.channels[c].input[start + self.fill] = f64::from(sample);
                // The output of this hop comes from the last frame, which
                // the channels shared while they were alike.
                let from = if self.alike { 0 } else { c };
                block.set(c, n, self.channels[from].output[self.fill] as f32);
            }
            self.fill += 1;
            if self.fill == self.hop {
                self.run_frame(channels);
                self.fill = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_about_ten_milliseconds() {
        for (rate, frame) in [(44_100, 512), (48_000, 512), (96_000, 1024)] {
            let mut denoise = Denoise::new(DenoiseParams::default());
            denoise.prepare(ProcessSpec {
                sample_rate: rate,
                channels: 2,
                max_frames: 480,
            });
            assert_eq!(denoise.frame_len(), frame);
            assert_eq!(denoise.latency(), frame);
        }
    }

    /// Noise that comes and goes, with stretches of zeros, some off the
    /// frame grid.
    fn sound(seed: u32, frames: usize) -> Vec<f32> {
        let mut state = seed;
        (0..frames)
            .map(|n| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let noise = (f64::from(state >> 8) / f64::from(1_u32 << 24) - 0.5) as f32;
                match n % 9_000 {
                    0..1_100 => 0.0,
                    6_000..7_500 => -0.0,
                    4_000..5_000 => noise,
                    _ => noise * 0.01,
                }
            })
            .collect()
    }

    /// The bits `denoise` gives for planar `channels`, 480 frames at once,
    /// its parameters changed and its state reset on the way.
    fn run(denoise: &mut Denoise, channels: &[Vec<f32>]) -> Vec<Vec<u32>> {
        denoise.prepare(ProcessSpec {
            sample_rate: 48_000,
            channels: channels.len(),
            max_frames: 480,
        });
        let mut out = vec![Vec::new(); channels.len()];
        for block in 0..channels[0].len() / 480 {
            let mut data: Vec<f32> = channels
                .iter()
                .flat_map(|channel| channel[block * 480..][..480].to_vec())
                .collect();
            if block == 30 {
                denoise.set_params(DenoiseParams {
                    reduction_db: 35.0,
                    sensitivity_db: 9.0,
                });
            }
            if block == 70 {
                denoise.reset();
            }
            denoise.process(&mut AudioBlockMut::new(&mut data, channels.len()).unwrap());
            for (out, data) in out.iter_mut().zip(data.chunks(480)) {
                out.extend(data.iter().map(|sample| sample.to_bits()));
            }
        }
        out
    }

    #[test]
    fn channels_analysed_once_give_the_bits_of_channels_analysed_apart() {
        let left = sound(0x2545_F491, 60_000);
        // The same all along; another from the start; the same until one
        // sample in the middle of a hop, before and after the reset; the
        // same but for the sign of a zero.
        let mut late = left.clone();
        late[20_133..].copy_from_slice(&sound(7, 60_000)[20_133..]);
        let mut twice = late.clone();
        twice[33_600..].copy_from_slice(&left[33_600..]);
        twice[41_007] += 0.25;
        let mut sign = left.clone();
        sign[9_050] = -0.0;
        assert_eq!(left[9_050].to_bits(), 0);
        for right in [left.clone(), sound(99, 60_000), late, twice, sign] {
            let new = || Denoise::new(DenoiseParams::default());
            let both = run(&mut new(), &[left.clone(), right.clone()]);
            assert_eq!(both[0], run(&mut new(), std::slice::from_ref(&left))[0]);
            assert_eq!(both[1], run(&mut new(), &[right])[0]);
        }
    }

    #[test]
    fn channels_part_when_a_sample_differs_and_join_again_at_a_reset() {
        let mut denoise = Denoise::new(DenoiseParams::default());
        let left = sound(3, 480 * 60);
        run(&mut denoise, &[left.clone(), left.clone()]);
        assert!(denoise.alike);
        let mut right = left.clone();
        right[10_000] += 0.1;
        run(&mut denoise, &[left, right]);
        assert!(!denoise.alike);
        denoise.reset();
        assert!(denoise.alike);
    }

    #[test]
    fn without_reduction_the_output_is_the_input_one_frame_late() {
        let mut denoise = Denoise::new(DenoiseParams {
            reduction_db: 0.0,
            sensitivity_db: 6.0,
        });
        denoise.prepare(ProcessSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 4096,
        });
        let input: Vec<f32> = (0..4096)
            .map(|n: i32| ((f64::from(n) * 0.05).sin() * 0.5) as f32)
            .collect();
        let mut data = input.clone();
        denoise.process(&mut AudioBlockMut::new(&mut data, 1).unwrap());
        for n in 512..4096 {
            assert!((data[n] - input[n - 512]).abs() < 1e-6, "sample {n}");
        }
        assert!(data[..512].iter().all(|&x| x.abs() < 1e-6));
    }
}
