//! Mixer-thread side of a source: aligns device packets on the block
//! timeline, keeps them on the media clock, converts them to the mix
//! layout and rate, applies the gain.
//!
//! # Timeline
//!
//! Block `k` covers capture times `[pts_k, pts_k + 10 ms)` on the media
//! clock. A source *anchors* by finding the device frame captured at the
//! block start, and placing it so the resampler outputs it as the
//! block's first sample: older frames are skipped, and when the first
//! available frame is later, silence is inserted in front of it. After
//! anchoring, frames are consumed in device order; a device position
//! jump inserts that many frames of silence (up to 100 ms, beyond that
//! the source re-anchors).
//!
//! # Drift correction (ADR-0020)
//!
//! Every packet mark feeds a [`DriftEstimator`], which fits the device's
//! real rate and timeline on the media clock. Before each block the
//! source compares the device position the estimator says was captured
//! at the block's pts with the position the resampler will actually
//! output there, and a [`PhaseController`] steers the read rate to close
//! the gap. Errors beyond 20 ms are not steered: the source re-anchors at
//! once (a hard resync). Until the estimator has a fit, the reference is
//! extrapolated from the anchor at the prior rate; when the fit goes away
//! (its window restarted), from the last reference, so it never jumps.
//!
//! # Sync offset (ADR-0155)
//!
//! A source may be mixed later than it was captured: with an offset `D`,
//! the block at `pts` is anchored and steered on the device position
//! captured at `pts - D` instead of `pts`. Nothing else changes, so drift
//! correction holds the delayed source on the media clock as it holds any
//! other. The ring is sized for the longest offset when the stream opens,
//! so a change never allocates; it realigns the source at the next block
//! (older audio skipped, or silence in front of it), without counting a
//! resync.
//!
//! # Running dry
//!
//! When too few frames are buffered for a block, the source outputs
//! silence and re-anchors on the next packet, so late data is placed by
//! its timestamp instead of shifting the timeline. A loopback endpoint
//! that renders nothing delivers no packets at all; that is counted as
//! *idle*, not as an underrun. An anchored capture source that runs dry
//! is an underrun, and its re-anchor a resync.
//!
//! Everything here runs on the mixer thread: no allocation after
//! construction, no lock, no logging.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{PacketFlags, StreamFormat, StreamMode};
use openrecord_application::ports::audio_engine::{MixPlan, SourceKey};

use crate::config::{samples_to_ns, AudioEngineConfig, BLOCK_FRAMES, MIX_CHANNELS, SAMPLE_RATE};
use crate::dsp::channel_map::ChannelMap;
use crate::dsp::resample::Resampler;
use crate::metrics::{bump, store_f64, SourceCounters, StreamEndFlag};
use crate::rt::sink::{ring_pair, Mark, RingReader, RingSink};
use crate::sync::controller::{ControllerConfig, PhaseController, Steer};
use crate::sync::estimator::DriftEstimator;

/// Gaps longer than this fraction of a second re-anchor the source
/// instead of being filled with silence.
const MAX_GAP_DIVISOR: u64 = 10;

/// Duration of one block, in seconds.
#[allow(clippy::cast_precision_loss)]
const BLOCK_SECONDS: f64 = BLOCK_FRAMES as f64 / SAMPLE_RATE as f64;

/// Device frames in [`MixPlan::MAX_SYNC_OFFSET`] at `rate`, rounded up.
fn offset_frames(rate: u32) -> usize {
    let nanos = MixPlan::MAX_SYNC_OFFSET.as_nanos() * u128::from(rate);
    usize::try_from(nanos.div_ceil(1_000_000_000)).unwrap_or(usize::MAX)
}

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

