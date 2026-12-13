//! Sample-rate conversion to the internal 48 kHz (ADR-0019, ADR-0020).
//!
//! Sources go through rubato's adjustable-ratio `Async` sinc resampler
//! with a fixed output of one block (480 frames) per call: each call asks
//! for [`Resampler::input_frames_next`] input frames. Drift correction
//! (ADR-0020) steers the read rate within ±1 % of nominal through
//! [`Resampler::set_read_rate`], so 48 kHz sources are resampled too when
//! it is on; with it off they pass through bit-exact.
//!
//! # Read position
//!
//! The drift controller needs the device position the next output sample
//! shows. Rubato keeps it as a private fractional index; this wrapper
//! mirrors it exactly from the same formulas (rubato 5.1.1,
//! `asynchro.rs`):
//!
//! - after a reset the index is `−(L − 1)`, `L` being the interpolator
//!   length (`sinc_len` rounded up to a multiple of 8);
//! - a call that ramps the step `t = 1/ratio` from `t₀` to `t₁` over `n`
//!   output frames advances it by `n·t₀ + (t₁ − t₀)(n + 1)/2`, then
//!   subtracts the frames it consumed;
//! - the output sample at index `i` is the sinc centred on input frame
//!   `i + L/2 − 1 + 1/F` (window start plus the kernel centre, `F` being
//!   the oversampling factor) counted from the first frame of that call.
//!
//! [`Resampler::lead_frames`] is therefore the distance between the next
//! input frame to feed and the frame the next output sample shows. A unit
//! test checks it against the measured position of an impulse.
//!
//! `process` does not allocate: rubato's `process_into_buffer` writes
//! into the caller's preallocated planar buffers through borrowed
//! adapters.
//!
//! Reference: <https://docs.rs/rubato/5.1.1/rubato/struct.Async.html>.

use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{
    Adjustable, Async, FixedAsync, Resampler as _, SincInterpolationParameters,
    SincInterpolationType, WindowFunction,
};

use crate::config::{ResamplerQuality, BLOCK_FRAMES, SAMPLE_RATE};

/// Largest relative ratio change drift correction may request.
pub const MAX_RELATIVE_RATIO: f64 = 1.01;

/// A per-source converter from the device rate to 48 kHz.
pub struct Resampler {
    kind: Kind,
    channels: usize,
    input_rate: u32,
    /// Mirror of rubato's fractional read index, relative to the next
    /// input frame to feed.
    index: f64,
    /// Rubato's current ratio (output over input rate).
    ratio: f64,
    /// Rubato's target ratio, reached by the end of the next call.
    target: f64,
    /// Nominal ratio.
    nominal: f64,
    /// Interpolator length.
    points: f64,
    /// Oversampling factor.
    oversampling: f64,
}

enum Kind {
    Passthrough,
    Sinc(Box<Async<f32>>),
}

impl std::fmt::Debug for Resampler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resampler")
            .field("input_rate", &self.input_rate)
            .field("channels", &self.channels)
            .field("passthrough", &self.is_passthrough())
            .field("ratio", &self.ratio)
            .finish_non_exhaustive()
    }
}

impl Resampler {
    /// A converter from `input_rate` with `channels` planar channels.
    /// `force` keeps the sinc resampler at 48 kHz too.
    pub fn new(
        input_rate: u32,
        channels: usize,
        quality: ResamplerQuality,
        force: bool,
    ) -> Result<Self, String> {
        if input_rate == 0 || channels == 0 {
            return Err(format!(
                "cannot resample {input_rate} Hz with {channels} channels"
            ));
        }
        let nominal = f64::from(SAMPLE_RATE) / f64::from(input_rate);
        let kind = if input_rate == SAMPLE_RATE && !force {
            Kind::Passthrough
        } else {
            let parameters = SincInterpolationParameters {
                sinc_len: quality.sinc_len,
                f_cutoff: None,
                oversampling_factor: quality.oversampling,
                interpolation: SincInterpolationType::Linear,
                window: WindowFunction::BlackmanHarris2,
            };
            let resampler = Async::<f32>::new_sinc(
                nominal,
                MAX_RELATIVE_RATIO,
                &parameters,
                BLOCK_FRAMES,
                channels,
                FixedAsync::Output,
            )
            .map_err(|error| error.to_string())?;
            Kind::Sinc(Box::new(resampler))
        };
        #[allow(clippy::cast_precision_loss)]
        let points = quality.sinc_len.next_multiple_of(8) as f64;
        #[allow(clippy::cast_precision_loss)]
        let oversampling = quality.oversampling as f64;
        let mut resampler = Self {
            kind,
            channels,
            input_rate,
            index: 0.0,
            ratio: nominal,
            target: nominal,
            nominal,
            points,
            oversampling,
        };
        resampler.reset();
        Ok(resampler)
    }

