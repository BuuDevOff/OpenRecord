//! Mixer-thread side of a source: aligns device packets on the block
//! timeline, converts them to the mix layout and rate, applies the gain.
//!
//! # Timeline
//!
//! Block `k` covers capture times `[pts_k, pts_k + 10 ms)` on the media
//! clock. A source *anchors* by finding the device frame whose capture
//! time is the block start plus the resampler delay: older frames are
//! skipped, and when the first available frame is later, silence is
//! inserted in front of it. After anchoring, frames are consumed in
//! device order at the nominal rate; a device position jump inserts that
//! many frames of silence (up to 100 ms, beyond that the source
//! re-anchors). Drift correction steers the ratio later (ADR-0020); for
//! now the ratio is nominal.
//!
//! # Running dry
//!
//! When too few frames are buffered for a block, the source outputs
//! silence and re-anchors on the next packet, so late data is placed by
//! its timestamp instead of shifting the timeline. A loopback endpoint
//! that renders nothing delivers no packets at all; that is counted as
//! *idle*, not as an underrun. An anchored capture source that runs dry
//! is an underrun.
//!
//! Everything here runs on the mixer thread: no allocation after
//! construction, no lock, no logging.

use std::sync::Arc;

use openrecord_application::ports::audio::{PacketFlags, StreamFormat, StreamMode};
use openrecord_application::ports::audio_engine::SourceKey;

use crate::config::{samples_to_ns, AudioEngineConfig, BLOCK_FRAMES, MIX_CHANNELS};
use crate::dsp::channel_map::ChannelMap;
use crate::dsp::resample::Resampler;
use crate::metrics::{bump, SourceCounters, StreamEndFlag};
use crate::rt::sink::{ring_pair, Mark, RingReader, RingSink};

/// Gaps longer than this fraction of a second re-anchor the source
/// instead of being filled with silence.
const MAX_GAP_DIVISOR: u64 = 10;

/// What [`SourceRuntime::render`] produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendered {
    /// Device audio.
    Audio,
    /// Silence: not anchored, idle or starved.
    Silence,
}

/// A fixed-capacity queue of marks, so draining the mark ring never
/// allocates.
#[derive(Debug)]
struct MarkQueue {
    slots: Vec<Mark>,
    head: usize,
    len: usize,
    frames: u64,
}

impl MarkQueue {
    fn new(capacity: usize) -> Self {
        Self {
            slots: vec![Mark::default(); capacity.max(1)],
            head: 0,
            len: 0,
            frames: 0,
        }
    }

    fn is_full(&self) -> bool {
        self.len == self.slots.len()
    }

    fn front(&self) -> Option<Mark> {
        (self.len > 0).then(|| self.slots[self.head])
    }

    fn push_back(&mut self, mark: Mark) {
        debug_assert!(!self.is_full());
        let index = (self.head + self.len) % self.slots.len();
        self.slots[index] = mark;
        self.len += 1;
        self.frames += u64::from(mark.frames);
    }

    fn push_front(&mut self, mark: Mark) {
        debug_assert!(!self.is_full());
        self.head = (self.head + self.slots.len() - 1) % self.slots.len();
        self.slots[self.head] = mark;
        self.len += 1;
        self.frames += u64::from(mark.frames);
    }

