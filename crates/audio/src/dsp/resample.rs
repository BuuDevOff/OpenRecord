//! Sample-rate conversion to the internal 48 kHz (ADR-0019).
//!
//! Sources not at 48 kHz go through rubato's adjustable-ratio `Async`
//! sinc resampler with a fixed output of one block (480 frames) per call:
//! each call asks for [`Resampler::input_frames_next`] input frames. The
//! ratio can later be steered within ±1 % for drift correction
//! (ADR-0020). Sources already at 48 kHz pass through untouched unless
//! the engine is configured to resample everything.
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
                f64::from(SAMPLE_RATE) / f64::from(input_rate),
                MAX_RELATIVE_RATIO,
                &parameters,
                BLOCK_FRAMES,
                channels,
                FixedAsync::Output,
            )
            .map_err(|error| error.to_string())?;
            Kind::Sinc(Box::new(resampler))
        };
        Ok(Self {
            kind,
            channels,
            input_rate,
        })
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

    /// Delay of the filter, in output frames: input frame 0 comes out at
    /// output frame `output_delay`.
    #[must_use]
    pub fn output_delay(&self) -> usize {
        match &self.kind {
            Kind::Passthrough => 0,
            Kind::Sinc(inner) => inner.output_delay(),
        }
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
                matches!(
                    inner.process_into_buffer(&adapter_in, &mut adapter_out, None),
                    Ok((_, written)) if written == BLOCK_FRAMES
                )
            }
        }
    }

    /// Forget the filter history and the ratio adjustment.
    pub fn reset(&mut self) {
        if let Kind::Sinc(inner) = &mut self.kind {
            inner.reset();
        }
    }

    /// Steer the ratio relative to nominal (1.0 = nominal), clamped to
    /// the allowed range. Returns `false` for a passthrough converter.
    pub fn set_ratio_relative(&mut self, relative: f64) -> bool {
        match &mut self.kind {
            Kind::Passthrough => false,
            Kind::Sinc(inner) => {
                let clamped = relative.clamp(1.0 / MAX_RELATIVE_RATIO, MAX_RELATIVE_RATIO);
                inner.set_resample_ratio_relative(clamped, true).is_ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::signal::{goertzel_amplitude, sine};

    /// Resample `seconds` of a 1 kHz sine at amplitude 0.5 from `rate`,
    /// and return the 48 kHz output.
    fn run(rate: u32, seconds: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(rate, 1, ResamplerQuality::default(), false).unwrap();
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
        assert!(!resampler.set_ratio_relative(1.001));
    }

    #[test]
    fn ratio_steering_is_clamped_and_changes_the_input_need() {
        let mut resampler = Resampler::new(48_000, 1, ResamplerQuality::default(), true).unwrap();
        assert!(!resampler.is_passthrough());
        assert!(resampler.output_delay() > 0);
        let nominal = resampler.input_frames_next();
        assert!(resampler.set_ratio_relative(2.0));
        let mut staging = vec![vec![0.0; resampler.input_frames_max()]];
        let mut out = vec![vec![0.0; BLOCK_FRAMES]];
        for _ in 0..3 {
            let need = resampler.input_frames_next();
            assert!(need <= resampler.input_frames_max());
            staging[0][..need].fill(0.0);
            assert!(resampler.process(&staging, &mut out));
        }
        // Ratio clamped to 1.01: about 1 % fewer input frames per block.
        let steered = resampler.input_frames_next();
        assert!(
            steered < nominal && steered + 10 >= nominal,
            "{nominal} -> {steered}"
        );
    }
}
