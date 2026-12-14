//! Parametric equalizer: up to [`MAX_BANDS`] RBJ biquads in series
//! (ADR-0071).
//!
//! Frequency (on a log scale), Q and gain of a band ramp over
//! [`SMOOTHING_SECONDS`](super::SMOOTHING_SECONDS); while they move, the
//! coefficients are recomputed every frame from the smoothed parameters,
//! never interpolated, so every intermediate filter is a stable cookbook
//! design. Recomputing them only every few frames steps the filter, and
//! a fast sweep near Nyquist then rings: a low pass swept from 200 Hz to
//! 0.49 fs in 16-frame steps tripled the largest sample step of a 1 kHz
//! sine. A band that is added, removed or changes
//! its filter type crossfades with its input instead: a low pass cannot
//! glide into a peaking band.

use super::biquad::{BandParams, BiquadState, Coefficients};
use super::smooth::Smoothed;
use super::{AudioBlockMut, Effect, ProcessSpec, SMOOTHING_SECONDS};
use crate::graph::compiled::MAX_CHANNELS;

/// Most bands of one equalizer.
pub const MAX_BANDS: usize = 8;

/// Frames per sub-block: how often a band that faded out is checked for
/// a pending filter type. A moving band recomputes its coefficients for
/// every frame of the sub-block.
pub const SUB_BLOCK_FRAMES: usize = 16;

#[derive(Debug, Clone, Copy)]
struct Band {
    /// Parameters the band is moving to (its filter type is the one
    /// running).
    params: BandParams,
    /// Parameters with another filter type, applied once the band has
    /// faded out.
    pending: Option<BandParams>,
    enabled: bool,
    log_frequency: Smoothed,
    q: Smoothed,
    gain_db: Smoothed,
    /// 1 when the band is heard, 0 when it is bypassed.
    mix: Smoothed,
    coefficients: Coefficients,
    states: [BiquadState; MAX_CHANNELS],
}

impl Band {
    fn off() -> Self {
        let params = BandParams::new(
            super::biquad::FilterKind::Peaking,
            1000.0,
            std::f32::consts::FRAC_1_SQRT_2,
            0.0,
        );
        Self {
            params,
            pending: None,
            enabled: false,
            log_frequency: Smoothed::new(f64::from(params.frequency_hz).log2()),
            q: Smoothed::new(f64::from(params.q)),
            gain_db: Smoothed::new(0.0),
            mix: Smoothed::new(0.0),
            coefficients: Coefficients::IDENTITY,
            states: [BiquadState::default(); MAX_CHANNELS],
        }
    }

    fn set_targets(&mut self, params: BandParams) {
        self.params = params;
        self.log_frequency
            .set_target(f64::from(params.frequency_hz).log2());
        self.q.set_target(f64::from(params.q));
        self.gain_db.set_target(f64::from(params.gain_db));
    }

    /// Install `params` at once, with a cleared memory, and fade in.
    fn install(&mut self, params: BandParams, sample_rate: f64) {
        self.set_targets(params);
        self.log_frequency.snap();
        self.q.snap();
        self.gain_db.snap();
        self.update_coefficients(sample_rate);
        for state in &mut self.states {
            state.reset();
        }
        self.enabled = true;
        self.mix.set_target(1.0);
    }

    fn update_coefficients(&mut self, sample_rate: f64) {
        self.coefficients = Coefficients::design(
            self.params.kind,
            self.log_frequency.value().exp2(),
            self.q.value(),
            self.gain_db.value(),
            sample_rate,
        );
    }

    fn is_silent(&self) -> bool {
        self.mix.is_settled() && self.mix.value() <= 0.0
    }

    fn is_moving(&self) -> bool {
        !(self.log_frequency.is_settled() && self.q.is_settled() && self.gain_db.is_settled())
    }