    /// Whether samples are copied unchanged.
    #[must_use]
    pub fn is_passthrough(&self) -> bool {
        matches!(self.kind, Kind::Passthrough)
    }

    /// Device rate.
    #[must_use]
    pub fn input_rate(&self) -> u32 {
        self.input_rate
    }

    /// Input frames the next [`process`](Self::process) call consumes.
    #[must_use]
    pub fn input_frames_next(&self) -> usize {
        match &self.kind {
            Kind::Passthrough => BLOCK_FRAMES,
            Kind::Sinc(inner) => inner.input_frames_next(),
        }
    }

    /// Most input frames one call can consume, to size buffers.
    #[must_use]
    pub fn input_frames_max(&self) -> usize {
        match &self.kind {
            Kind::Passthrough => BLOCK_FRAMES,
            Kind::Sinc(inner) => inner.input_frames_max(),
        }
    }

    /// Delay of the filter, in output frames, as rubato reports it.
    #[must_use]
    pub fn output_delay(&self) -> usize {
        match &self.kind {
            Kind::Passthrough => 0,
            Kind::Sinc(inner) => inner.output_delay(),
        }
    }

    /// Input frames between the next frame to feed and the frame the next
    /// output sample shows (0 for a passthrough).
    #[must_use]
    pub fn lead_frames(&self) -> f64 {
        match &self.kind {
            Kind::Passthrough => 0.0,
            Kind::Sinc(_) => {
                -(self.index + 1.0 / self.ratio + self.points / 2.0 - 1.0 + 1.0 / self.oversampling)
            }
        }
    }

    /// Current read rate over the nominal rate: input frames consumed per
    /// output frame, relative to `input_rate / 48000`.
    #[must_use]
    pub fn read_rate(&self) -> f64 {
        self.nominal / self.ratio
    }

    /// Convert exactly [`input_frames_next`](Self::input_frames_next)
    /// frames of `input` into [`BLOCK_FRAMES`] frames of `output`.
    /// Both are planar with at least `channels` channels. Returns `false`
    /// if the buffers are too short or the resampler produced a partial
    /// block.
    #[must_use]
    pub fn process(&mut self, input: &[Vec<f32>], output: &mut [Vec<f32>]) -> bool {
        match &mut self.kind {
            Kind::Passthrough => {
                for (src, dst) in input.iter().zip(output.iter_mut()).take(self.channels) {
                    dst[..BLOCK_FRAMES].copy_from_slice(&src[..BLOCK_FRAMES]);
                }
                true
            }
            Kind::Sinc(inner) => {
                let needed = inner.input_frames_next();
                let Ok(adapter_in) = SequentialSliceOfVecs::new(input, self.channels, needed)
                else {
                    return false;
                };
                let Ok(mut adapter_out) =
                    SequentialSliceOfVecs::new_mut(output, self.channels, BLOCK_FRAMES)
                else {
                    return false;
                };
                let done = matches!(
                    inner.process_into_buffer(&adapter_in, &mut adapter_out, None),
                    Ok((consumed, written)) if consumed == needed && written == BLOCK_FRAMES
                );
                if done {
                    let (t0, t1) = (1.0 / self.ratio, 1.0 / self.target);
                    #[allow(clippy::cast_precision_loss)]
                    let n = BLOCK_FRAMES as f64;
                    #[allow(clippy::cast_precision_loss)]
                    let consumed = needed as f64;
                    self.index += n * t0 + (t1 - t0) * (n + 1.0) / 2.0 - consumed;
                    self.ratio = self.target;
                }
                done
            }
        }
    }

