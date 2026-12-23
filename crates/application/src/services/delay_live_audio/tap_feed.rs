//! The live part read from the audio engine (`TASK.md` 17.9b, ADR-0243,
//! ADR-0302): the tap of a destination's live mix
//! ([`live_tap`](crate::services::audio_plan::live_split::live_tap)) as
//! the mixing lane reads it, by capture time.
//!
//! The engine stamps each block on the media clock at 48 kHz and fills the
//! blocks a full tap lost with silence, so the samples held are one run
//! without a hole. A read empties the tap into that run, never waiting,
//! and lets go of what lies more than [`HELD`] before the newest sample:
//! the lane reads forward, a few blocks behind the engine. Nothing runs
//! between two reads; a tap nobody reads drops its own blocks.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use openrecord_domain::audio_routing::InputId;
use openrecord_media_core::SampleFormat;

use crate::ports::audio_engine::AudioTapStream;
use crate::ports::live_audio::LiveMixFeed;

/// How much of the newest live audio is held for a lane that reads late.
pub const HELD: Duration = Duration::from_secs(2);

/// The live mix of one destination, from its engine tap.
#[derive(Debug)]
pub struct TapFeed {
    tap: AudioTapStream,
    inputs: BTreeSet<InputId>,
    channels: u8,
    /// Interleaved samples held.
    held: VecDeque<f32>,
    /// The first held frame, counted on the media clock at the tap's rate.
    first: i64,
    /// Blocks that did not hold interleaved `f32` samples of the tap's
    /// layout: left out.
    refused_blocks: u64,
}

impl TapFeed {
    /// The live mix `tap` carries, which holds `inputs` only.
    #[must_use]
    pub fn new(tap: AudioTapStream, inputs: BTreeSet<InputId>) -> Self {
        let channels = tap.layout.channel_count();
        Self {
            tap,
            inputs,
            channels,
            held: VecDeque::new(),
            first: 0,
            refused_blocks: 0,
        }
    }

    /// Blocks left out because their samples were not the tap's.
    #[must_use]
    pub const fn refused_blocks(&self) -> u64 {
        self.refused_blocks
    }

    fn width(&self) -> usize {
        usize::from(self.channels.max(1))
    }

    /// Frames held.
    fn frames(&self) -> usize {
        self.held.len() / self.width()
    }

    /// Take what the tap delivered since the last read.
    fn fill(&mut self) {
        let width = self.width();
        let most = usize::try_from(u128::from(self.tap.sample_rate) * HELD.as_millis() / 1_000)
            .unwrap_or(usize::MAX);
        while let Ok(block) = self.tap.frames.try_recv() {
            let frame = block.frame;
            let samples = frame.data.as_chunks::<4>().0;
            if frame.format != SampleFormat::F32Interleaved
                || frame.layout.channel_count() != self.channels
                || frame.pts.time_base_hz != self.tap.sample_rate
                || !samples.len().is_multiple_of(width)
            {
                self.refused_blocks += 1;
                continue;
            }
            let next = i64::try_from(self.frames())
                .ok()
                .and_then(|frames| self.first.checked_add(frames));
            if self.held.is_empty() || next != Some(frame.pts.ticks) {
                // The first block, or a tap opened again: a new run.
                self.held.clear();
                self.first = frame.pts.ticks;
            }
            self.held
                .extend(samples.iter().map(|bytes| f32::from_le_bytes(*bytes)));
            let past = self.frames().saturating_sub(most);
            if past > 0 {
                self.held.drain(..past * width);
                self.first += i64::try_from(past).unwrap_or(0);
            }
        }
    }
}

/// The first sample captured at or after `ns`, counted on the media clock
/// at `rate`.
fn sample_from(ns: i64, rate: u32) -> i64 {
    let index = -(-i128::from(ns) * i128::from(rate)).div_euclid(1_000_000_000);
    i64::try_from(index).unwrap_or(if ns < 0 { i64::MIN } else { i64::MAX })
}

