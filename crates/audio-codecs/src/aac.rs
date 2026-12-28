//! AAC-LC encoder written in Rust, for the systems without one of their own.
//!
//! [`SoftwareAacEncoder`] takes 44.1 or 48 kHz audio in mono or stereo and
//! makes one raw packet of [`AAC_FRAME_SAMPLES`] samples at a time, at most at
//! the average bitrate of its configuration: easy moments take less, and what
//! they leave is kept for hard ones, within the decoder buffer of the
//! standard (6144 bits a channel).
//!
//! It has long and short windows, scale factors set by a small masking model,
//! the best Huffman codebook for each band, and middle and side stereo. It
//! has no temporal noise shaping, noise substitution or intensity stereo.
//!
//! A decoder outputs [`AAC_FRAME_SAMPLES`] samples before the first one given
//! ([`AudioEncoder::delay_samples`]). As with [`crate::opus`], an end mark
//! ([`EncodedPacket::audio_end`]) goes before the last packet.

mod coding;
mod frame;
mod mdct;
mod model;
mod tables;

use std::collections::VecDeque;

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};

use self::frame::{overhead, window_bands, write_frame, Layout, Sequence, Source, LONG, SHORT};
use self::mdct::Mdct;
use self::model::{Band, Falls};
use crate::pcm::PcmTimeline;
use crate::{asc, AAC_FRAME_SAMPLES};

/// Backend identifier of the AAC-LC encoder written in Rust.
pub const SOFTWARE_AAC_BACKEND: &str = "software.aac";

/// Lowest and highest bitrate per channel, in kbit/s.
const KBPS_PER_CHANNEL: std::ops::RangeInclusive<u32> = 48..=192;
/// Samples looked at after a window, to know whether the next is short.
const AHEAD: usize = LONG / 2;
/// The most bits a channel may take in a frame.
const MOST_BITS: u32 = 6144;
/// Loudest input, in full scales: more would be noise anyway.
const LOUDEST: f32 = 8.0;
/// How many times louder than before a block of samples is in an attack.
const ATTACK: f32 = 10.0;
/// Energy under which nothing is an attack, in squares of 16-bit steps.
const FAINT: f32 = 128.0 * 100.0;
/// Range of the noise tried, in quarters of a power of two: from a thousandth
/// of what is not heard to more than any signal.
const LOUDNESS: std::ops::Range<i32> = -40..200;

/// Check `config` against what [`SoftwareAacEncoder`] accepts: AAC at 44.1 or
/// 48 kHz, mono or stereo, from 48 to 192 kbit/s per channel.
///
/// # Errors
///
/// [`EncoderError::UnsupportedConfig`], saying what is accepted.
pub fn validate_software_aac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Aac {
        return refuse(format!(
            "{SOFTWARE_AAC_BACKEND} encodes AAC only, not {:?}",
            config.codec
        ));
    }
    if !matches!(config.sample_rate, 44_100 | 48_000) {
        return refuse(format!(
            "AAC takes 44100 or 48000 Hz here, not {}",
            config.sample_rate
        ));
    }
    if !matches!(config.channels, 1 | 2) {
        return refuse(format!(
            "AAC takes 1 or 2 channels here, not {}",
            config.channels
        ));
    }
    let channels = u32::from(config.channels);
    let (low, high) = (
        KBPS_PER_CHANNEL.start() * channels,
        KBPS_PER_CHANNEL.end() * channels,
    );
    if !(low..=high).contains(&config.bitrate_kbps) {
        return refuse(format!(
            "AAC with {channels} channels takes {low} to {high} kbps, not {}",
            config.bitrate_kbps
        ));
    }
    Ok(())
}

/// Highest frequency kept, in hertz: fewer lines, better coded, when bits are
/// few.
fn bandwidth(kbps_per_channel: u32) -> u32 {
    match kbps_per_channel {
        ..56 => 14_000,
        56..72 => 16_500,
        72..96 => 18_500,
        _ => 20_000,
    }
}