/// Why the source left the timeline, which decides what its next anchor
/// counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resume {
    /// The stream's first anchor: nothing to count.
    Start,
    /// It ran dry: an idle resume (loopback) or a resync (capture).
    Starved,
    /// A resync already counted when it left.
    Counted,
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
    /// Planar input of the resampler: the mix layout, or one channel for a
    /// mono device, whose two mix channels are the same samples.
    staging: Vec<Vec<f32>>,
    /// Interleaved device samples popped from the ring.
    scratch: Vec<f32>,
    /// Planar output of the last block, after gain.
    output: Vec<Vec<f32>>,
    state: State,
    resume: Resume,
    ever_anchored: bool,
    gain: f32,
    target_gain: f32,
    max_gap_frames: u64,
    max_lead_frames: u64,
    /// How much later than its capture time the source is mixed, in
    /// nanoseconds (ADR-0155).
    sync_offset_ns: i64,
    /// Whether the read rate is steered onto the media clock.
    correcting: bool,
    estimator: DriftEstimator,
    controller: PhaseController,
    /// Device position the last steered (or anchored) block showed at
    /// its start, and that block's media time.
    reference: (f64, i64),
    /// Estimator counters already added to the source counters.
    published_outliers: u64,
    published_restarts: u64,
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
            .field("correcting", &self.correcting)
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
        let width = if in_channels == 1 { 1 } else { MIX_CHANNELS };
        let resampler = Resampler::new(
            format.sample_rate,
            width,
            config.resampler,
            config.always_resample || config.drift_correction,
        )?;
        let correcting = config.drift_correction && !resampler.is_passthrough();
        let rate = format.sample_rate as usize;
        // At least one second, and four device buffers, plus the longest
        // sync offset, which the ring holds back on top.
        let held = offset_frames(format.sample_rate);
        let ring_frames = rate.max(4 * format.buffer_frames as usize) + held;
        let mark_capacity = ring_frames / 32 + 16;
        let (sink, reader) = ring_pair(
            in_channels,
            ring_frames,
            mark_capacity,
            Arc::clone(&counters),
            end,
        );
        let max_input = resampler.input_frames_max();
        let sync = &counters.sync;
        sync.corrected.store(correcting, Ordering::Relaxed);
        sync.drift_known.store(false, Ordering::Relaxed);
        sync.residual_known.store(false, Ordering::Relaxed);
        store_f64(&sync.correction_ppm, 0.0);
        sync.phase_error_ns.store(0, Ordering::Relaxed);
        sync.desktop_steered.store(false, Ordering::Relaxed);
        let runtime = Self {
            key,
            mode,
            input_rate: format.sample_rate,
            in_channels,
            reader,
            pending: MarkQueue::new(mark_capacity),
            map: ChannelMap::new(in_channels, format.channel_mask, MIX_CHANNELS),
            resampler,
            staging: vec![vec![0.0; max_input]; width],
            scratch: vec![0.0; max_input * in_channels],
            output: vec![vec![0.0; BLOCK_FRAMES]; MIX_CHANNELS],
            state: State::Waiting,
            resume: Resume::Start,
            ever_anchored: false,
            gain,
            target_gain: gain,
            max_gap_frames: u64::from(format.sample_rate) / MAX_GAP_DIVISOR,
            max_lead_frames: u64::from(format.sample_rate)
                + u64::try_from(held).unwrap_or(u64::MAX),
            sync_offset_ns: 0,
            correcting,
            estimator: DriftEstimator::new(format.sample_rate),
            controller: PhaseController::new(ControllerConfig::default()),
            reference: (0.0, 0),
            published_outliers: 0,
            published_restarts: 0,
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

    /// Whether the read rate is steered onto the media clock.
    #[must_use]
    pub fn is_drift_corrected(&self) -> bool {
        self.correcting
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

    /// Mix the source `offset` later than it was captured (ADR-0155),
    /// clamped to [`MixPlan::MAX_SYNC_OFFSET`]. A change realigns the
    /// source on its next block: no resync is counted, and the
    /// controller does not slew towards the new position.
    pub fn set_sync_offset(&mut self, offset: Duration) {
        let offset = offset.min(MixPlan::MAX_SYNC_OFFSET);
        // At most one second: fits in i64.
        let offset_ns = i64::try_from(offset.as_nanos()).unwrap_or(0);
        if offset_ns != self.sync_offset_ns {
            self.sync_offset_ns = offset_ns;
            if self.state != State::Waiting {
                self.unanchor(Resume::Counted);
            }
        }
    }

    /// The sync offset, in nanoseconds.
    #[must_use]
    pub fn sync_offset_ns(&self) -> i64 {
        self.sync_offset_ns
    }

    /// Forget the position on the timeline, after the mixer jumped ahead;
    /// counted as a resync. The source re-anchors on its next block.
    pub fn reset_timeline(&mut self) {
        if self.state != State::Waiting {
            bump(&self.counters.resyncs, 1);
            self.unanchor(Resume::Counted);
        }
    }

    /// Render the block whose first sample is `block_pts` (48 kHz grid).
    pub fn render(&mut self, block_pts: i64) -> Rendered {
        self.drain_marks();
        // The capture time this block shows (ADR-0155).
        let block_ns = samples_to_ns(block_pts) - self.sync_offset_ns;
        if self.state == State::Waiting {
            if !self.anchor(block_ns) {
                self.silence(true);
                return Rendered::Silence;
            }
        } else if self.correcting && self.steer(block_ns) == Steer::Resync {
            bump(&self.counters.resyncs, 1);
            self.unanchor(Resume::Counted);
            if !self.anchor(block_ns) {
                self.silence(false);
                return Rendered::Silence;
            }
        }
        let need = self.resampler.input_frames_next();
        match self.fill(need) {
            Fill::Ready => {}
            Fill::Starved => {
                self.unanchor(Resume::Starved);
                self.silence(true);
                return Rendered::Silence;
            }
            Fill::Resync => {
                bump(&self.counters.resyncs, 1);
                self.unanchor(Resume::Counted);
                self.silence(false);
                return Rendered::Silence;
            }
        }
        if !self.resampler.process(&self.staging, &mut self.output) {
            bump(&self.counters.resyncs, 1);
            self.unanchor(Resume::Counted);
            self.silence(false);
            return Rendered::Silence;
        }
        if self.staging.len() == 1 {
            if let Some((first, others)) = self.output.split_first_mut() {
                for other in others {
                    other.copy_from_slice(first);
                }
            }
        }
        self.apply_gain();
        Rendered::Audio
    }

    fn drain_marks(&mut self) {
        while !self.pending.is_full() {
            match self.reader.marks.pop() {
                Ok(mark) => {
                    self.estimator
                        .observe(mark.device_position, mark.capture_time_ns, mark.flags);
                    self.pending.push_back(mark);
                }
                Err(_) => break,
            }
        }
        self.publish_estimate();
    }

    fn publish_estimate(&mut self) {
        let sync = &self.counters.sync;
        if let Some(ppm) = self.estimator.drift_ppm() {
            store_f64(&sync.drift_ppm, ppm);
            sync.drift_known.store(true, Ordering::Relaxed);
        }
        if let Some(residual) = self.estimator.residual_rms_ns() {
            store_f64(&sync.fit_residual_ns, residual);
            sync.residual_known.store(true, Ordering::Relaxed);
        }
        let outliers = self.estimator.outliers();
        bump(&sync.timing_outliers, outliers - self.published_outliers);
        self.published_outliers = outliers;
        let restarts = self.estimator.restarts();
        bump(&sync.estimator_restarts, restarts - self.published_restarts);
        self.published_restarts = restarts;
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

    fn unanchor(&mut self, resume: Resume) {
        if let State::Anchored { remaining, .. } = self.state {
            self.discard(u64::from(remaining));
        }
        self.state = State::Waiting;
        self.resume = resume;
        self.counters
            .sync
            .desktop_steered
            .store(false, Ordering::Relaxed);
    }

    /// Device position captured at `time_ns` according to the
    /// estimator's fit, unless there is none or its newest marks disagree
    /// with it (the device timeline may have moved).
    fn fitted_at(&self, time_ns: i64) -> Option<f64> {
        if self.estimator.in_outlier_streak() {
            return None;
        }
        self.estimator.position_at(time_ns)
    }

    /// Device position the block at `time_ns` must show: the fit, or the
    /// last reference extrapolated at `rate`.
    fn reference_at(&self, time_ns: i64, rate: f64) -> f64 {
        self.fitted_at(time_ns).unwrap_or_else(|| {
            let (position, at) = self.reference;
            #[allow(clippy::cast_precision_loss)]
            let elapsed = time_ns.saturating_sub(at) as f64;
            position + elapsed * rate / 1e9
        })
    }

    /// Steer the read rate for the block at `block_ns`.
    fn steer(&mut self, block_ns: i64) -> Steer {
        let State::Anchored {
            next_position,
            zeros,
            ..
        } = self.state
        else {
            return Steer::Resync;
        };
        let rate = self.estimator.rate();
        let reference = self.reference_at(block_ns, rate);
        self.reference = (reference, block_ns);
        #[allow(clippy::cast_precision_loss)]
        let next_input = next_position as f64 - zeros as f64;
        let shown = next_input - self.resampler.lead_frames();
        let error = (reference - shown) / rate;
        #[allow(clippy::cast_possible_truncation)]
        let nanos = (error * 1e9).round() as i64;
        self.counters
            .sync
            .phase_error_ns
            .store(nanos, Ordering::Relaxed);
        self.counters
            .sync
            .desktop_steered
            .store(self.mode == StreamMode::Loopback, Ordering::Relaxed);
        let nominal = f64::from(self.input_rate);
        let steer = self.controller.update(error, rate / nominal, BLOCK_SECONDS);
        if let Steer::Rate { ratio, clamped } = steer {
            let _ = self.resampler.set_read_rate(ratio, true);
            store_f64(&self.counters.sync.correction_ppm, (ratio - 1.0) * 1e6);
            if clamped {
                bump(&self.counters.sync.clamped_blocks, 1);
            }
        }
        steer
    }

    /// Place the source on the timeline of the block at `block_ns`.
    fn anchor(&mut self, block_ns: i64) -> bool {
        // Read at the estimated rate from the first block on.
        self.resampler.reset();
        let rate = self.estimator.rate();
        let nominal = f64::from(self.input_rate);
        if self.correcting {
            let _ = self.resampler.set_read_rate(rate / nominal, false);
        }
        let lead = self.resampler.lead_frames();
        // The fit, or else the marks' own timestamps.
        let fitted = self.fitted_at(block_ns);
        while let Some(mark) = self.pending.front() {
            if mark.flags.contains(PacketFlags::TIMESTAMP_ERROR) {
                self.pending.pop_front();
                self.discard(u64::from(mark.frames));
                bump(&self.counters.skipped_frames, u64::from(mark.frames));
                continue;
            }
            #[allow(clippy::cast_precision_loss)]
            let start = mark.device_position as f64;
            // Device position the block's first output sample must show.
            let shown = fitted.unwrap_or_else(|| {
                #[allow(clippy::cast_precision_loss)]
                let elapsed = block_ns.saturating_sub(mark.capture_time_ns) as f64;
                start + elapsed * rate / 1e9
            });
            // Frames from the mark's first frame to the next frame to feed.
            let offset = shown + lead - start;
            let state = if offset < 0.0 {
                // The data starts after the target: lead with silence.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let zeros = (-offset).round() as u64;
                if zeros > self.max_lead_frames {
                    return false;
                }
                State::Anchored {
                    next_position: mark.device_position,
                    remaining: 0,
                    zeros,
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
            self.reference = (shown, block_ns);
            self.controller.reset();
            if self.ever_anchored && self.resume == Resume::Starved {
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

    /// Without drift correction, so 48 kHz passes through and sample
    /// values can be checked exactly.
    fn rig(mode: StreamMode, rate: u32) -> Rig {
        let config = AudioEngineConfig {
            drift_correction: false,
            ..AudioEngineConfig::default()
        };
        rig_with(mode, rate, &config)
    }

    fn rig_with(mode: StreamMode, rate: u32, config: &AudioEngineConfig) -> Rig {
        let counters = Arc::new(SourceCounters::default());
        let (runtime, sink) = SourceRuntime::new(
            SourceKey(1),
            mode,
            &format(rate, 1),
            config,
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

    /// Blocks of a device with `channels` channels that all carry `sound`,
    /// as bits; with `drift_correction`, resampled while the read rate is
    /// steered.
    fn source_bits(
        rate: u32,
        channels: u16,
        drift_correction: bool,
        sound: &[f32],
    ) -> Vec<[Vec<u32>; 2]> {
        let (mut runtime, mut sink) = SourceRuntime::new(
            SourceKey(1),
            StreamMode::Capture,
            &format(rate, channels),
            &AudioEngineConfig {
                drift_correction,
                ..AudioEngineConfig::default()
            },
            0.7,
            Arc::default(),
            Arc::default(),
        )
        .unwrap();
        let packet = rate / 100;
        let mut blocks = Vec::new();
        for (index, samples) in (0_u32..).zip(sound.chunks_exact(packet as usize)) {
            let interleaved: Vec<f32> = samples
                .iter()
                .flat_map(|sample| vec![*sample; usize::from(channels)])
                .collect();
            sink.on_packet(InputPacket {
                samples: &interleaved,
                channels,
                frames: packet,
                device_position: u64::from(index * packet),
                // A device 200 ppm fast, so the controller steers.
                capture_time_ns: 1_000_000_000 + i64::from(index) * 9_998_000,
                flags: PacketFlags::NONE,
            });
            let block = ns_to_samples_floor(1_000_000_000) + i64::from(index) * 480 - 4_800;
            if index >= 10 {
                runtime.set_gain(if index % 7 == 0 { 0.5 } else { 0.9 });
                assert_eq!(runtime.render(block), Rendered::Audio, "block {index}");
            }
            let bits = |channel: usize| {
                let output: &Vec<f32> = &runtime.output()[channel];
                output.iter().map(|sample| sample.to_bits()).collect()
            };
            blocks.push([bits(0), bits(1)]);
        }
        blocks
    }

    #[test]
    fn a_mono_device_gives_the_bits_of_a_stereo_one_with_twice_its_sound() {
        for (rate, drift_correction) in [
            (48_000, true),
            (48_000, false),
            (44_100, true),
            (16_000, true),
        ] {
            let mut state = 0x1234_5678_u32;
            let sound: Vec<f32> = (0..rate * 2)
                .map(|index| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    #[allow(clippy::cast_precision_loss)]
                    let noise = (state >> 8) as f32 / (1_u32 << 24) as f32 - 0.5;
                    // A stretch of zeros of both signs in the middle.
                    match index {
                        20_000..24_000 => -0.0,
                        24_000..28_000 => 0.0,
                        _ => noise,
                    }
                })
                .collect();
            let mono = source_bits(rate, 1, drift_correction, &sound);
            assert_eq!(
                mono,
                source_bits(rate, 2, drift_correction, &sound),
                "{rate} Hz"
            );
            assert!(mono.iter().all(|[left, right]| left == right));
            assert!(mono[50][0].iter().any(|bits| *bits != 0));
        }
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
        // The next block re-anchors on the new data without counting the
        // same resync twice.
        assert_eq!(rig.runtime.render(block + 48_850), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 48_850.0);
        assert_eq!(read(&rig.counters.resyncs), 1);
        assert_eq!(read(&rig.counters.idle_resumes), 0);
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

    /// A 48 kHz mono device `ppm` fast whose first frame is captured at
    /// 1 s, delivering 10 ms packets 20 ms before each block is due.
    struct Drifting {
        ppm: f64,
        position: u64,
        time_shift_ns: i64,
    }

    impl Drifting {
        fn time(&self, position: u64) -> i64 {
            #[allow(clippy::cast_precision_loss)]
            let seconds = position as f64 / (48_000.0 * (1.0 + self.ppm * 1e-6));
            #[allow(clippy::cast_possible_truncation)]
            let ns = (seconds * 1e9).round() as i64;
            1_000_000_000 + ns + self.time_shift_ns
        }

        /// Deliver every packet complete by `until_ns`.
        fn deliver(&mut self, rig: &mut Rig, until_ns: i64) {
            while self.time(self.position + 480) <= until_ns {
                push(
                    rig,
                    self.position,
                    480,
                    self.time(self.position),
                    PacketFlags::NONE,
                );
                self.position += 480;
            }
        }
    }

    /// Render `blocks` blocks from `first`, delivering packets as a
    /// device would with 30 ms of latency.
    fn run_blocks(rig: &mut Rig, device: &mut Drifting, first: i64, blocks: i64) {
        for k in 0..blocks {
            let block = first + 480 * k;
            device.deliver(rig, samples_to_ns(block + 480) + 20_000_000);
            rig.runtime.render(block);
        }
    }

    #[test]
    fn a_drifting_device_is_steered_onto_the_media_clock() {
        let mut rig = rig_with(StreamMode::Capture, 48_000, &AudioEngineConfig::default());
        assert!(rig.runtime.is_drift_corrected());
        let mut device = Drifting {
            ppm: 500.0,
            position: 0,
            time_shift_ns: 0,
        };
        let first = ns_to_samples_floor(1_000_000_000);
        run_blocks(&mut rig, &mut device, first, 3000);
        let sync = rig.counters.sync.snapshot();
        assert!(sync.corrected);
        let ppm = sync.drift_ppm.unwrap();
        assert!((ppm - 500.0).abs() < 0.5, "{sync:?}");
        assert!((sync.correction_ppm - 500.0).abs() < 2.0, "{sync:?}");
        assert!(sync.phase_error_us.abs() < 5.0, "{sync:?}");
        assert_eq!(sync.desktop_lag_us, None, "a microphone's delay is its own");
        assert_eq!(read(&rig.counters.resyncs), 0);
        assert_eq!(read(&rig.counters.underrun_blocks), 0);
        assert_eq!(sync.clamped_blocks, 0);
    }

    #[test]
    fn the_computers_sound_says_its_lag_while_it_plays() {
        let mut rig = rig_with(StreamMode::Loopback, 48_000, &AudioEngineConfig::default());
        let lag = |rig: &Rig| rig.counters.sync.snapshot().desktop_lag_us;
        assert_eq!(lag(&rig), None);
        let mut device = Drifting {
            ppm: 500.0,
            position: 0,
            time_shift_ns: 0,
        };
        let first = ns_to_samples_floor(1_000_000_000);
        run_blocks(&mut rig, &mut device, first, 3000);
        assert!(lag(&rig).unwrap().abs() < 5.0, "{:?}", lag(&rig));
        // Nothing plays any more: nothing to compare the picture with.
        for k in 3000..3010 {
            rig.runtime.render(first + 480 * k);
        }
        assert_eq!(lag(&rig), None);
    }

    #[test]
    fn a_moved_device_timeline_is_realigned_by_one_resync() {
        let mut rig = rig_with(StreamMode::Capture, 48_000, &AudioEngineConfig::default());
        let mut device = Drifting {
            ppm: -200.0,
            position: 0,
            time_shift_ns: 0,
        };
        let first = ns_to_samples_floor(1_000_000_000);
        run_blocks(&mut rig, &mut device, first, 1000);
        // From now on the device stamps its frames 50 ms later, with no
        // frame lost: its timeline moved.
        device.time_shift_ns = 50_000_000;
        run_blocks(&mut rig, &mut device, first + 480 * 1000, 1000);
        let sync = rig.counters.sync.snapshot();
        assert_eq!(read(&rig.counters.resyncs), 1, "{sync:?}");
        assert_eq!(sync.estimator_restarts, 1, "{sync:?}");
        assert!(sync.phase_error_us.abs() < 20.0, "{sync:?}");
        let ppm = sync.drift_ppm.unwrap();
        assert!((ppm + 200.0).abs() < 1.0, "{sync:?}");
    }

    #[test]
    fn without_drift_correction_48_khz_is_read_at_the_nominal_rate() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        assert!(!rig.runtime.is_drift_corrected());
        let mut device = Drifting {
            ppm: 500.0,
            position: 0,
            time_shift_ns: 0,
        };
        let first = ns_to_samples_floor(1_000_000_000);
        run_blocks(&mut rig, &mut device, first, 1000);
        let sync = rig.counters.sync.snapshot();
        assert!(!sync.corrected);
        // Still measured, never applied.
        assert!((sync.drift_ppm.unwrap() - 500.0).abs() < 0.5);
        assert_eq!(sync.correction_ppm, 0.0);
    }

    /// Push 10 ms packets of mono frames valued at their position, the
    /// frame at position `p` captured at `1 s + p / 48 kHz`, from `from`
    /// to `to` (exclusive).
    fn push_timeline(rig: &mut Rig, from: u64, to: u64) {
        let mut position = from;
        while position < to {
            push(
                rig,
                position,
                480,
                1_000_000_000 + ns(position),
                PacketFlags::NONE,
            );
            position += 480;
        }
    }

    #[test]
    fn a_sync_offset_shows_the_frame_captured_that_much_earlier() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        // 3 ms: exactly 144 samples at 48 kHz.
        rig.runtime.set_sync_offset(Duration::from_millis(3));
        assert_eq!(rig.runtime.sync_offset_ns(), 3_000_000);
        push_timeline(&mut rig, 0, 4_800);
        let first = ns_to_samples_floor(1_000_000_000);
        // The block 1000 samples after the device's first frame shows the
        // frame captured 144 samples before that block.
        assert_eq!(rig.runtime.render(first + 1_000), Rendered::Audio);
        let out = &rig.runtime.output()[0];
        assert_eq!(out[0], 856.0);
        assert_eq!(out[479], 1_335.0);
        // And it keeps reading in device order.
        assert_eq!(rig.runtime.render(first + 1_480), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 1_336.0);
        assert_eq!(read(&rig.counters.resyncs), 0);
    }

    #[test]
    fn an_offset_that_starts_before_the_first_frame_leads_with_silence() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        rig.runtime.set_sync_offset(Duration::from_millis(10));
        push_timeline(&mut rig, 0, 1_920);
        let first = ns_to_samples_floor(1_000_000_000);
        // The block at the first frame's capture time shows 480 samples
        // captured before the device started: silence.
        assert_eq!(rig.runtime.render(first), Rendered::Audio);
        assert!(rig.runtime.output()[0].iter().all(|s| *s == 0.0));
        assert_eq!(rig.runtime.render(first + 480), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 0.0);
        assert_eq!(rig.runtime.output()[0][479], 479.0);
    }

    #[test]
    fn changing_the_offset_realigns_at_the_next_block_without_a_resync() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        push_timeline(&mut rig, 0, 48_000);
        let first = ns_to_samples_floor(1_000_000_000);
        let mut pts = first + 4_800;
        assert_eq!(rig.runtime.render(pts), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 4_800.0);
        // Delay by 20 ms (960 samples): the next two blocks would show
        // what was captured 960 samples before them, which has already
        // played, so they are silent instead of repeating it.
        rig.runtime.set_sync_offset(Duration::from_millis(20));
        for _ in 0..2 {
            pts += 480;
            assert_eq!(rig.runtime.render(pts), Rendered::Audio);
            assert!(rig.runtime.output()[0].iter().all(|s| *s == 0.0));
        }
        // Then the source continues where it stopped, 960 samples late.
        pts += 480;
        assert_eq!(rig.runtime.render(pts), Rendered::Audio);
        assert_eq!(rig.runtime.output()[0][0], 5_280.0);
        #[allow(clippy::cast_precision_loss)]
        let expected = (pts - first - 960) as f32;
        assert_eq!(rig.runtime.output()[0][0], expected);
        assert_eq!(rig.runtime.output()[0][479], expected + 479.0);
        // Back to no offset: 960 frames are skipped at once.
        rig.runtime.set_sync_offset(Duration::ZERO);
        pts += 480;
        assert_eq!(rig.runtime.render(pts), Rendered::Audio);
        #[allow(clippy::cast_precision_loss)]
        let expected = (pts - first) as f32;
        assert_eq!(rig.runtime.output()[0][0], expected);
        assert_eq!(read(&rig.counters.resyncs), 0);
        assert_eq!(read(&rig.counters.underrun_blocks), 0);
    }

    #[test]
    fn an_offset_is_clamped_to_the_longest_allowed() {
        let mut rig = rig(StreamMode::Capture, 48_000);
        rig.runtime.set_sync_offset(Duration::from_secs(5));
        assert_eq!(rig.runtime.sync_offset_ns(), 1_000_000_000);
    }

    #[test]
    fn a_drifting_source_held_back_by_the_longest_offset_is_steered_without_overrun() {
        let mut rig = rig_with(StreamMode::Capture, 48_000, &AudioEngineConfig::default());
        rig.runtime.set_sync_offset(MixPlan::MAX_SYNC_OFFSET);
        let mut device = Drifting {
            ppm: 500.0,
            position: 0,
            time_shift_ns: 0,
        };
        let first = ns_to_samples_floor(1_000_000_000);
        run_blocks(&mut rig, &mut device, first, 1_500);
        let sync = rig.counters.sync.snapshot();
        assert!((sync.drift_ppm.unwrap() - 500.0).abs() < 0.5, "{sync:?}");
        assert!(sync.phase_error_us.abs() < 5.0, "{sync:?}");
        assert_eq!(read(&rig.counters.overrun_frames), 0);
        assert_eq!(read(&rig.counters.resyncs), 0);
        assert_eq!(read(&rig.counters.underrun_blocks), 0);
    }
}
