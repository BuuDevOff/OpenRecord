//! A continuous PCM stream built from timestamped audio frames.
//!
//! An encoder that stamps its output from a sample count (as the AAC
//! encoder does: one packet per 1024 samples) needs input without gaps
//! or overlaps. [`PcmTimeline`] keeps that promise: it converts each
//! frame to interleaved samples (signed 16-bit by default, or any
//! [`PcmSample`]: [`I24`] and `f32` too), fills a gap before a frame
//! with silence and drops the part of a frame that overlaps what was
//! already taken, counting each.
//!
//! A gap longer than [`MAX_GAP_SECONDS`] is not a few lost blocks: the
//! computer slept. Hours of silence would fill the memory and hold the
//! sound back while they are encoded, so the stream jumps instead: a few
//! packets of silence bring the encoder to the edge of a packet and lead
//! into the sound that follows, and [`PcmTimeline::packet_time`] gives the
//! packets after the jump their own time. The video leaves the same time
//! out, and the containers keep the time of each packet.

use std::fmt;

use openrecord_media_core::{AudioFrame, SampleFormat};

/// Longest gap filled with silence, in seconds; the stream jumps over a
/// longer one.
const MAX_GAP_SECONDS: i64 = 10;
/// Longest gap jumped over, in seconds: a day, which the 32-bit sample
/// durations of an MP4 file still hold at 48 kHz. A longer one means the
/// clock or the source is broken.
const MAX_JUMP_SECONDS: i64 = 24 * 3_600;

/// A frame [`PcmTimeline`] cannot take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmError(String);

impl fmt::Display for PcmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PcmError {}

/// Turns timestamped frames into one continuous interleaved `i16` stream.
#[derive(Debug)]
pub struct PcmTimeline {
    sample_rate: u32,
    channels: u8,
    /// Samples per channel of one packet, and the encoder's delay: packet
    /// `k` holds the samples from `k * packet - delay` on.
    packet: i64,
    delay: i64,
    start: Option<i64>,
    next: i64,
    /// Every jump: the first packet after it, and all the time left out
    /// so far. At least [`MAX_GAP_SECONDS`] apart, so few.
    jumps: Vec<(i64, i64)>,
    clipped: u64,
    silence: u64,
    dropped: u64,
}

