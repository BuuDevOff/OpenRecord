//! Canvas thread: paces captured frames onto a constant-rate grid,
//! converts them onto the canvas and feeds the encoder (ADR-0012).
//!
//! Capture backends deliver frames when the picture changes
//! (Windows.Graphics.Capture) or at their own rate. The canvas maps each
//! frame to the nearest slot of a fixed grid at the canvas frame rate. Its
//! timestamps come from the slot index, so they are exact and strictly
//! increasing. When the source goes quiet, the last frame is repeated once
//! a slot is over, so the encoder (rav1e holds 4 to 13 frames) and the
//! muxer (a fragment closes when the next packet arrives) keep moving and
//! a crash loses a bounded amount of video.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{select, Receiver, Sender, TryRecvError, TrySendError};
use openrecord_media_core::{FrameRate, MediaClock, Timestamp, NANOSECOND_TIME_BASE};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::capture::CapturedVideoFrame;
use crate::ports::compositor::{CompositorError, FrameConverter};

/// At most this many repeats are emitted at once; slots beyond it are
/// skipped and counted, so a stalled canvas never floods the encoder.
pub const MAX_REPEATS_AT_ONCE: usize = 8;

/// How the canvas fills slots no captured frame landed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacingConfig {
    /// Canvas frame rate: the grid of output timestamps.
    pub rate: FrameRate,
    /// `None`: never repeat; a quiet source leaves gaps in the grid.
    /// `Some(grace)`: fill gaps between frames, and once a slot has been
    /// over for `grace` on the media clock without a new frame, repeat the
    /// last frame for it.
    pub repeat_after: Option<Duration>,
}

/// One decision of the pacer.
#[derive(Debug, Clone)]
pub enum Paced {
    /// Present this captured frame at `pts`.
    New {
        /// Slot timestamp.
        pts: Timestamp,
        /// The captured frame, not yet converted.
        frame: CapturedVideoFrame,
    },
    /// Present the last frame again at `pts`.
    Repeat {
        /// Slot timestamp.
        pts: Timestamp,
    },
}

/// Counters of the pacer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PacingStats {
    /// Captured frames received.
    pub frames_in: u64,
    /// Captured frames presented in their slot.
    pub frames_presented: u64,
    /// Frames replaced by a newer frame of the same slot.
    pub frames_superseded: u64,
    /// Frames whose slot had already been presented.
    pub frames_late: u64,
    /// Repeats of the last frame delivered. `frames_presented + repeats`
    /// is the number of frames sent to the encoder.
    pub repeats: u64,
    /// Slots left empty because too many were due at once, or because the
    /// encoder queue was full when a repeat was offered.
    pub slots_skipped: u64,
}

/// Pure pacing state machine: no threads, no clock of its own.
#[derive(Debug)]
pub struct CanvasPacer {
    config: PacingConfig,
    /// Slot 0, in ticks of `config.rate.num` per second.
    origin: Option<i64>,
    /// First slot not presented yet.
    next_slot: i64,
    /// Whether any frame was presented, so a repeat has a picture.
    presented_any: bool,
    /// Newest captured frame of a slot not presented yet.
    pending: Option<(i64, CapturedVideoFrame)>,
    stats: PacingStats,
}

const NANOS: i128 = NANOSECOND_TIME_BASE as i128;

impl CanvasPacer {
    /// A pacer for `config`. The rate must be valid.
    #[must_use]
    pub fn new(config: PacingConfig) -> Self {
        Self {
            config,
            origin: None,
            next_slot: 0,
            presented_any: false,
            pending: None,
            stats: PacingStats::default(),
        }
    }

    /// Counters so far.
    #[must_use]
    pub fn stats(&self) -> PacingStats {
        self.stats
    }

    fn slot_pts(&self, origin: i64, slot: i64) -> Timestamp {
        let rate = self.config.rate;
        Timestamp::new(origin + slot * i64::from(rate.den), rate.num)
    }

    /// `2 × (at − origin)` in units where one slot is `2 × den × 10⁹`.
    fn doubled_offset(&self, origin: i64, at_nanos: i64) -> i128 {
        let num = i128::from(self.config.rate.num);
        2 * (i128::from(at_nanos) * num - i128::from(origin) * NANOS)
    }

    fn slot_span(&self) -> i128 {
        2 * i128::from(self.config.rate.den) * NANOS
    }