/// Finds the attacks a long window would smear.
#[derive(Debug, Default)]
struct Attacks {
    last: f32,
    /// Energies of the high frequencies of the last blocks.
    before: VecDeque<f32>,
}

impl Attacks {
    /// The short window of the frame in which the sound suddenly rises, given
    /// the samples these windows are centred on.
    fn find(&mut self, samples: &[f32]) -> Option<usize> {
        let mut found = None;
        for (n, block) in samples.as_chunks::<SHORT>().0.iter().enumerate() {
            let mut energy = 0.0;
            for &sample in block {
                energy += (sample - self.last).powi(2);
                self.last = sample;
            }
            #[allow(clippy::cast_precision_loss)] // At most eight.
            let usual = self.before.iter().sum::<f32>() / self.before.len().max(1) as f32;
            if energy > FAINT && energy > ATTACK * usual {
                found.get_or_insert(n);
            }
            if self.before.len() == 8 {
                self.before.pop_front();
            }
            self.before.push_back(energy);
        }
        found
    }
}

/// One channel's samples and its search for attacks.
#[derive(Debug)]
struct Channel {
    /// Samples from the start of the next window on, in 16-bit steps.
    samples: Vec<f32>,
    attacks: Attacks,
}

/// The tools shared by the channels.
#[derive(Debug)]
struct Tools {
    long: Mdct,
    short: Mdct,
    long_slope: Vec<f64>,
    short_slope: Vec<f64>,
    long_falls: Falls,
    short_falls: Falls,
    /// Bands coded in a long and in a short window.
    long_bands: usize,
    short_bands: usize,
}

/// The rising half of a sine window of twice `size` samples.
#[allow(clippy::cast_precision_loss)] // At most 1024.
fn slope(size: usize) -> Vec<f64> {
    (0..size)
        .map(|n| ((n as f64 + 0.5) * std::f64::consts::PI / (2 * size) as f64).sin())
        .collect()
}

impl Tools {
    fn new(sample_rate: u32, hertz: u32) -> Self {
        let bands = |size: usize, short: bool| {
            let line = hertz as usize * 2 * size / sample_rate as usize;
            let edges = window_bands(short);
            edges.iter().position(|&edge| edge >= line)
        };
        Self {
            long: Mdct::new(LONG),
            short: Mdct::new(SHORT),
            long_slope: slope(LONG),
            short_slope: slope(SHORT),
            long_falls: Falls::new(window_bands(false), LONG, sample_rate),
            short_falls: Falls::new(window_bands(true), SHORT, sample_rate),
            long_bands: bands(LONG, false).unwrap_or(window_bands(false).len() - 1),
            short_bands: bands(SHORT, true).unwrap_or(window_bands(true).len() - 1),
        }
    }

    fn layout(&self, sequence: Sequence, attack: Option<usize>) -> Layout {
        if sequence != Sequence::Short {
            return Layout::new(sequence, vec![1], self.long_bands);
        }
        // The windows before the attack, the two it is in, and the rest.
        let attack = attack.unwrap_or(4);
        let groups = [attack, 2.min(8 - attack), 6_usize.saturating_sub(attack)];
        let groups = groups.into_iter().filter(|&windows| windows > 0).collect();
        Layout::new(sequence, groups, self.short_bands)
    }

    /// The 1024 lines of the 2048 samples of a frame, short windows one after
    /// the other.
    fn spectrum(&mut self, samples: &[f32], sequence: Sequence) -> Vec<f32> {
        let mut lines = vec![0.0; LONG];
        if sequence == Sequence::Short {
            for (n, lines) in lines.as_chunks_mut::<SHORT>().0.iter_mut().enumerate() {
                let window = &samples[LONG / 2 - SHORT / 2 + n * SHORT..][..2 * SHORT];
                let window = windowed(window, &self.short_slope, &self.short_slope);
                self.short.forward(&window, lines);
            }
            return lines;
        }
        let (mut rise, mut fall) = (&self.long_slope, &self.long_slope);
        if sequence == Sequence::Stop {
            rise = &self.short_slope;
        }
        if sequence == Sequence::Start {
            fall = &self.short_slope;
        }
        let window = windowed(&samples[..2 * LONG], rise, fall);
        self.long.forward(&window, &mut lines);
        lines
    }

