//! Sound at another speed with its pitch kept: waveform-similarity
//! overlap-add (WSOLA) (`TASK.md` 17.7d, ADR-0301).
//!
//! The output is a chain of windows of [`WINDOW_MS`], each crossfaded over
//! half its length with the one before. The window that should start at
//! source time `t × speed` is moved by up to [`SEARCH_MS`] to where its
//! start looks most like the natural continuation of the window before, so
//! periods of a voice or a note line up and the pitch stays. The place is
//! looked for on every channel at once, first every [`COARSE`]th sample,
//! then around the best one; the channels move together, so the stereo
//! image holds.
//!
//! Pure: samples in, samples out, no clock and no thread. Memory is
//! bounded by the window and the search range past what was asked of it.

use super::Speed;

/// Length of a window, in milliseconds: two or three periods of a low
/// voice.
pub const WINDOW_MS: u32 = 40;
/// How far a window may move, in milliseconds.
pub const SEARCH_MS: u32 = 12;
/// Step of the first pass of the search, in samples.
const COARSE: usize = 8;

/// Interleaved samples at another speed; see the module documentation.
#[derive(Debug)]
pub struct TimeStretch {
    channels: usize,
    speed: Speed,
    /// Half a window, in samples per channel: the output step.
    hop: usize,
    /// How far a window moves, in samples per channel.
    search: usize,
    /// Interleaved source samples from frame [`Self::first`] on.
    source: Vec<f32>,
    first: u64,
    /// Windows made so far.
    windows: u64,
    /// Where the last window began in the source.
    last: Option<u64>,
    /// Weights of the crossfade: rising half of a Hann window.
    rise: Vec<f32>,
    ended: bool,
}

impl TimeStretch {
    /// `channels` interleaved channels at `rate`, played at `speed`.
    #[must_use]
    pub fn new(rate: u32, channels: u8, speed: Speed) -> Self {
        let samples = |ms: u32| (u64::from(rate) * u64::from(ms) / 1_000) as usize;
        let hop = (samples(WINDOW_MS) / 2).max(COARSE);
        #[allow(clippy::cast_precision_loss)] // a window of a few thousand samples
        let rise = (0..hop)
            .map(|at| {
                let phase = (at as f32 + 0.5) / hop as f32 * std::f32::consts::PI;
                0.5 - 0.5 * phase.cos()
            })
            .collect();
        Self {
            channels: usize::from(channels).max(1),
            speed,
            hop,
            search: samples(SEARCH_MS),
            source: Vec::new(),
            first: 0,
            windows: 0,
            last: None,
            rise,
            ended: false,
        }
    }

    /// Give `samples` of the source, whole frames, in order.
    pub fn push(&mut self, samples: &[f32]) {
        self.source.extend_from_slice(samples);
    }

    /// The source ends here: [`Self::pull`] plays what is left.
    pub fn end(&mut self) {
        self.ended = true;
    }

    /// Source frames given so far.
    #[must_use]
    pub fn given(&self) -> u64 {
        self.first + (self.source.len() / self.channels) as u64
    }

    /// Where the window after `windows` should begin in the source.
    fn ideal(&self, windows: u64) -> u64 {
        windows * self.hop as u64 * u64::from(self.speed.percent()) / 100
    }

    /// The last source frame any output given so far holds.
    #[must_use]
    pub fn reached(&self) -> u64 {
        self.last
            .map_or(0, |last| last + 2 * self.hop as u64)
            .min(self.given())
    }

    /// The samples of one source frame; `None` outside what is held.
    fn frame(&self, frame: u64) -> Option<&[f32]> {
        let at = usize::try_from(frame.checked_sub(self.first)?).ok()?;
        let start = at.checked_mul(self.channels)?;
        self.source.get(start..start + self.channels)
    }