    /// Forget the filter history and return to the nominal ratio.
    pub fn reset(&mut self) {
        if let Kind::Sinc(inner) = &mut self.kind {
            inner.reset();
        }
        self.index = -(self.points - 1.0);
        self.ratio = self.nominal;
        self.target = self.nominal;
    }

    /// Read input at `rate` times the nominal rate from the next call on,
    /// clamped to ±1 %. With `ramp`, the rate moves linearly to the new
    /// value over the next block; without, it applies at once (right
    /// after a reset). Returns `false` for a passthrough converter.
    pub fn set_read_rate(&mut self, rate: f64, ramp: bool) -> bool {
        let Kind::Sinc(inner) = &mut self.kind else {
            return false;
        };
        if !rate.is_finite() || rate <= 0.0 {
            return false;
        }
        let relative = (1.0 / rate).clamp(1.0 / MAX_RELATIVE_RATIO, MAX_RELATIVE_RATIO);
        if inner.set_resample_ratio_relative(relative, ramp).is_err() {
            return false;
        }
        self.target = self.nominal * relative;
        if !ramp {
            self.ratio = self.target;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::signal::{goertzel_amplitude, sine};

    /// Resample `seconds` of a 1 kHz sine at amplitude 0.5 from `rate`
    /// through the sinc filter (also at 48 kHz, as drift correction
    /// does), and return the 48 kHz output.
    fn run(rate: u32, seconds: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(rate, 1, ResamplerQuality::default(), true).unwrap();
        let input = sine(1000.0, 0.5, rate, rate as usize * (seconds + 1));
        let mut staging = vec![vec![0.0; resampler.input_frames_max()]];
        let mut out_block = vec![vec![0.0; BLOCK_FRAMES]];
        let mut output = Vec::new();
        let mut cursor = 0;
        while output.len() < SAMPLE_RATE as usize * seconds {
            let need = resampler.input_frames_next();
            staging[0][..need].copy_from_slice(&input[cursor..cursor + need]);
            cursor += need;
            assert!(resampler.process(&staging, &mut out_block));
            output.extend_from_slice(&out_block[0]);
        }
        output
    }

    fn check(rate: u32) {
        let output = run(rate, 2);
        // Skip the first 0.5 s (filter start-up), analyse exactly 1 s so
        // 1 kHz falls on a bin.
        let window = &output[24_000..72_000];
        let at_1k = goertzel_amplitude(window, 1000.0, SAMPLE_RATE);
        let off = goertzel_amplitude(window, 1005.0, SAMPLE_RATE);
        let level_db = 20.0 * (at_1k / 0.5).log10();
        assert!(level_db.abs() <= 0.1, "{rate} Hz: level {level_db} dB");
        assert!(
            at_1k > 1000.0 * off,
            "{rate} Hz: 1 kHz {at_1k}, 1005 Hz {off}"
        );
    }

    #[test]
    fn converts_44100_to_48000_keeping_frequency_and_level() {
        check(44_100);
    }

    #[test]
    fn converts_96000_to_48000_keeping_frequency_and_level() {
        check(96_000);
    }

    #[test]
    fn filters_48000_keeping_frequency_and_level() {
        check(48_000);
    }

    #[test]
    fn passes_48000_through_bit_exactly() {
        let mut resampler = Resampler::new(48_000, 2, ResamplerQuality::default(), false).unwrap();
        assert!(resampler.is_passthrough());
        assert_eq!(resampler.output_delay(), 0);
        let input = vec![
            (0..480_u16).map(f32::from).collect::<Vec<_>>(),
            vec![0.5; 480],
        ];
        let mut out = vec![vec![0.0; 480]; 2];
        assert!(resampler.process(&input, &mut out));
        assert_eq!(out, input);
        assert!(!resampler.set_read_rate(1.001, true));
        assert_eq!(resampler.lead_frames(), 0.0);
    }

    #[test]
    fn ratio_steering_is_clamped_and_changes_the_input_need() {
        let mut resampler = Resampler::new(48_000, 1, ResamplerQuality::default(), true).unwrap();
        assert!(!resampler.is_passthrough());
        assert!(resampler.output_delay() > 0);
        let nominal = resampler.input_frames_next();
        // Reading at half speed is clamped to 1 % slower.
        assert!(resampler.set_read_rate(0.5, true));
        let mut staging = vec![vec![0.0; resampler.input_frames_max()]];
        let mut out = vec![vec![0.0; BLOCK_FRAMES]];
        for _ in 0..3 {
            let need = resampler.input_frames_next();
            assert!(need <= resampler.input_frames_max());
            staging[0][..need].fill(0.0);
            assert!(resampler.process(&staging, &mut out));
        }
        assert!((resampler.read_rate() - 1.0 / 1.01).abs() < 1e-12);
        // About 1 % fewer input frames per block.
        let steered = resampler.input_frames_next();
        assert!(
            steered < nominal && steered + 10 >= nominal,
            "{nominal} -> {steered}"
        );
        assert!(!resampler.set_read_rate(f64::NAN, true));
        resampler.reset();
        assert_eq!(resampler.read_rate(), 1.0);
    }

    /// Feed an impulse at input frame `impulse` while the read rate is
    /// steered, and return where the lead predicted it would come out and
    /// where it did, in output frames.
    fn impulse_position(rate: u32, force: bool, impulse: u64) -> (f64, f64) {
        let mut resampler = Resampler::new(rate, 1, ResamplerQuality::default(), force).unwrap();
        let mut staging = vec![vec![0.0; resampler.input_frames_max()]];
        let mut out = vec![vec![0.0; BLOCK_FRAMES]];
        let mut output = Vec::new();
        let mut fed = 0_u64;
        let mut predicted = None;
        #[allow(clippy::cast_precision_loss)]
        let target = impulse as f64;
        for block in 0..60_u32 {
            // Steer up and down with ramps for 12 blocks, then hold a
            // steady rate.
            let read_rate = match block {
                0..12 if block % 2 == 0 => 1.004,
                0..12 => 0.997,
                _ => 1.002,
            };
            if block <= 12 {
                assert!(resampler.set_read_rate(read_rate, true));
            } else {
                // The mirrored index matches rubato's own input need.
                #[allow(clippy::cast_precision_loss)]
                let expected =
                    (resampler.index + BLOCK_FRAMES as f64 / resampler.ratio + resampler.points)
                        .ceil();
                #[allow(clippy::cast_precision_loss)]
                let actual = resampler.input_frames_next() as f64;
                assert_eq!(actual, expected, "block {block}");
            }
            // Input frame shown by this block's first output sample, and
            // the input step per output sample.
            #[allow(clippy::cast_precision_loss)]
            let first = fed as f64 - resampler.lead_frames();
            let step = 1.0 / resampler.ratio;
            if block > 13 && predicted.is_none() && (first..first + 480.0 * step).contains(&target)
            {
                #[allow(clippy::cast_precision_loss)]
                let base = output.len() as f64;
                predicted = Some(base + (target - first) / step);
            }
            let need = resampler.input_frames_next();
            for (i, sample) in staging[0][..need].iter_mut().enumerate() {
                *sample = if fed + i as u64 == impulse { 1.0 } else { 0.0 };
            }
            fed += need as u64;
            assert!(resampler.process(&staging, &mut out));
            output.extend_from_slice(&out[0]);
        }
        // Peak, refined by a parabola through its neighbours.
        let (peak, _) = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let (left, centre, right) = (
            f64::from(output[peak - 1]),
            f64::from(output[peak]),
            f64::from(output[peak + 1]),
        );
        let shift = 0.5 * (left - right) / (left - 2.0 * centre + right);
        #[allow(clippy::cast_precision_loss)]
        let measured = peak as f64 + shift;
        (predicted.expect("impulse inside the run"), measured)
    }

    #[test]
    fn the_lead_predicts_where_an_input_frame_comes_out() {
        for (rate, force, impulse) in [
            (44_100, false, 9_000),
            (48_000, true, 10_000),
            (96_000, false, 20_000),
        ] {
            let (predicted, measured) = impulse_position(rate, force, impulse);
            println!(
                "{rate} Hz: impulse predicted at output {predicted:.4}, measured {measured:.4}"
            );
            assert!(
                (predicted - measured).abs() < 0.05,
                "{rate} Hz: predicted {predicted}, measured {measured}"
            );
        }
    }
}