    /// The channel's lines in coded order and what masks each band.
    fn analyse(&self, layout: &Layout, spectrum: &[f32]) -> (Vec<f32>, Vec<Band>) {
        let falls = if layout.is_short() {
            &self.short_falls
        } else {
            &self.long_falls
        };
        let lines = layout.arrange(spectrum);
        let mut bands = Vec::with_capacity(layout.edges.len());
        let mut all = layout.split(&lines);
        for _ in &layout.groups {
            bands.extend(falls.bands(all.by_ref().take(layout.bands)));
        }
        drop(all);
        (lines, bands)
    }
}

/// `samples` under a window that rises and falls along these slopes, each in
/// the middle of its half.
fn windowed(samples: &[f32], rise: &[f64], fall: &[f64]) -> Vec<f64> {
    let half = samples.len() / 2;
    let at = |n: usize, slope: &[f64]| {
        let flat = (half - slope.len()) / 2;
        match n.checked_sub(flat) {
            None => 0.0,
            Some(n) => slope.get(n).copied().unwrap_or(1.0),
        }
    };
    samples
        .iter()
        .enumerate()
        .map(|(n, &sample)| {
            let weight = if n < half {
                at(n, rise)
            } else {
                at(2 * half - 1 - n, fall)
            };
            f64::from(sample) * weight
        })
        .collect()
}

/// Turn the bands that cost less so into half sums and half differences.
fn pair_up(layout: &Layout, channels: &mut [(Vec<f32>, Vec<Band>)]) -> Vec<bool> {
    let [(left, left_bands), (right, right_bands)] = channels else {
        return Vec::new();
    };
    let mut middle = Vec::with_capacity(left_bands.len());
    for (n, edge) in layout.edges.windows(2).enumerate() {
        let lines = edge[0]..edge[1];
        let (l, r) = (left_bands[n], right_bands[n]);
        let pairs = left[lines.clone()].iter().zip(&right[lines.clone()]);
        let (sums, differences): (Vec<f32>, Vec<f32>) =
            pairs.map(|(l, r)| ((l + r) / 2.0, (l - r) / 2.0)).unzip();
        // The noise of both ends up in each of the two channels.
        let masked = l.masked.min(r.masked) / 2.0;
        let halves = [Band::of(&sums), Band::of(&differences)].map(|half| Band {
            masked,
            quiet: half.quiet / 2.0,
            ..half
        });
        let apart = l.demand(l.masked) + r.demand(r.masked);
        let together = halves[0].demand(masked) + halves[1].demand(masked);
        middle.push(together < apart);
        if together < apart {
            left[lines.clone()].copy_from_slice(&sums);
            right[lines].copy_from_slice(&differences);
            [left_bands[n], right_bands[n]] = halves;
        }
    }
    middle
}

/// The bits frames may take: an average, and what easy frames left over.
#[derive(Debug)]
struct Budget {
    average: f64,
    left: f64,
    most: f64,
}

impl Budget {
    fn new(config: &AudioEncoderConfig) -> Self {
        let average = f64::from(config.bitrate_kbps) * 1000.0 * f64::from(AAC_FRAME_SAMPLES)
            / f64::from(config.sample_rate);
        Self {
            average,
            left: 0.0,
            most: f64::from(MOST_BITS * u32::from(config.channels)),
        }
    }