    /// How alike the source is at `from` and at `candidate`, over the
    /// crossfade: the correlation of every channel over the candidate's
    /// energy, every `step`th sample.
    fn likeness(&self, from: u64, candidate: u64, step: usize) -> f32 {
        let (mut product, mut energy) = (0.0_f32, 1e-6_f32);
        for at in (0..self.hop as u64).step_by(step) {
            let (Some(a), Some(b)) = (self.frame(from + at), self.frame(candidate + at)) else {
                break;
            };
            for (a, b) in a.iter().zip(b) {
                product += a * b;
                energy += b * b;
            }
        }
        product / energy.sqrt()
    }

    /// Where the window meant to begin at `ideal` begins, `natural` being
    /// where the window before goes on.
    fn place(&self, ideal: u64, natural: u64) -> u64 {
        let low = ideal.saturating_sub(self.search as u64);
        let high = ideal + self.search as u64;
        if (low..=high).contains(&natural) {
            // Nothing sounds more like the continuation than itself.
            return natural;
        }
        let best = |candidates: &mut dyn Iterator<Item = u64>, step| {
            let mut found = (ideal, f32::NEG_INFINITY);
            for candidate in candidates {
                let likeness = self.likeness(natural, candidate, step);
                if likeness > found.1 {
                    found = (candidate, likeness);
                }
            }
            found.0
        };
        let coarse = best(&mut (low..=high).step_by(COARSE), COARSE / 2);
        let around = COARSE as u64;
        best(
            &mut (coarse.saturating_sub(around).max(low)..=(coarse + around).min(high)),
            2,
        )
    }

    /// Append the output ready now to `out`, whole frames; returns how many
    /// frames came. Output comes in steps of half a window.
    pub fn pull(&mut self, out: &mut Vec<f32>) -> usize {
        let mut made = 0;
        loop {
            let ideal = self.ideal(self.windows);
            let needed = ideal + (self.search + 2 * self.hop) as u64;
            let left = self.given().saturating_sub(ideal);
            if self.given() < needed && !self.ended {
                return made;
            }
            if self.ended && left == 0 {
                return made;
            }
            let at = match self.last {
                None => ideal,
                Some(last) => self.place(ideal, last + self.hop as u64),
            };
            self.emit(at, out);
            made += self.hop;
            self.last = Some(at);
            self.windows += 1;
            self.forget();
        }
    }

    /// Append the first half of the window at `at`, crossfaded with the
    /// second half of the one before.
    fn emit(&self, at: u64, out: &mut Vec<f32>) {
        let sample =
            |frame: u64, channel: usize| self.frame(frame).map_or(0.0, |frame| frame[channel]);
        let before = self.last.map(|last| last + self.hop as u64);
        for (index, rise) in (0_u64..).zip(&self.rise) {
            for channel in 0..self.channels {
                let new = sample(at + index, channel);
                out.push(match before {
                    // The first window begins the sound as it is.
                    None => new,
                    Some(before) => {
                        let old = sample(before + index, channel);
                        old + (new - old) * rise
                    }
                });
            }
        }
    }