/// Convert a float sample to 16 bits, saturating; `true` when it had to
/// be clipped (outside [-1, 1], or not a number).
fn to_i16(sample: f32) -> (i16, bool) {
    if !sample.is_finite() {
        return (0, true);
    }
    let clipped = !(-1.0..=1.0).contains(&sample);
    // The value is clamped to [-32767, 32767] first, so the cast is exact.
    #[allow(clippy::cast_possible_truncation)]
    let value = (sample.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
    (value, clipped)
}

/// A sample type [`PcmTimeline`] produces.
pub trait PcmSample: Copy + Default {
    /// The sample a signed 16-bit input sample becomes.
    fn from_i16(value: i16) -> Self;

    /// The sample a float input sample becomes, and `true` when it had to
    /// be clipped or replaced (a value that is not a number).
    fn from_f32(value: f32) -> (Self, bool);
}

impl PcmSample for i16 {
    fn from_i16(value: i16) -> Self {
        value
    }

    fn from_f32(value: f32) -> (Self, bool) {
        to_i16(value)
    }
}

/// A signed 24-bit sample, held in the low bits of an `i32`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct I24(pub i32);

impl I24 {
    /// Largest value: 2^23 - 1.
    pub const MAX: i32 = 8_388_607;
}

impl PcmSample for I24 {
    fn from_i16(value: i16) -> Self {
        Self(i32::from(value) << 8)
    }

    fn from_f32(value: f32) -> (Self, bool) {
        if !value.is_finite() {
            return (Self(0), true);
        }
        let clipped = !(-1.0..=1.0).contains(&value);
        // Clamped to [-2^23 + 1, 2^23 - 1] first, so the cast is exact.
        #[allow(clippy::cast_possible_truncation)]
        let scaled = (f64::from(value.clamp(-1.0, 1.0)) * f64::from(Self::MAX)).round() as i32;
        (Self(scaled), clipped)
    }
}

/// Floats pass through unchanged (a float stream has headroom above full
/// scale); only values that are not numbers are replaced by silence and
/// counted. 16-bit input is scaled by 1/32768.
impl PcmSample for f32 {
    fn from_i16(value: i16) -> Self {
        f32::from(value) / 32_768.0
    }

    fn from_f32(value: f32) -> (Self, bool) {
        if value.is_finite() {
            (value, false)
        } else {
            (0.0, true)
        }
    }
}

impl PcmTimeline {
    /// A timeline for `channels` channels at `sample_rate` hertz.
    #[must_use]
    pub fn new(sample_rate: u32, channels: u8) -> Self {
        Self {
            sample_rate,
            channels,
            packet: 1,
            delay: 0,
            start: None,
            next: 0,
            jumps: Vec::new(),
            clipped: 0,
            silence: 0,
            dropped: 0,
        }
    }

    /// The same timeline for an encoder whose packets hold `samples`
    /// samples per channel, the first `delay` of them its own delay. To be
    /// set before the first frame.
    #[must_use]
    pub fn with_packets(mut self, samples: u32, delay: u32) -> Self {
        self.packet = i64::from(samples.max(1));
        self.delay = i64::from(delay);
        self
    }

    /// Time of the first sample packet `index` decodes to, in
    /// `1/sample_rate` ticks.
    #[must_use]
    pub fn packet_time(&self, index: i64) -> i64 {
        let left_out = self
            .jumps
            .iter()
            .rev()
            .find(|(first, _)| *first <= index)
            .map_or(0, |(_, left_out)| *left_out);
        self.start.unwrap_or(0) - self.delay + index * self.packet + left_out
    }

    /// Samples per channel given to the encoder so far, silence included.
    #[must_use]
    pub fn taken(&self) -> i64 {
        self.start
            .map_or(0, |start| self.next - start - self.left_out())
    }

    /// The time jumped over so far, in samples.
    fn left_out(&self) -> i64 {
        self.jumps.last().map_or(0, |(_, left_out)| *left_out)
    }

    /// The silence that stands for a gap of `gap` samples before the next
    /// one: all of it, or what a jump over it needs.
    fn silence_for(&mut self, gap: i64) -> Result<i64, PcmError> {
        let rate = i64::from(self.sample_rate);
        if gap > MAX_JUMP_SECONDS * rate {
            return Err(PcmError(format!(
                "frame starts {gap} samples after the previous one ended"
            )));
        }
        // To the edge of a packet and one packet more, so that the sound
        // before the gap is whole; then one packet of silence before the
        // sound that follows, which a decoder that starts there fades in.
        let taken = self.taken() + self.delay;
        let before = (self.packet - taken % self.packet) % self.packet + self.packet;
        let silence = before + self.packet;
        if gap <= MAX_GAP_SECONDS * rate || gap <= silence {
            return Ok(gap);
        }
        let first = (taken + before) / self.packet;
        self.jumps.push((first, self.left_out() + gap - silence));
        tracing::info!(
            seconds = gap / rate.max(1),
            "the sound goes on after a hole (not taken for a while, or the computer slept)"
        );
        Ok(silence)
    }

    /// Time of the first sample taken, in `1/sample_rate` ticks.
    #[must_use]
    pub fn start(&self) -> Option<i64> {
        self.start
    }

    /// Time of the sample the next frame should start at.
    #[must_use]
    pub fn next(&self) -> Option<i64> {
        self.start.map(|_| self.next)
    }

    /// Samples (single values, every channel counted) that had to be
    /// clipped to the output range, or replaced because they were not
    /// numbers.
    #[must_use]
    pub fn clipped_samples(&self) -> u64 {
        self.clipped
    }

    /// Sample frames of silence inserted to fill gaps.
    #[must_use]
    pub fn silence_inserted(&self) -> u64 {
        self.silence
    }

    /// Sample frames dropped because they overlapped earlier input.
    #[must_use]
    pub fn overlap_dropped(&self) -> u64 {
        self.dropped
    }

    /// Append `frame` to `out` as signed 16-bit samples, after any
    /// silence its gap needs. Returns the number of sample frames
    /// appended.
    pub fn push(&mut self, frame: &AudioFrame, out: &mut Vec<i16>) -> Result<u64, PcmError> {
        self.push_samples(frame, out)
    }

    /// Append `frame` to `out` as `S` samples, after any silence its gap
    /// needs. Returns the number of sample frames appended.
    pub fn push_samples<S: PcmSample>(
        &mut self,
        frame: &AudioFrame,
        out: &mut Vec<S>,
    ) -> Result<u64, PcmError> {
        if frame.sample_rate != self.sample_rate {
            return Err(PcmError(format!(
                "frame rate {} Hz, encoder {} Hz",
                frame.sample_rate, self.sample_rate
            )));
        }
        let channels = usize::from(self.channels);
        if frame.layout.channel_count() != self.channels {
            return Err(PcmError(format!(
                "frame has {} channels, encoder {}",
                frame.layout.channel_count(),
                self.channels
            )));
        }
        let count = frame.samples_per_channel as usize;
        let bytes_per_sample = match frame.format {
            SampleFormat::I16Interleaved => 2,
            SampleFormat::F32Interleaved | SampleFormat::F32Planar => 4,
        };
        if frame.data.len() < count * channels * bytes_per_sample {
            return Err(PcmError(format!(
                "frame holds {} bytes, {count} samples need {}",
                frame.data.len(),
                count * channels * bytes_per_sample
            )));
        }
        let at = frame
            .pts
            .rescale(self.sample_rate)
            .map_err(|error| PcmError(format!("frame time {}: {error}", frame.pts)))?
            .ticks;
        if self.start.is_none() {
            self.start = Some(at);
            self.next = at;
        }
        let mut skip = 0_usize;
        let mut appended = 0_u64;
        if at > self.next {
            let silence = self.silence_for(at.saturating_sub(self.next))?;
            let gap_len = usize::try_from(silence).unwrap_or(0);
            out.resize(out.len() + gap_len * channels, S::default());
            let gap = gap_len as u64;
            self.silence += gap;
            self.next = at;
            appended += gap;
        } else if at < self.next {
            let overlap = usize::try_from(self.next - at).unwrap_or(usize::MAX);
            skip = overlap.min(count);
            self.dropped += skip as u64;
        }
        out.reserve((count - skip) * channels);
        for index in skip..count {
            for channel in 0..channels {
                let value = match frame.format {
                    SampleFormat::I16Interleaved => {
                        let at = (index * channels + channel) * 2;
                        S::from_i16(i16::from_le_bytes([frame.data[at], frame.data[at + 1]]))
                    }
                    SampleFormat::F32Interleaved | SampleFormat::F32Planar => {
                        let at = if frame.format == SampleFormat::F32Planar {
                            (channel * count + index) * 4
                        } else {
                            (index * channels + channel) * 4
                        };
                        let raw = [
                            frame.data[at],
                            frame.data[at + 1],
                            frame.data[at + 2],
                            frame.data[at + 3],
                        ];
                        let (value, clipped) = S::from_f32(f32::from_le_bytes(raw));
                        self.clipped += u64::from(clipped);
                        value
                    }
                };
                out.push(value);
            }
        }
        let taken = (count - skip) as u64;
        self.next += i64::try_from(taken).unwrap_or(i64::MAX);
        Ok(appended + taken)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ChannelLayout, Timestamp};

    use super::*;

    fn frame(at: i64, samples: &[f32], layout: ChannelLayout) -> AudioFrame {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout,
            sample_rate: 48_000,
            samples_per_channel: u32::try_from(samples.len() / usize::from(layout.channel_count()))
                .unwrap(),
            data: Arc::from(bytes),
            pts: Timestamp::new(at, 48_000),
        }
    }

    #[test]
    fn floats_are_scaled_and_saturated() {
        assert_eq!(to_i16(0.0), (0, false));
        assert_eq!(to_i16(1.0), (32_767, false));
        assert_eq!(to_i16(-1.0), (-32_767, false));
        assert_eq!(to_i16(0.5), (16_384, false));
        assert_eq!(to_i16(1.5), (32_767, true));
        assert_eq!(to_i16(-7.0), (-32_767, true));
        assert_eq!(to_i16(f32::NAN), (0, true));
    }

    #[test]
    fn gaps_become_silence_and_overlaps_are_dropped() {
        let mut timeline = PcmTimeline::new(48_000, 2);
        let mut out = Vec::new();
        assert_eq!(
            timeline
                .push(
                    &frame(100, &[0.5, -0.5, 1.0, 2.0], ChannelLayout::Stereo),
                    &mut out
                )
                .unwrap(),
            2
        );
        assert_eq!(timeline.start(), Some(100));
        assert_eq!(timeline.next(), Some(102));
        assert_eq!(timeline.clipped_samples(), 1);
        // Starts 3 samples late: 3 frames of silence first.
        assert_eq!(
            timeline
                .push(&frame(105, &[0.25, 0.25], ChannelLayout::Stereo), &mut out)
                .unwrap(),
            4
        );
        assert_eq!(timeline.silence_inserted(), 3);
        // Overlaps the last sample: that one is dropped.
        assert_eq!(
            timeline
                .push(
                    &frame(105, &[0.0, 0.0, 0.1, 0.1], ChannelLayout::Stereo),
                    &mut out
                )
                .unwrap(),
            1
        );
        assert_eq!(timeline.overlap_dropped(), 1);
        assert_eq!(timeline.next(), Some(107));
        assert_eq!(
            out,
            vec![16_384, -16_384, 32_767, 32_767, 0, 0, 0, 0, 0, 0, 8192, 8192, 3277, 3277]
        );
    }

    #[test]
    fn a_long_gap_is_jumped_over_at_the_edge_of_a_packet() {
        // Packets of 1000 samples, 100 of them the encoder's delay.
        let mut timeline = PcmTimeline::new(48_000, 1).with_packets(1_000, 100);
        let mut out = Vec::new();
        let mut push = |timeline: &mut PcmTimeline, at: i64| {
            timeline
                .push(&frame(at, &[0.5; 480], ChannelLayout::Mono), &mut out)
                .unwrap()
        };
        assert_eq!(push(&mut timeline, 5_000), 480);
        assert_eq!(timeline.packet_time(0), 4_900);
        let hour = 48_000 * 3_600;
        // 580 of packet 0 taken: 420 to its edge, packet 1 silent, and
        // packet 2 silent in front of the sound.
        assert_eq!(push(&mut timeline, 5_480 + hour), 2_420 + 480);
        assert_eq!(timeline.silence_inserted(), 2_420);
        assert_eq!(timeline.packet_time(1), 5_900);
        assert_eq!(timeline.packet_time(3), 5_480 + hour);
        assert_eq!(timeline.packet_time(2), 4_480 + hour);
        assert_eq!(timeline.taken(), 480 + 2_420 + 480);
        assert_eq!(timeline.next(), Some(5_480 + hour + 480));
        // A second one adds up.
        push(&mut timeline, 5_960 + 3 * hour);
        assert_eq!(timeline.packet_time(2), 4_480 + hour);
        let after = timeline.taken() - 480 + 100;
        assert_eq!(after % 1_000, 0);
        assert_eq!(timeline.packet_time(after / 1_000), 5_960 + 3 * hour);
    }

    #[test]
    fn integer_and_planar_frames_are_read() {
        let mut timeline = PcmTimeline::new(48_000, 2);
        let mut out = Vec::new();
        let ints = AudioFrame {
            format: SampleFormat::I16Interleaved,
            layout: ChannelLayout::Stereo,
            sample_rate: 48_000,
            samples_per_channel: 1,
            data: Arc::from(vec![0x01, 0x00, 0xFF, 0xFF]),
            pts: Timestamp::new(0, 48_000),
        };
        timeline.push(&ints, &mut out).unwrap();
        let mut planar = frame(1, &[0.5, 0.25, -0.5, -0.25], ChannelLayout::Stereo);
        planar.format = SampleFormat::F32Planar;
        timeline.push(&planar, &mut out).unwrap();
        assert_eq!(out, vec![1, -1, 16_384, -16_384, 8192, -8192]);
    }

    #[test]
    fn wider_and_float_samples_are_produced() {
        assert_eq!(I24::from_f32(1.0), (I24(I24::MAX), false));
        assert_eq!(I24::from_f32(-2.0), (I24(-I24::MAX), true));
        assert_eq!(I24::from_f32(0.5), (I24(4_194_304), false));
        assert_eq!(I24::from_f32(f32::INFINITY), (I24(0), true));
        assert_eq!(I24::from_i16(-1), I24(-256));
        assert_eq!(f32::from_i16(-32_768), -1.0);
        assert_eq!(f32::from_f32(1.5), (1.5, false));
        assert_eq!(f32::from_f32(f32::NAN), (0.0, true));

        let mut timeline = PcmTimeline::new(48_000, 1);
        let mut wide: Vec<I24> = Vec::new();
        timeline
            .push_samples(&frame(0, &[0.25, 3.0], ChannelLayout::Mono), &mut wide)
            .unwrap();
        timeline
            .push_samples(&frame(3, &[-0.25], ChannelLayout::Mono), &mut wide)
            .unwrap();
        assert_eq!(
            wide,
            vec![I24(2_097_152), I24(I24::MAX), I24(0), I24(-2_097_152)]
        );
        assert_eq!(timeline.clipped_samples(), 1);
        assert_eq!(timeline.silence_inserted(), 1);

        let mut timeline = PcmTimeline::new(48_000, 1);
        let mut floats: Vec<f32> = Vec::new();
        timeline
            .push_samples(&frame(0, &[0.25, 3.0], ChannelLayout::Mono), &mut floats)
            .unwrap();
        assert_eq!(floats, vec![0.25, 3.0]);
        assert_eq!(timeline.clipped_samples(), 0);
    }

    #[test]
    fn mismatched_frames_are_rejected() {
        let mut timeline = PcmTimeline::new(48_000, 2);
        let mut out = Vec::new();
        assert!(timeline
            .push(&frame(0, &[0.0], ChannelLayout::Mono), &mut out)
            .is_err());
        let mut wrong_rate = frame(0, &[0.0, 0.0], ChannelLayout::Stereo);
        wrong_rate.sample_rate = 44_100;
        assert!(timeline.push(&wrong_rate, &mut out).is_err());
        let mut short = frame(0, &[0.0, 0.0], ChannelLayout::Stereo);
        short.samples_per_channel = 2;
        assert!(timeline.push(&short, &mut out).is_err());
        timeline
            .push(&frame(0, &[0.0, 0.0], ChannelLayout::Stereo), &mut out)
            .unwrap();
        assert!(timeline
            .push(
                &frame(48_000 * 86_402, &[0.0, 0.0], ChannelLayout::Stereo),
                &mut out
            )
            .is_err());
    }
}