    /// The slot nearest to `at_nanos`.
    fn nearest_slot(&self, origin: i64, at_nanos: i64) -> i64 {
        let span = self.slot_span();
        let slot = (self.doubled_offset(origin, at_nanos) + span / 2).div_euclid(span);
        i64::try_from(slot).unwrap_or(i64::MAX)
    }

    /// The last slot that no frame stamped at or before `at_nanos` can
    /// still land in.
    fn last_closed_slot(&self, origin: i64, at_nanos: i64) -> i64 {
        let span = self.slot_span();
        let slot = (self.doubled_offset(origin, at_nanos) - span / 2).div_euclid(span);
        i64::try_from(slot).unwrap_or(i64::MAX)
    }

    /// Present the pending frame, filling the gap before it when repeats
    /// are enabled.
    fn present_pending(&mut self, out: &mut Vec<Paced>) {
        let (Some(origin), Some((slot, frame))) = (self.origin, self.pending.take()) else {
            return;
        };
        if self.config.repeat_after.is_some() && self.presented_any {
            self.repeat_until(origin, slot - 1, out);
        }
        out.push(Paced::New {
            pts: self.slot_pts(origin, slot),
            frame,
        });
        self.stats.frames_presented += 1;
        self.presented_any = true;
        self.next_slot = slot + 1;
    }

    /// Repeat the last frame for every slot from `next_slot` to `last`,
    /// at most [`MAX_REPEATS_AT_ONCE`]; the oldest slots are skipped.
    fn repeat_until(&mut self, origin: i64, last: i64, out: &mut Vec<Paced>) {
        if last < self.next_slot {
            return;
        }
        let due = u64::try_from(last - self.next_slot + 1).unwrap_or(u64::MAX);
        let emitted = due.min(MAX_REPEATS_AT_ONCE as u64);
        self.stats.slots_skipped += due - emitted;
        let first = last + 1 - i64::try_from(emitted).unwrap_or(0);
        for slot in first..=last {
            out.push(Paced::Repeat {
                pts: self.slot_pts(origin, slot),
            });
        }
        self.stats.repeats += emitted;
        self.next_slot = last + 1;
    }

    /// A captured frame arrived.
    pub fn on_frame(&mut self, frame: CapturedVideoFrame, out: &mut Vec<Paced>) {
        self.stats.frames_in += 1;
        let rate = self.config.rate;
        let pts = frame.frame.pts();
        let (Ok(nanos), Ok(canvas)) = (pts.rescale(NANOSECOND_TIME_BASE), pts.rescale(rate.num))
        else {
            self.stats.frames_late += 1;
            return;
        };
        let origin = *self.origin.get_or_insert(canvas.ticks);
        let slot = self.nearest_slot(origin, nanos.ticks);
        if slot < self.next_slot {
            self.stats.frames_late += 1;
            return;
        }
        match &self.pending {
            Some((pending, _)) if *pending == slot => {
                self.stats.frames_superseded += 1;
                self.pending = Some((slot, frame));
            }
            Some((pending, _)) if *pending > slot => self.stats.frames_late += 1,
            Some(_) => {
                self.present_pending(out);
                self.pending = Some((slot, frame));
            }
            None => self.pending = Some((slot, frame)),
        }
    }

    /// Time passed on the media clock: present and repeat the slots that
    /// are over by the grace period. Does nothing without repeats.
    pub fn on_tick(&mut self, now: Timestamp, out: &mut Vec<Paced>) {
        let (Some(grace), Some(origin)) = (self.config.repeat_after, self.origin) else {
            return;
        };
        let Ok(now) = now.rescale(NANOSECOND_TIME_BASE) else {
            return;
        };
        let grace = i64::try_from(grace.as_nanos()).unwrap_or(i64::MAX);
        let closed = self.last_closed_slot(origin, now.ticks.saturating_sub(grace));
        if matches!(self.pending, Some((slot, _)) if slot <= closed) {
            self.present_pending(out);
        }
        if self.presented_any && self.pending.is_none() {
            self.repeat_until(origin, closed, out);
        }
    }

    /// The source ended: present what is pending, repeat nothing more.
    pub fn finish(&mut self, out: &mut Vec<Paced>) {
        self.present_pending(out);
    }
}

/// Why a canvas loop stopped.
#[derive(Debug, Clone)]
pub enum CanvasLoopExit {
    /// The capture stream closed; everything pending was presented.
    InputClosed,
    /// The encoder side went away.
    OutputClosed,
    /// The loop was cancelled.
    Cancelled,
    /// A frame could not be converted.
    Failed(CompositorError),
}