    /// Land every parameter on its target (prepare and reset).
    fn settle(&mut self, sample_rate: f64) {
        if let Some(pending) = self.pending.take() {
            self.set_targets(pending);
            self.enabled = true;
        }
        self.mix.set_target(if self.enabled { 1.0 } else { 0.0 });
        self.mix.snap();
        self.log_frequency.snap();
        self.q.snap();
        self.gain_db.snap();
        self.update_coefficients(sample_rate);
        for state in &mut self.states {
            state.reset();
        }
    }
}

/// A parametric equalizer.
#[derive(Debug, Clone)]
pub struct ParametricEq {
    bands: [Band; MAX_BANDS],
    sample_rate: f64,
    channels: usize,
}

impl Default for ParametricEq {
    fn default() -> Self {
        Self::new()
    }
}

impl ParametricEq {
    /// An equalizer with every band off.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bands: [Band::off(); MAX_BANDS],
            sample_rate: 0.0,
            channels: 0,
        }
    }

    /// An equalizer with `bands` (the first [`MAX_BANDS`]) on.
    #[must_use]
    pub fn with_bands(bands: &[BandParams]) -> Self {
        let mut eq = Self::new();
        for (index, band) in bands.iter().take(MAX_BANDS).enumerate() {
            eq.set_band(index, Some(*band));
        }
        eq
    }

    /// Turn band `index` on with `params`, or off with `None`. Ignored
    /// for an index out of range. Real time; the change is smoothed.
    pub fn set_band(&mut self, index: usize, params: Option<BandParams>) {
        let sample_rate = self.sample_rate;
        let Some(band) = self.bands.get_mut(index) else {
            return;
        };
        match params.map(BandParams::sanitized) {
            None => {
                band.pending = None;
                band.enabled = false;
                band.mix.set_target(0.0);
            }
            Some(params) if band.is_silent() => {
                band.pending = None;
                band.install(params, sample_rate);
            }
            Some(params) if params.kind == band.params.kind => {
                band.pending = None;
                band.enabled = true;
                band.set_targets(params);
                band.mix.set_target(1.0);
            }
            Some(params) => {
                band.pending = Some(params);
                band.enabled = true;
                band.mix.set_target(0.0);
            }
        }
        if sample_rate <= 0.0 {
            band.settle(sample_rate);
        }
    }

    /// The parameters band `index` is on with, or is moving to.
    #[must_use]
    pub fn band(&self, index: usize) -> Option<BandParams> {
        let band = self.bands.get(index)?;
        if !band.enabled {
            return None;
        }
        Some(band.pending.unwrap_or(band.params))
    }

    /// Whether no band memory holds a subnormal value.
    #[must_use]
    pub fn state_is_normal(&self) -> bool {
        self.bands
            .iter()
            .all(|b| b.states.iter().all(|s| !s.has_subnormal()))
    }

    fn process_band(
        band: &mut Band,
        block: &mut AudioBlockMut<'_>,
        channels: usize,
        sample_rate: f64,
    ) {
        let frames = block.frames();
        let mut start = 0;
        while start < frames {
            let len = SUB_BLOCK_FRAMES.min(frames - start);
            if band.is_silent() {
                match band.pending.take() {
                    Some(pending) => band.install(pending, sample_rate),
                    None => return,
                }
            }
            // One set of coefficients per frame of the sub-block, on the
            // stack: the same for every frame of a settled band.
            let mut coefficients = [band.coefficients; SUB_BLOCK_FRAMES];
            if band.is_moving() {
                for frame in coefficients.iter_mut().take(len) {
                    band.log_frequency.next_value();
                    band.q.next_value();
                    band.gain_db.next_value();
                    band.update_coefficients(sample_rate);
                    *frame = band.coefficients;
                }
            }
            #[allow(clippy::float_cmp)]
            let full = band.mix.is_settled() && band.mix.value() == 1.0;
            let mut mix_end = band.mix;
            for (c, state) in band.states.iter_mut().enumerate().take(channels) {
                let samples = &mut block.channel_mut(c)[start..start + len];
                if full {
                    for (sample, coefficients) in samples.iter_mut().zip(&coefficients) {
                        *sample = state.tick(f64::from(*sample), coefficients) as f32;
                    }
                } else {
                    let mut mix = band.mix;
                    for (sample, coefficients) in samples.iter_mut().zip(&coefficients) {
                        let m = mix.next_value();
                        let x = f64::from(*sample);
                        let y = state.tick(x, coefficients);
                        *sample = (x + m * (y - x)) as f32;
                    }
                    mix_end = mix;
                }
            }
            if !full {
                band.mix = mix_end;
                if channels == 0 {
                    band.mix.advance(len as u32);
                }
            }
            start += len;
        }
    }
}