    /// Let go of the source no later window can reach.
    fn forget(&mut self) {
        let natural = self.last.map_or(0, |last| last + self.hop as u64);
        let earliest = self
            .ideal(self.windows)
            .saturating_sub(self.search as u64)
            .min(natural);
        let gone = earliest.saturating_sub(self.first);
        let gone = usize::try_from(gone).unwrap_or(usize::MAX);
        let held = self.source.len() / self.channels;
        // A few windows at a time: each copy moves what is kept.
        if gone > 8 * self.hop && gone <= held {
            self.source.drain(..gone * self.channels);
            self.first += gone as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[allow(clippy::cast_precision_loss)]
    fn tone(hz: f32, frames: usize, channels: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|at| {
                let value = 0.5 * (at as f32 / RATE as f32 * hz * std::f32::consts::TAU).sin();
                // The second channel is the first upside down.
                (0..channels).map(move |channel| if channel == 0 { value } else { -value })
            })
            .collect()
    }

    fn stretch(source: &[f32], channels: u8, percent: u16, block: usize) -> Vec<f32> {
        let mut stretch = TimeStretch::new(RATE, channels, Speed::from_percent(percent).unwrap());
        let mut out = Vec::new();
        for block in source.chunks(block * usize::from(channels)) {
            stretch.push(block);
            stretch.pull(&mut out);
        }
        stretch.end();
        stretch.pull(&mut out);
        out
    }

    /// The frequency of one channel, from its rising zero crossings.
    #[allow(clippy::cast_precision_loss)]
    fn hertz(samples: &[f32], channels: usize) -> f32 {
        let left: Vec<f32> = samples.iter().step_by(channels).copied().collect();
        let rising: Vec<usize> = left
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[0] < 0.0 && pair[1] >= 0.0)
            .map(|(at, _)| at)
            .collect();
        let (first, last) = (rising[0], rising[rising.len() - 1]);
        (rising.len() - 1) as f32 * RATE as f32 / (last - first) as f32
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn a_tone_lasts_as_the_speed_says_and_keeps_its_pitch_and_its_level() {
        let seconds = 3;
        for percent in [25, 50, 105, 110, 125, 150, 200] {
            for hz in [110.0, 440.0, 1_250.0] {
                let source = tone(hz, seconds * RATE as usize, 1);
                let out = stretch(&source, 1, percent, 1_024);
                let wanted = source.len() as f32 * 100.0 / f32::from(percent);
                assert!(
                    (out.len() as f32 - wanted).abs() < RATE as f32 * 0.05,
                    "{percent} %: {} samples for {wanted}",
                    out.len()
                );
                let middle = &out[out.len() / 4..out.len() * 3 / 4];
                let heard = hertz(middle, 1);
                assert!(
                    (heard - hz).abs() < hz * 0.01,
                    "{hz} Hz at {percent} % sounds at {heard} Hz"
                );
                let peak = middle.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
                assert!(
                    (0.45..=0.52).contains(&peak),
                    "{hz} Hz at {percent} %: {peak}"
                );
                // No click: a tone never steps by more than its slope.
                let slope = 0.5 * hz * std::f32::consts::TAU / RATE as f32;
                let step = middle
                    .windows(2)
                    .fold(0.0_f32, |step, pair| step.max((pair[1] - pair[0]).abs()));
                assert!(step < slope * 1.6 + 0.01, "{hz} Hz at {percent} %: {step}");
            }
        }
    }

    #[test]
    fn at_its_own_speed_the_sound_comes_back_unchanged() {
        let source = tone(330.0, 48_000, 2);
        let out = stretch(&source, 2, 100, 480);
        assert!(out.len() >= source.len());
        for (at, (a, b)) in source.iter().zip(&out).enumerate() {
            assert!((a - b).abs() < 1e-5, "sample {at}: {a} and {b}");
        }
    }

    #[test]
    fn the_blocks_given_do_not_change_what_comes_out_and_channels_stay_together() {
        let source = tone(200.0, 96_000, 2);
        let whole = stretch(&source, 2, 130, 96_000);
        let small = stretch(&source, 2, 130, 333);
        assert_eq!(whole, small);
        assert!(whole
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| (frame[0] + frame[1]).abs() < 1e-5));
    }

    #[test]
    fn what_it_holds_stays_bounded_and_it_says_how_far_it_reached() {
        let mut stretch = TimeStretch::new(RATE, 1, Speed::from_percent(200).unwrap());
        let block = tone(300.0, 1_024, 1);
        let mut out = Vec::new();
        for _ in 0..2_000 {
            stretch.push(&block);
            stretch.pull(&mut out);
            assert!(stretch.source.len() < 40_000, "{}", stretch.source.len());
            assert!(stretch.reached() <= stretch.given());
        }
        assert!(stretch.given() - stretch.reached() < 4_000);
        out.clear();
        stretch.end();
        stretch.pull(&mut out);
        assert_eq!(stretch.pull(&mut out), 0, "nothing after the end");
        assert_eq!(stretch.reached(), stretch.given());
    }

    #[test]
    fn silence_and_nothing_at_all_give_silence_and_nothing() {
        let out = stretch(&vec![0.0; 48_000], 1, 150, 1_024);
        assert!(!out.is_empty() && out.iter().all(|sample| *sample == 0.0));
        assert_eq!(stretch(&[], 1, 150, 1_024), [0.0; 0]);
    }
}