    /// Bits of the next frame, more for one with an attack.
    fn next(&self, attack: bool) -> u32 {
        let room = self.most - self.average;
        let extra = if attack {
            self.left * 0.7
        } else {
            // Keeps about a third of what can be kept for the next attack.
            ((self.left - room * 0.3) * 0.2).max(-self.average * 0.1)
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // At most 12288.
        let bits = (self.average + extra.min(self.left)).min(self.most) as u32;
        // A packet is whole bytes.
        bits / 8 * 8
    }

    fn spend(&mut self, bytes: usize) {
        #[allow(clippy::cast_precision_loss)] // At most 1536.
        let bits = (bytes * 8) as f64;
        self.left = (self.left + self.average - bits).min(self.most - self.average);
    }
}

/// An AAC-LC encoder session; see the module documentation.
#[derive(Debug)]
pub struct SoftwareAacEncoder {
    config: AudioEncoderConfig,
    record: Bytes,
    timeline: PcmTimeline,
    tools: Tools,
    channels: Vec<Channel>,
    /// The attack in the next frame, already looked for.
    attack: Option<usize>,
    /// Whether the last frame had short windows.
    after_short: bool,
    budget: Budget,
    /// Input as it comes, interleaved; reused.
    input: Vec<f32>,
    packets: i64,
    pending: Vec<EncodedPacket>,
    flushed: bool,
}

impl SoftwareAacEncoder {
    /// Open an encoder for `config`.
    ///
    /// # Errors
    ///
    /// What [`validate_software_aac`] refuses.
    pub fn open(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        validate_software_aac(&config)?;
        let record = asc::aac_lc(config.sample_rate, config.channels).ok_or_else(|| {
            EncoderError::UnsupportedConfig("no AudioSpecificConfig for this format".to_owned())
        })?;
        let hertz = bandwidth(config.bitrate_kbps / u32::from(config.channels));
        let channel = || Channel {
            // The first window starts a frame before the sound.
            samples: vec![0.0; LONG],
            attacks: Attacks::default(),
        };
        Ok(Self {
            record: Bytes::copy_from_slice(&record),
            timeline: PcmTimeline::new(config.sample_rate, config.channels)
                .with_packets(AAC_FRAME_SAMPLES, AAC_FRAME_SAMPLES),
            tools: Tools::new(config.sample_rate, hertz),
            channels: (0..config.channels).map(|_| channel()).collect(),
            attack: None,
            after_short: false,
            budget: Budget::new(&config),
            config,
            input: Vec::new(),
            packets: 0,
            pending: Vec::new(),
            flushed: false,
        })
    }

    /// The first attack of either channel, since both have the same windows,
    /// in the frame whose short windows are centred from `at` on.
    fn find_attack(&mut self, at: usize) -> Option<usize> {
        self.channels
            .iter_mut()
            .filter_map(|channel| channel.attacks.find(&channel.samples[at..][..LONG]))
            .min()
    }

    /// The windows of the next frame: short ones around an attack, and long
    /// ones shaped to meet them.
    fn sequence(&mut self) -> (Sequence, Option<usize>) {
        if self.packets == 0 {
            self.attack = self.find_attack(AHEAD);
        }
        let attack = self.attack;
        self.attack = self.find_attack(LONG + AHEAD);
        let next = self.attack.is_some();
        let sequence = match (self.after_short, next) {
            _ if attack.is_some() => Sequence::Short,
            (true, true) => Sequence::Short,
            (true, false) => Sequence::Stop,
            (false, true) => Sequence::Start,
            (false, false) => Sequence::Long,
        };
        self.after_short = sequence == Sequence::Short;
        (sequence, attack)
    }