    fn pop_front(&mut self) -> Option<Mark> {
        let mark = self.front()?;
        self.head = (self.head + 1) % self.slots.len();
        self.len -= 1;
        self.frames -= u64::from(mark.frames);
        Some(mark)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Waiting for data to anchor on.
    Waiting,
    /// Reading in device order.
    Anchored {
        /// Device position of the next frame to read.
        next_position: u64,
        /// Frames of the current mark still in the ring.
        remaining: u32,
        /// Frames of silence to feed before reading the ring.
        zeros: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fill {
    Ready,
    Starved,
    Resync,
}

/// One source on the mixer thread.
pub struct SourceRuntime {
    key: SourceKey,
    mode: StreamMode,
    input_rate: u32,
    in_channels: usize,
    reader: RingReader,
    pending: MarkQueue,
    map: ChannelMap,
    resampler: Resampler,
    /// Planar mix-layout input of the resampler.
    staging: Vec<Vec<f32>>,
    /// Interleaved device samples popped from the ring.
    scratch: Vec<f32>,
    /// Planar output of the last block, after gain.
    output: Vec<Vec<f32>>,
    state: State,
    ever_anchored: bool,
    gain: f32,
    target_gain: f32,
    max_gap_frames: u64,
    max_lead_frames: u64,
    counters: Arc<SourceCounters>,
}

impl std::fmt::Debug for SourceRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceRuntime")
            .field("key", &self.key)
            .field("mode", &self.mode)
            .field("input_rate", &self.input_rate)
            .field("in_channels", &self.in_channels)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl SourceRuntime {
    /// Build the runtime and the sink of one stream, allocating every
    /// buffer now. Called on the control thread.
    pub fn new(
        key: SourceKey,
        mode: StreamMode,
        format: &StreamFormat,
        config: &AudioEngineConfig,
        gain: f32,
        counters: Arc<SourceCounters>,
        end: Arc<StreamEndFlag>,
    ) -> Result<(Self, RingSink), String> {
        let in_channels = usize::from(format.channels);
        if in_channels == 0 || format.sample_rate == 0 {
            return Err(format!(
                "invalid stream format: {} Hz, {} channels",
                format.sample_rate, format.channels
            ));
        }
        let resampler = Resampler::new(
            format.sample_rate,
            MIX_CHANNELS,
            config.resampler,
            config.always_resample,
        )?;
        let rate = format.sample_rate as usize;
        // At least one second, and four device buffers.
        let ring_frames = rate.max(4 * format.buffer_frames as usize);
        let mark_capacity = ring_frames / 32 + 16;
        let (sink, reader) = ring_pair(
            in_channels,
            ring_frames,
            mark_capacity,
            Arc::clone(&counters),
            end,
        );
        let max_input = resampler.input_frames_max();
        let runtime = Self {
            key,
            mode,
            input_rate: format.sample_rate,
            in_channels,
            reader,
            pending: MarkQueue::new(mark_capacity),
            map: ChannelMap::new(in_channels, format.channel_mask, MIX_CHANNELS),
            resampler,
            staging: vec![vec![0.0; max_input]; MIX_CHANNELS],
            scratch: vec![0.0; max_input * in_channels],
            output: vec![vec![0.0; BLOCK_FRAMES]; MIX_CHANNELS],
            state: State::Waiting,
            ever_anchored: false,
            gain,
            target_gain: gain,
            max_gap_frames: u64::from(format.sample_rate) / MAX_GAP_DIVISOR,
            max_lead_frames: u64::from(format.sample_rate),
            counters,
        };
        Ok((runtime, sink))
    }

    /// The source key.
    #[must_use]
    pub fn key(&self) -> SourceKey {
        self.key
    }

    /// Whether the device layout had no standard mapping.
    #[must_use]
    pub fn has_nonstandard_layout(&self) -> bool {
        self.map.is_nonstandard()
    }

    /// Planar output of the last rendered block, after gain.
    #[must_use]
    pub fn output(&self) -> &[Vec<f32>] {
        &self.output
    }

    /// Set the gain reached at the end of the next block (linear ramp
    /// over one block).
    pub fn set_gain(&mut self, gain: f32) {
        self.target_gain = gain;
    }

    /// Forget the position on the timeline; the source re-anchors on its
    /// next block.
    pub fn reset_timeline(&mut self) {
        self.unanchor();
    }

    /// Render the block whose first sample is `block_pts` (48 kHz grid).
    pub fn render(&mut self, block_pts: i64) -> Rendered {
        self.drain_marks();
        if self.state == State::Waiting && !self.anchor(block_pts) {
            self.silence(true);
            return Rendered::Silence;
        }
        let need = self.resampler.input_frames_next();
        match self.fill(need) {
            Fill::Ready => {}
            Fill::Starved => {
                self.unanchor();
                self.silence(true);
                return Rendered::Silence;
            }
            Fill::Resync => {
                bump(&self.counters.resyncs, 1);
                self.unanchor();
                self.silence(false);
                return Rendered::Silence;
            }
        }
        if !self.resampler.process(&self.staging, &mut self.output) {
            bump(&self.counters.resyncs, 1);
            self.unanchor();
            self.silence(false);
            return Rendered::Silence;
        }
        self.apply_gain();
        Rendered::Audio
    }

    fn drain_marks(&mut self) {
        while !self.pending.is_full() {
            match self.reader.marks.pop() {
                Ok(mark) => self.pending.push_back(mark),
                Err(_) => break,
            }
        }
    }

    /// Zero the output; `count` says whether this block is an idle or
    /// underrun block.
    fn silence(&mut self, count: bool) {
        for channel in &mut self.output {
            channel.fill(0.0);
        }
        self.gain = self.target_gain;
        if count {
            match self.mode {
                StreamMode::Loopback => bump(&self.counters.idle_blocks, 1),
                StreamMode::Capture if self.ever_anchored => {
                    bump(&self.counters.underrun_blocks, 1);
                }
                StreamMode::Capture => {}
            }
        }
    }

    /// Discard `frames` frames from the front of the sample ring.
    fn discard(&mut self, frames: u64) {
        let samples = usize::try_from(frames).unwrap_or(usize::MAX) * self.in_channels;
        let available = self.reader.samples.slots();
        if let Ok(chunk) = self.reader.samples.read_chunk(samples.min(available)) {
            chunk.commit_all();
        }
    }

    fn unanchor(&mut self) {
        if let State::Anchored { remaining, .. } = self.state {
            self.discard(u64::from(remaining));
        }
        self.state = State::Waiting;
    }

    /// Place the source on the timeline of block `block_pts`.
    fn anchor(&mut self, block_pts: i64) -> bool {
        // Capture time of the first frame to feed: input frame 0 leaves
        // the resampler `output_delay` frames later.
        let delay = i64::try_from(self.resampler.output_delay()).unwrap_or(0);
        let target_ns = samples_to_ns(block_pts.saturating_add(delay));
        let rate = f64::from(self.input_rate);
        while let Some(mark) = self.pending.front() {
            if mark.flags.contains(PacketFlags::TIMESTAMP_ERROR) {
                self.pending.pop_front();
                self.discard(u64::from(mark.frames));
                bump(&self.counters.skipped_frames, u64::from(mark.frames));
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let offset = (target_ns.saturating_sub(mark.capture_time_ns)) as f64 * rate / 1e9;
            let state = if offset < 0.0 {
                // The data starts after the target: lead with silence.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let lead = (-offset).round() as u64;
                if lead > self.max_lead_frames {
                    return false;
                }
                State::Anchored {
                    next_position: mark.device_position,
                    remaining: 0,
                    zeros: lead,
                }
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let skip = offset.round() as u64;
                self.pending.pop_front();
                if skip >= u64::from(mark.frames) {
                    // Entirely before the target: too old.
                    self.discard(u64::from(mark.frames));
                    bump(&self.counters.skipped_frames, u64::from(mark.frames));
                    continue;
                }
                self.discard(skip);
                bump(&self.counters.skipped_frames, skip);
                State::Anchored {
                    next_position: mark.device_position + skip,
                    // `skip < frames`, so this fits in u32.
                    remaining: mark.frames - u32::try_from(skip).unwrap_or(mark.frames),
                    zeros: 0,
                }
            };
            self.state = state;
            self.resampler.reset();
            if self.ever_anchored {
                match self.mode {
                    StreamMode::Loopback => bump(&self.counters.idle_resumes, 1),
                    StreamMode::Capture => bump(&self.counters.resyncs, 1),
                }
            }
            self.ever_anchored = true;
            return true;
        }
        false
    }

    /// Put exactly `need` input frames in `staging`.
    fn fill(&mut self, need: usize) -> Fill {
        let State::Anchored {
            mut next_position,
            mut remaining,
            mut zeros,
        } = self.state
        else {
            return Fill::Starved;
        };
        // Gaps can only add frames, so this is a lower bound.
        let available = zeros + u64::from(remaining) + self.pending.frames;
        if available < need as u64 {
            return Fill::Starved;
        }
        let mut filled = 0;
        let outcome = loop {
            if filled == need {
                break Fill::Ready;
            }
            if zeros > 0 {
                let count = usize::try_from(zeros)
                    .unwrap_or(usize::MAX)
                    .min(need - filled);
                for channel in &mut self.staging {
                    channel[filled..filled + count].fill(0.0);
                }
                filled += count;
                zeros -= count as u64;
                continue;
            }
            if remaining == 0 {
                let Some(mark) = self.pending.pop_front() else {
                    break Fill::Starved;
                };
                if mark.device_position > next_position {
                    let gap = mark.device_position - next_position;
                    if gap > self.max_gap_frames {
                        self.pending.push_front(mark);
                        break Fill::Resync;
                    }
                    bump(&self.counters.gap_frames, gap);
                    zeros += gap;
                    next_position = mark.device_position;
                } else if mark.device_position < next_position {
                    self.pending.push_front(mark);
                    break Fill::Resync;
                }
                remaining = mark.frames;
                continue;
            }
            let take = (remaining as usize).min(need - filled);
            let samples = take * self.in_channels;
            let Ok(chunk) = self.reader.samples.read_chunk(samples) else {
                break Fill::Resync;
            };
            let (first, second) = chunk.as_slices();
            self.scratch[..first.len()].copy_from_slice(first);
            self.scratch[first.len()..samples].copy_from_slice(second);
            chunk.commit_all();
            self.map
                .apply(&self.scratch, take, &mut self.staging, filled);
            filled += take;
            // `take <= remaining`, a u32.
            remaining -= u32::try_from(take).unwrap_or(remaining);
            next_position += take as u64;
        };
        self.state = State::Anchored {
            next_position,
            remaining,
            zeros,
        };
        outcome
    }

    fn apply_gain(&mut self) {
        let start = self.gain;
        let end = self.target_gain;
        if (start - end).abs() <= f32::EPSILON {
            if (start - 1.0).abs() > f32::EPSILON {
                for channel in &mut self.output {
                    for sample in channel.iter_mut() {
                        *sample *= start;
                    }
                }
            }
        } else {
            #[allow(clippy::cast_precision_loss)]
            let step = (end - start) / BLOCK_FRAMES as f32;
            for channel in &mut self.output {
                for (i, sample) in channel.iter_mut().enumerate() {
                    #[allow(clippy::cast_precision_loss)]
                    let gain = start + step * (i + 1) as f32;
                    *sample *= gain;
                }
            }
        }
        self.gain = end;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_application::ports::audio::{
        AudioInputSink, InputPacket, SampleEncoding, StreamFormat,
    };

    use super::*;
    use crate::config::{ns_to_samples_floor, SAMPLE_RATE};
    use crate::metrics::read;

    fn format(rate: u32, channels: u16) -> StreamFormat {
        StreamFormat {
            sample_rate: rate,
            channels,
            channel_mask: 0,
            encoding: SampleEncoding::Float32,
            buffer_frames: rate / 50,
            device_period: Duration::from_millis(10),
        }
    }

    struct Rig {
        runtime: SourceRuntime,
        sink: RingSink,
        counters: Arc<SourceCounters>,
    }

    fn rig(mode: StreamMode, rate: u32) -> Rig {
        let counters = Arc::new(SourceCounters::default());
        let (runtime, sink) = SourceRuntime::new(
            SourceKey(1),
            mode,
            &format(rate, 1),
            &AudioEngineConfig::default(),
            1.0,
            Arc::clone(&counters),
            Arc::default(),
        )
        .unwrap();
        Rig {
            runtime,
            sink,
            counters,
        }
    }

    /// Push `frames` mono frames whose value is their device position.
    fn push(rig: &mut Rig, position: u64, frames: u32, time_ns: i64, flags: PacketFlags) {
        #[allow(clippy::cast_precision_loss)]
        let samples: Vec<f32> = (0..u64::from(frames))
            .map(|i| (position + i) as f32)
            .collect();
        rig.sink.on_packet(InputPacket {
            samples: &samples,
            channels: 1,
            frames,
            device_position: position,
            capture_time_ns: time_ns,
            flags,
        });
    }

    fn ns(frames: u64) -> i64 {
        i64::try_from(frames * 1_000_000_000 / u64::from(SAMPLE_RATE)).unwrap()
    }

    #[test]
    fn anchors_on_the_block_start_and_reads_in_device_order() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        // Packet of 960 frames whose position 1000 was captured at 1 s.
        push(&mut rig, 1000, 960, 1_000_000_000, PacketFlags::NONE);
        // Block starting 100 frames after the packet start.
        let block = ns_to_samples_floor(1_000_000_000) + 100;
        assert_eq!(rig.runtime.render(block), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 1100.0);
        assert_eq!(rig.runtime.output()[1][0], 1100.0);
        assert_eq!(rig.runtime.output()[0][479], 1579.0);
        assert_eq!(read(&rig.counters.skipped_frames), 100);
        // The next block continues exactly where this one stopped.
        push(
            &mut rig,
            1960,
            480,
            1_000_000_000 + ns(960),
            PacketFlags::NONE,
        );
        assert_eq!(rig.runtime.render(block + 480), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 1580.0);
    }

    #[test]
    fn late_data_is_preceded_by_silence() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        // Data starts 120 frames after the block start.
        let block = ns_to_samples_floor(2_000_000_000);
        push(&mut rig, 0, 960, 2_000_000_000 + ns(120), PacketFlags::NONE);
        assert_eq!(rig.runtime.render(block), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][119], 0.0);
        assert_eq!(rig.runtime.output()[0][120], 0.0);
        assert_eq!(rig.runtime.output()[0][121], 1.0);
        assert_eq!(rig.runtime.output()[0][479], 359.0);
    }

    #[test]
    fn position_jumps_are_filled_and_large_ones_resync() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        let block = ns_to_samples_floor(1_000_000_000);
        push(&mut rig, 0, 400, 1_000_000_000, PacketFlags::NONE);
        // 50 frames lost, flagged as a discontinuity.
        push(
            &mut rig,
            450,
            400,
            1_000_000_000 + ns(450),
            PacketFlags::DISCONTINUITY,
        );
        assert_eq!(rig.runtime.render(block), Rendered::Audio);
        let out = &rig.runtime.output()[0];
        assert_eq!(out[399], 399.0);
        assert!(out[400..450].iter().all(|s| *s == 0.0));
        assert_eq!(out[450], 450.0);
        assert_eq!(read(&rig.counters.gap_frames), 50);
        assert_eq!(read(&rig.counters.discontinuities), 1);

        // A jump of one second cannot be filled: the source re-anchors.
        push(
            &mut rig,
            48_850,
            960,
            1_000_000_000 + ns(48_850),
            PacketFlags::NONE,
        );
        assert_eq!(rig.runtime.render(block + 480), Rendered::Silence);
        assert_eq!(read(&rig.counters.resyncs), 1);
    }

    #[test]
    fn idle_loopback_is_not_an_underrun_and_resumes_by_timestamp() {
        let mut rig = rig(StreamMode::Loopback, 48_000);
        let block = ns_to_samples_floor(1_000_000_000);
        assert_eq!(rig.runtime.render(block), Rendered::Silence);
        push(&mut rig, 0, 480, 1_000_000_000 + ns(480), PacketFlags::NONE);
        assert_eq!(rig.runtime.render(block + 480), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 0.0);
        assert_eq!(rig.runtime.output()[0][1], 1.0);
        // Nothing renders for a while.
        for k in 2..10 {
            assert_eq!(rig.runtime.render(block + 480 * k), Rendered::Silence);
        }
        // Rendering resumes; the source re-anchors on the new timestamps.
        let resume = 1_000_000_000 + ns(480 * 10);
        push(&mut rig, 5000, 960, resume, PacketFlags::NONE);
        assert_eq!(rig.runtime.render(block + 4800), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 5000.0);
        assert_eq!(read(&rig.counters.idle_blocks), 9);
        assert_eq!(read(&rig.counters.idle_resumes), 1);
        assert_eq!(read(&rig.counters.underrun_blocks), 0);
    }

    #[test]
    fn a_stalled_capture_source_counts_underruns() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        let block = ns_to_samples_floor(1_000_000_000);
        // Startup without data is not an underrun.
        assert_eq!(rig.runtime.render(block), Rendered::Silence);
        push(&mut rig, 0, 480, 1_000_000_000 + ns(480), PacketFlags::NONE);
        assert_eq!(rig.runtime.render(block + 480), Rendered::Audio);
        assert_eq!(rig.runtime.render(block + 960), Rendered::Silence);
        assert_eq!(rig.runtime.render(block + 1440), Rendered::Silence);
        assert_eq!(read(&rig.counters.underrun_blocks), 2);
        assert_eq!(read(&rig.counters.idle_blocks), 0);
    }