impl LiveMixFeed for TapFeed {
    fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }

    fn sample_rate(&self) -> u32 {
        self.tap.sample_rate
    }

    fn channels(&self) -> u8 {
        self.channels
    }

    fn read(&mut self, from_ns: i64, out: &mut [f32]) -> usize {
        self.fill();
        let width = self.width();
        let wanted = i128::from(sample_from(from_ns, self.tap.sample_rate));
        let first = i128::from(self.first);
        let mut copied = 0;
        for (at, frame) in out.chunks_exact_mut(width).enumerate() {
            let held = usize::try_from(wanted + at as i128 - first)
                .ok()
                .filter(|index| *index < self.frames());
            let Some(index) = held else { continue };
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = self.held[index * width + channel];
            }
            copied += 1;
        }
        copied
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{AudioFrame, ChannelLayout, Timestamp};

    use super::*;
    use crate::ports::audio_engine::TapId;
    use crate::ports::capture::{CaptureSourceId, CapturedAudioFrame};
    use openrecord_domain::ids::DestinationId;

    /// A block of `frames` stereo frames from sample `at`: left holds the
    /// sample's number, right its opposite.
    fn block(at: i64, frames: i64) -> CapturedAudioFrame {
        #[allow(clippy::cast_precision_loss)]
        let data: Vec<u8> = (at..at + frames)
            .flat_map(|index| [index as f32, -(index as f32)])
            .flat_map(f32::to_le_bytes)
            .collect();
        CapturedAudioFrame {
            frame: AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Stereo,
                sample_rate: 48_000,
                samples_per_channel: u32::try_from(frames).unwrap(),
                data: Arc::from(data),
                pts: Timestamp::new(at, 48_000),
            },
            source: CaptureSourceId::new("engine"),
            capture_pts: Timestamp::new(at, 48_000),
            dropped_since_last: 0,
        }
    }

    fn feed() -> (crossbeam_channel::Sender<CapturedAudioFrame>, TapFeed) {
        let (blocks, frames) = crossbeam_channel::unbounded();
        let tap = AudioTapStream {
            tap: TapId::Destination(DestinationId::from_raw(1)),
            sample_rate: 48_000,
            layout: ChannelLayout::Stereo,
            frames,
        };
        (
            blocks,
            TapFeed::new(tap, BTreeSet::from([InputId::from_raw(2)])),
        )
    }

    fn ns(sample: i64) -> i64 {
        sample * 1_000_000_000 / 48_000
    }

    #[test]
    fn samples_are_read_by_their_capture_time_across_blocks() {
        let (blocks, mut feed) = feed();
        let mut out = [0.0; 8];
        assert_eq!(feed.read(ns(480), &mut out), 0, "nothing yet, no waiting");
        blocks.send(block(480, 480)).unwrap();
        blocks.send(block(960, 480)).unwrap();
        assert_eq!(feed.read(ns(958), &mut out), 4);
        assert_eq!(
            out,
            [958.0, -958.0, 959.0, -959.0, 960.0, -960.0, 961.0, -961.0]
        );
        // The end is not there yet: what is missing stays as it was.
        let mut out = [0.0; 8];
        assert_eq!(feed.read(ns(1438), &mut out), 2);
        assert_eq!(out, [1438.0, -1438.0, 1439.0, -1439.0, 0.0, 0.0, 0.0, 0.0]);
        // Before the first sample held: its place in time is kept.
        let mut out = [0.0; 8];
        assert_eq!(feed.read(ns(478), &mut out), 2);
        assert_eq!(out[4..], [480.0, -480.0, 481.0, -481.0]);
    }

    #[test]
    fn what_is_held_is_bounded_and_a_new_run_starts_after_a_break() {
        let (blocks, mut feed) = feed();
        for index in 0..300 {
            blocks.send(block(index * 480, 480)).unwrap();
        }
        let mut out = [0.0; 2];
        assert_eq!(feed.read(ns(143_999), &mut out), 1);
        assert_eq!(feed.frames(), 96_000, "two seconds");
        assert_eq!(feed.read(ns(1_000), &mut out), 0, "let go");
        blocks.send(block(480_000, 480)).unwrap();
        assert_eq!(feed.read(ns(480_001), &mut out), 1);
        assert_eq!(out, [480_001.0, -480_001.0]);
        assert_eq!(feed.frames(), 480);
        // A block of another layout is left out and counted.
        let mut mono = block(480_480, 480);
        mono.frame.layout = ChannelLayout::Mono;
        blocks.send(mono).unwrap();
        assert_eq!(feed.read(ns(480_480), &mut out), 0);
        assert_eq!(feed.refused_blocks(), 1);
    }
}