    /// Encode every frame whose samples, and those looked at after it, came.
    fn encode_whole(&mut self) {
        while self.channels[0].samples.len() >= 2 * LONG + AHEAD {
            let (sequence, attack) = self.sequence();
            let data = self.encode_frame(sequence, attack);
            self.budget.spend(data.len());
            let at = Timestamp::new(
                self.timeline.packet_time(self.packets),
                self.config.sample_rate,
            );
            self.pending.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(data),
                pts: at,
                dts: at,
                is_keyframe: true,
            });
            self.packets += 1;
            for channel in &mut self.channels {
                channel.samples.drain(..LONG);
            }
        }
    }

    fn encode_frame(&mut self, sequence: Sequence, attack: Option<usize>) -> Vec<u8> {
        let layout = self.tools.layout(sequence, attack);
        let mut channels = Vec::with_capacity(2);
        for channel in &self.channels {
            let spectrum = self.tools.spectrum(&channel.samples, sequence);
            channels.push(self.tools.analyse(&layout, &spectrum));
        }
        let middle = pair_up(&layout, &mut channels);
        let sources: Vec<Source> = channels
            .into_iter()
            .map(|(lines, bands)| Source::new(lines, bands))
            .collect();
        let fixed = overhead(&layout, (sources.len() == 2).then_some(&middle));
        let budget = self.budget.next(sequence == Sequence::Short);
        // The least noise that fits, by halves. The loudest leaves every band
        // out, which always fits.
        let (mut fits, mut over) = (LOUDNESS.end, LOUDNESS.start - 1);
        let mut best = None;
        while fits - over > 1 || best.is_none() {
            let tried = if fits - over > 1 {
                i32::midpoint(fits, over)
            } else {
                fits
            };
            #[allow(clippy::cast_precision_loss)] // At most 200.
            let loud = (tried as f32 / 4.0).exp2();
            let coded: Vec<_> = sources
                .iter()
                .map(|source| source.quantize(&layout, loud))
                .collect();
            let bits = fixed + coded.iter().map(|channel| channel.bits).sum::<u32>();
            if bits <= budget || tried == LOUDNESS.end {
                fits = tried;
                best = Some(coded);
            } else {
                over = tried;
            }
        }
        write_frame(&layout, &best.unwrap_or_default(), &middle)
    }

    /// Take the samples of `input`, one channel from the other.
    fn take_input(&mut self) {
        let count = self.channels.len();
        for (n, channel) in self.channels.iter_mut().enumerate() {
            let samples = self.input.iter().skip(n).step_by(count);
            channel
                .samples
                .extend(samples.map(|sample| sample.clamp(-LOUDEST, LOUDEST) * 32_768.0));
        }
        self.input.clear();
    }

    /// Encode what is left, filled up with silence to whole packets, the end
    /// mark before the last one.
    fn encode_rest(&mut self) {
        let Some(end) = self.timeline.next() else {
            return;
        };
        let frame = i64::from(AAC_FRAME_SAMPLES);
        let packets = (self.timeline.taken() + 2 * frame - 1) / frame;
        let left = usize::try_from(packets - self.packets).unwrap_or(0);
        if left == 0 {
            return;
        }
        for channel in &mut self.channels {
            channel.samples.resize((left + 1) * LONG + AHEAD, 0.0);
        }
        let before = self.pending.len();
        self.encode_whole();
        let last_at = self.timeline.packet_time(packets - 1);
        if last_at + frame > end {
            let rate = self.config.sample_rate;
            let mark =
                EncodedPacket::audio_end(Timestamp::new(last_at, rate), Timestamp::new(end, rate));
            let last = self.pending.len().saturating_sub(1).max(before);
            self.pending.insert(last, mark);
        }
    }
}

impl AudioEncoder for SoftwareAacEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        self.timeline
            .push_samples(frame, &mut self.input)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        self.take_input();
        self.encode_whole();
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.flushed {
            self.flushed = true;
            self.encode_rest();
            let replaced = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if replaced + silence + dropped > 0 {
                tracing::info!(replaced, silence, dropped, "AAC input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    /// The `AudioSpecificConfig`.
    fn codec_config(&self) -> Option<Bytes> {
        Some(self.record.clone())
    }

    /// One frame: the first window starts that long before the sound.
    fn delay_samples(&self) -> u32 {
        AAC_FRAME_SAMPLES
    }
}

#[cfg(test)]
mod tests;