    #[test]
    fn timestamp_errors_are_not_used_to_anchor() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        let block = ns_to_samples_floor(1_000_000_000);
        push(&mut rig, 0, 480, 0, PacketFlags::TIMESTAMP_ERROR);
        push(&mut rig, 480, 960, 1_000_000_000, PacketFlags::NONE);
        assert_eq!(rig.runtime.render(block), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 480.0);
    }

    #[test]
    fn gain_changes_ramp_over_one_block() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        let block = ns_to_samples_floor(1_000_000_000);
        let ones = vec![1.0; 960];
        rig.sink.on_packet(InputPacket {
            samples: &ones,
            channels: 1,
            frames: 960,
            device_position: 0,
            capture_time_ns: 1_000_000_000,
            flags: PacketFlags::NONE,
        });
        rig.runtime.set_gain(0.0);
        assert_eq!(rig.runtime.render(block), Rendered::Audio);
        let out = &rig.runtime.output()[0];
        assert!(out[0] < 1.0 && out[0] > 0.99);
        assert!((out[239] - 0.5).abs() < 0.01);
        assert_eq!(out[479], 0.0);
        assert_eq!(rig.runtime.render(block + 480), Rendered::Audio);
        assert!(rig.runtime.output()[0].iter().all(|s| *s == 0.0));
    }

    #[test]
    fn resampled_sources_anchor_and_stream() {
        let mut rig = rig(StreamMode::Capture, 44_100);
        let block = ns_to_samples_floor(1_000_000_000);
        // 0.2 s of a constant at 44.1 kHz, 10 ms packets.
        for p in 0..20_u64 {
            let samples = vec![0.25_f32; 441];
            rig.sink.on_packet(InputPacket {
                samples: &samples,
                channels: 1,
                frames: 441,
                device_position: p * 441,
                capture_time_ns: 1_000_000_000 + i64::try_from(p).unwrap() * 10_000_000,
                flags: PacketFlags::NONE,
            });
        }
        for k in 0..10 {
            assert_eq!(rig.runtime.render(block + 480 * k), Rendered::Audio);
        }
        // Past the filter start-up, the constant comes through at level.
        let out = &rig.runtime.output()[0];
        assert!(
            out.iter().all(|s| (s - 0.25).abs() < 1e-3),
            "{:?}",
            &out[..4]
        );
        assert_eq!(read(&rig.counters.resyncs), 0);
    }
}