/// What a canvas loop did before it stopped.
#[derive(Debug, Clone)]
pub struct CanvasLoopReport {
    /// Pacing counters.
    pub pacing: PacingStats,
    /// Why the loop stopped.
    pub exit: CanvasLoopExit,
}

/// Everything the canvas thread owns.
#[derive(Debug)]
pub struct CanvasLoop {
    /// Converts captured frames onto the canvas.
    pub converter: Box<dyn FrameConverter>,
    /// Pacing policy.
    pub pacing: PacingConfig,
    /// Media clock that drives idle repeats.
    pub clock: Arc<dyn MediaClock>,
    /// Captured frames.
    pub input: Receiver<CapturedVideoFrame>,
    /// Canvas frames for the encoder.
    pub output: Sender<CapturedVideoFrame>,
    /// Cancellation.
    pub cancel: CancellationToken,
}

impl CanvasLoop {
    /// Run [`CanvasLoop::run`] on a new named thread.
    pub fn spawn(
        self,
        thread_name: impl Into<String>,
    ) -> std::io::Result<JoinHandle<CanvasLoopReport>> {
        std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || self.run())
    }

    /// Pace, convert and forward frames until the input closes.
    #[must_use]
    pub fn run(mut self) -> CanvasLoopReport {
        let mut pacer = CanvasPacer::new(self.pacing);
        let tick = self
            .pacing
            .rate
            .frame_duration()
            .unwrap_or(Duration::from_millis(33));
        let mut last: Option<CapturedVideoFrame> = None;
        let exit = loop {
            let mut next = None;
            let mut input_closed = false;
            select! {
                recv(self.input) -> message => match message {
                    Ok(frame) => next = Some(frame),
                    Err(_) => input_closed = true,
                },
                recv(self.cancel.receiver()) -> _ => break CanvasLoopExit::Cancelled,
                default(tick) => {}
            }
            // Take every frame already queued, delivering as we go: a
            // backlog behind a slow encoder is not a quiet source.
            if let Err(exit) = self.drain_input(&mut pacer, &mut last, next, &mut input_closed) {
                break exit;
            }
            if input_closed {
                let mut decisions = Vec::new();
                pacer.finish(&mut decisions);
                match self.deliver(&mut pacer, &mut decisions, &mut last) {
                    Ok(()) => break CanvasLoopExit::InputClosed,
                    Err(exit) => break exit,
                }
            }
            // The input is empty right now: slots over by the grace period
            // have no frame coming.
            let mut decisions = Vec::new();
            pacer.on_tick(self.clock.now(), &mut decisions);
            if let Err(exit) = self.deliver(&mut pacer, &mut decisions, &mut last) {
                break exit;
            }
        };
        let pacing = pacer.stats();
        match &exit {
            CanvasLoopExit::Failed(error) => warn!(%error, ?pacing, "canvas loop failed"),
            other => debug!(?other, ?pacing, "canvas loop stopped"),
        }
        CanvasLoopReport { pacing, exit }
    }

    /// Feed `first` and then every queued frame to the pacer, delivering
    /// its decisions after each, until the input queue is empty.
    fn drain_input(
        &mut self,
        pacer: &mut CanvasPacer,
        last: &mut Option<CapturedVideoFrame>,
        first: Option<CapturedVideoFrame>,
        input_closed: &mut bool,
    ) -> Result<(), CanvasLoopExit> {
        let mut next = first;
        let mut decisions = Vec::new();
        while let Some(frame) = next.take() {
            pacer.on_frame(frame, &mut decisions);
            self.deliver(pacer, &mut decisions, last)?;
            match self.input.try_recv() {
                Ok(frame) => next = Some(frame),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => *input_closed = true,
            }
        }
        Ok(())
    }

    /// Convert and send what the pacer decided. New frames are sent
    /// blocking (frames are dropped upstream, at the capture queue);
    /// repeats are offered and skipped when the encoder is behind.
    fn deliver(
        &mut self,
        pacer: &mut CanvasPacer,
        decisions: &mut Vec<Paced>,
        last: &mut Option<CapturedVideoFrame>,
    ) -> Result<(), CanvasLoopExit> {
        for decision in decisions.drain(..) {
            match decision {
                Paced::New { pts, frame } => {
                    let converted = self
                        .converter
                        .convert(&frame.frame)
                        .map_err(CanvasLoopExit::Failed)?;
                    let canvas_frame = CapturedVideoFrame {
                        frame: converted.with_pts(pts),
                        ..frame
                    };
                    *last = Some(canvas_frame.clone());
                    select! {
                        send(self.output, canvas_frame) -> sent => {
                            sent.map_err(|_| CanvasLoopExit::OutputClosed)?;
                        }
                        recv(self.cancel.receiver()) -> _ => return Err(CanvasLoopExit::Cancelled),
                    }
                }
                Paced::Repeat { pts } => {
                    let Some(previous) = last.as_ref() else {
                        continue;
                    };
                    let repeat = CapturedVideoFrame {
                        frame: previous.frame.with_pts(pts),
                        dropped_since_last: 0,
                        ..previous.clone()
                    };
                    match self.output.try_send(repeat) {
                        Ok(()) => {}
                        Err(TrySendError::Full(_)) => {
                            pacer.stats.repeats -= 1;
                            pacer.stats.slots_skipped += 1;
                        }
                        Err(TrySendError::Disconnected(_)) => {
                            return Err(CanvasLoopExit::OutputClosed)
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ColorSpace, PixelFormat, VideoFrame};

    use super::*;
    use crate::ports::capture::CaptureSourceId;

    const FPS_30: PacingConfig = PacingConfig {
        rate: FrameRate::FPS_30,
        repeat_after: None,
    };

    fn repeating(grace_ms: u64) -> PacingConfig {
        PacingConfig {
            repeat_after: Some(Duration::from_millis(grace_ms)),
            ..FPS_30
        }
    }

    /// A captured frame stamped `millis` after the media epoch, tagged
    /// with `tag` in its first byte.
    fn at(millis: i64, tag: u8) -> CapturedVideoFrame {
        let pts = Timestamp::from_nanos(millis * 1_000_000);
        CapturedVideoFrame {
            frame: VideoFrame::Cpu {
                format: PixelFormat::Bgra8,
                width: 2,
                height: 2,
                stride: 8,
                data: Arc::from(vec![tag; 16].into_boxed_slice()),
                color_space: ColorSpace::SRGB,
                pts,
            },
            source: CaptureSourceId::new("test"),
            capture_pts: pts,
            dropped_since_last: 0,
        }
    }

    /// `(slot index, tag or None for a repeat)` of each decision, with
    /// slot 0 at 1000 ms (30 ticks of 1/30 s).
    fn summary(decisions: &[Paced]) -> Vec<(i64, Option<u8>)> {
        decisions
            .iter()
            .map(|decision| match decision {
                Paced::New { pts, frame } => {
                    let VideoFrame::Cpu { data, .. } = &frame.frame else {
                        unreachable!()
                    };
                    assert_eq!(pts.time_base_hz, 30);
                    (pts.ticks - 30, Some(data[0]))
                }
                Paced::Repeat { pts } => (pts.ticks - 30, None),
            })
            .collect()
    }

    #[test]
    fn one_frame_per_slot_is_presented_on_the_grid_one_slot_late() {
        let mut pacer = CanvasPacer::new(FPS_30);
        let mut out = Vec::new();
        // Jittered 30 fps capture starting at 1 s.
        for (index, jitter) in [(0, 0), (1, 4), (2, -6), (3, 2)] {
            pacer.on_frame(
                at(
                    1000 + index * 1000 / 30 + jitter,
                    u8::try_from(index).unwrap(),
                ),
                &mut out,
            );
        }
        assert_eq!(
            summary(&out),
            vec![(0, Some(0)), (1, Some(1)), (2, Some(2))]
        );
        pacer.finish(&mut out);
        assert_eq!(summary(&out)[3], (3, Some(3)));
        assert_eq!(pacer.stats().frames_presented, 4);
    }

    #[test]
    fn a_faster_source_keeps_the_newest_frame_of_each_slot() {
        let mut pacer = CanvasPacer::new(FPS_30);
        let mut out = Vec::new();
        // 100 Hz for 100 ms: nearest slots 0, 0, 1, 1, 1, 2, 2, 2, 2, 3.
        for index in 0..10 {
            pacer.on_frame(
                at(1000 + index * 10, u8::try_from(index).unwrap()),
                &mut out,
            );
        }
        pacer.finish(&mut out);
        assert_eq!(
            summary(&out),
            vec![(0, Some(1)), (1, Some(4)), (2, Some(8)), (3, Some(9))]
        );
        let stats = pacer.stats();
        assert_eq!(stats.frames_in, 10);
        assert_eq!(stats.frames_superseded, 6);
        assert_eq!(stats.frames_presented, 4);
    }

    #[test]
    fn gaps_are_filled_only_when_repeats_are_enabled() {
        for (config, expected) in [
            (FPS_30, vec![(0, Some(0)), (4, Some(4))]),
            (
                repeating(50),
                vec![(0, Some(0)), (1, None), (2, None), (3, None), (4, Some(4))],
            ),
        ] {
            let mut pacer = CanvasPacer::new(config);
            let mut out = Vec::new();
            pacer.on_frame(at(1000, 0), &mut out);
            pacer.on_frame(at(1000 + 4 * 1000 / 30, 4), &mut out);
            pacer.finish(&mut out);
            assert_eq!(summary(&out), expected);
        }
    }

    #[test]
    fn an_idle_source_is_repeated_once_the_grace_period_is_over() {
        let mut pacer = CanvasPacer::new(repeating(50));
        let mut out = Vec::new();
        pacer.on_frame(at(1000, 7), &mut out);
        // Slot 0 closes at 1016.7 ms; with 50 ms of grace, not before 1066.7.
        pacer.on_tick(Timestamp::from_nanos(1_060_000_000), &mut out);
        assert!(out.is_empty());
        pacer.on_tick(Timestamp::from_nanos(1_070_000_000), &mut out);
        assert_eq!(summary(&out), vec![(0, Some(7))]);
        // At 1.19 s, slots up to 3 (closing at 1116.7 ms + 50) are over;
        // slot 4 closes at 1150 ms + 50.
        pacer.on_tick(Timestamp::from_nanos(1_190_000_000), &mut out);
        assert_eq!(
            summary(&out),
            vec![(0, Some(7)), (1, None), (2, None), (3, None)]
        );
        // A frame stamped in a repeated slot is late; a later one is new.
        pacer.on_frame(at(1000 + 2 * 1000 / 30, 2), &mut out);
        assert_eq!(pacer.stats().frames_late, 1);
        pacer.on_frame(at(1000 + 5 * 1000 / 30, 5), &mut out);
        pacer.finish(&mut out);
        assert_eq!(summary(&out)[4..], [(4, None), (5, Some(5))]);
    }

    #[test]
    fn a_long_stall_repeats_a_bounded_number_of_slots() {
        let mut pacer = CanvasPacer::new(repeating(0));
        let mut out = Vec::new();
        pacer.on_frame(at(1000, 1), &mut out);
        pacer.on_tick(Timestamp::from_nanos(11_000_000_000), &mut out);
        let repeats = out
            .iter()
            .filter(|d| matches!(d, Paced::Repeat { .. }))
            .count();
        assert_eq!(repeats, MAX_REPEATS_AT_ONCE);
        let stats = pacer.stats();
        assert_eq!(stats.repeats + stats.slots_skipped, 299);
        // The repeats are the most recent slots.
        assert_eq!(summary(&out).last(), Some(&(299, None)));
    }

    #[test]
    fn without_repeats_ticks_do_nothing_and_finish_presents_the_last_frame() {
        let mut pacer = CanvasPacer::new(FPS_30);
        let mut out = Vec::new();
        pacer.on_frame(at(1000, 3), &mut out);
        pacer.on_tick(Timestamp::from_nanos(9_000_000_000), &mut out);
        assert!(out.is_empty());
        pacer.finish(&mut out);
        assert_eq!(summary(&out), vec![(0, Some(3))]);
    }

    #[test]
    fn frame_rate_timestamps_are_exact_for_ntsc_rates() {
        let rate = FrameRate {
            num: 30_000,
            den: 1_001,
        };
        let mut pacer = CanvasPacer::new(PacingConfig {
            rate,
            repeat_after: None,
        });
        let mut out = Vec::new();
        for index in 0..4 {
            pacer.on_frame(
                CapturedVideoFrame {
                    frame: at(0, 0).frame.with_pts(rate.pts(index)),
                    ..at(0, 0)
                },
                &mut out,
            );
        }
        pacer.finish(&mut out);
        let ticks: Vec<i64> = out
            .iter()
            .map(|d| match d {
                Paced::New { pts, .. } | Paced::Repeat { pts } => pts.ticks,
            })
            .collect();
        assert_eq!(ticks, vec![0, 1_001, 2_002, 3_003]);
    }
}