impl Effect for ParametricEq {
    fn prepare(&mut self, spec: ProcessSpec) {
        self.sample_rate = f64::from(spec.sample_rate);
        self.channels = spec.channels.min(MAX_CHANNELS);
        for band in &mut self.bands {
            band.log_frequency
                .prepare(self.sample_rate, SMOOTHING_SECONDS);
            band.q.prepare(self.sample_rate, SMOOTHING_SECONDS);
            band.gain_db.prepare(self.sample_rate, SMOOTHING_SECONDS);
            band.mix.prepare(self.sample_rate, SMOOTHING_SECONDS);
            band.settle(self.sample_rate);
        }
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            band.settle(self.sample_rate);
        }
    }

    fn latency(&self) -> usize {
        0
    }

    fn process(&mut self, block: &mut AudioBlockMut<'_>) {
        if self.sample_rate <= 0.0 {
            return;
        }
        let channels = self.channels.min(block.channels());
        for band in &mut self.bands {
            Self::process_band(band, block, channels, self.sample_rate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::biquad::FilterKind;
    use super::*;

    fn sine(frequency: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| {
                (0.25 * (std::f64::consts::TAU * frequency * n as f64 / 48_000.0).sin()) as f32
            })
            .collect()
    }

    #[test]
    fn a_type_change_fades_out_switches_and_fades_in() {
        let mut eq =
            ParametricEq::with_bands(&[BandParams::new(FilterKind::LowPass, 200.0, 0.7, 0.0)]);
        eq.prepare(ProcessSpec {
            sample_rate: 48_000,
            channels: 1,
            max_frames: 480,
        });
        eq.set_band(
            0,
            Some(BandParams::new(FilterKind::Peaking, 1000.0, 1.0, 6.0)),
        );
        assert_eq!(eq.band(0).map(|b| b.kind), Some(FilterKind::Peaking));
        assert!(eq.bands[0].pending.is_some());
        let mut data = sine(1000.0, 4800);
        for chunk in data.chunks_mut(480) {
            eq.process(&mut AudioBlockMut::new(chunk, 1).unwrap());
        }
        assert!(eq.bands[0].pending.is_none());
        assert_eq!(eq.bands[0].params.kind, FilterKind::Peaking);
        assert!(eq.bands[0].mix.is_settled());

        eq.set_band(0, None);
        assert!(eq.band(0).is_none());
        let mut data = sine(1000.0, 4800);
        for chunk in data.chunks_mut(480) {
            eq.process(&mut AudioBlockMut::new(chunk, 1).unwrap());
        }
        assert!(eq.bands[0].is_silent());
        // Off: the band passes its input through untouched.
        assert_eq!(data[4000..], sine(1000.0, 4800)[4000..]);
    }

    #[test]
    fn an_unprepared_equalizer_passes_through() {
        let mut eq =
            ParametricEq::with_bands(&[BandParams::new(FilterKind::HighPass, 5000.0, 0.7, 0.0)]);
        let mut data = sine(100.0, 480);
        eq.process(&mut AudioBlockMut::new(&mut data, 1).unwrap());
        assert_eq!(data, sine(100.0, 480));
        eq.set_band(99, None);
        assert!(eq.band(99).is_none());
    }
}
