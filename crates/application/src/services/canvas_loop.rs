//! Canvas thread: paces captured frames onto a constant-rate grid,
//! converts them onto the canvas and feeds the encoder (ADR-0012,
//! ADR-0050).
//!
//! Capture backends deliver frames when the picture changes
//! (Windows.Graphics.Capture) or at their own rate. The canvas maps each
//! frame to the nearest slot of a fixed grid at the canvas frame rate. Its
//! timestamps come from the slot index, so they are exact and strictly
//! increasing. A frame arriving one slot after the previous one (give or
//! take a quarter slot) goes to the slot after the last one filled when it
//! lies at most three quarters of a slot from it, so a source at the
//! canvas rate whose frames sit near slot boundaries keeps one frame per
//! slot despite jitter. When the source goes quiet, the last
//! frame is repeated once a slot is over, so the encoder (rav1e holds 4 to
//! 13 frames) and the muxer (a fragment closes when the next packet
//! arrives) keep moving and a crash loses a bounded amount of video.
//!
//! [`PacingMode::NewestInSlot`] holds each frame until a frame of a later
//! slot arrives, so the newest frame of a slot wins, at the cost of one
//! frame of latency; [`PacingMode::OnArrival`] presents a frame as soon as
//! it arrives and discards later frames of the same slot.
//!
//! A frame that comes after its slot was repeated, as when scenes are
//! composed on a slow processor, takes the next free slot once that one is
//! over (ADR-0403): dropping it would leave the picture still for as long
//! as frames come late.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{select, Receiver, Sender, TryRecvError, TrySendError};
use openrecord_media_core::{FrameRate, MediaClock, Timestamp, VideoFrame, NANOSECOND_TIME_BASE};
use tracing::{debug, warn};

use crate::cancellation::CancellationToken;
use crate::ports::capture::{CaptureSourceId, CapturedVideoFrame};
use crate::ports::compositor::{CompositorError, FrameConverter};
use crate::ports::encoding::LatencyMode;

/// At most this many repeats are emitted at once; slots beyond it are
/// skipped and counted, so a stalled canvas never floods the encoder.
pub const MAX_REPEATS_AT_ONCE: usize = 8;

/// A frame arriving one slot after the previous one, give or take
/// `1/PHASE_TOLERANCE` of a slot, goes to the slot after the last one
/// filled if it lies within `1/2 + 1/PHASE_TOLERANCE` of a slot of it.
const PHASE_TOLERANCE: i128 = 4;

/// When the canvas hands a captured frame to the encoder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PacingMode {
    /// Hold each frame until a frame of a later slot arrives, or until its
    /// slot has been over for the grace period, so the newest frame of a
    /// slot is presented: one frame of latency.
    #[default]
    NewestInSlot,
    /// Present a frame in the call that delivers it, when its slot has not
    /// been presented yet; later frames of that slot are discarded.
    OnArrival,
}

impl PacingMode {
    /// [`PacingMode::OnArrival`] for the low-latency encoder modes,
    /// [`PacingMode::NewestInSlot`] for the others.
    #[must_use]
    pub fn for_latency(latency: LatencyMode) -> Self {
        match latency {
            LatencyMode::ZeroLatency | LatencyMode::LowLatency => Self::OnArrival,
            LatencyMode::Balanced | LatencyMode::HighQuality => Self::NewestInSlot,
        }
    }
}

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
    /// When frames are presented.
    pub mode: PacingMode,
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
    /// Frames dropped because their slot, or a later one, already showed a
    /// captured frame.
    pub frames_late: u64,
    /// Of `frames_late`: frames of a slot an earlier frame was presented
    /// in on arrival ([`PacingMode::OnArrival`]), because the source runs
    /// faster than the canvas. Discarded by policy, like superseded
    /// frames, rather than lost.
    pub frames_late_same_slot: u64,
    /// Repeats of the last frame delivered. `frames_presented + repeats`
    /// is the number of frames sent to the encoder.
    pub repeats: u64,
    /// Slots left empty because too many were due at once, or because the
    /// encoder queue was full when a repeat was offered.
    pub slots_skipped: u64,
}

impl PacingStats {
    /// Frames the canvas lost: late frames (except those of a slot
    /// presented on arrival, discarded by policy) and skipped slots.
    /// Superseded frames are policy, not loss (ADR-0050). Capture queue
    /// drops and frames a busy encoder skipped are counted by those
    /// stages.
    #[must_use]
    pub fn frames_lost(&self) -> u64 {
        self.frames_late
            .saturating_sub(self.frames_late_same_slot)
            .saturating_add(self.slots_skipped)
    }
}

/// The pacer's counters while a canvas loop runs, for readers on other
/// threads (ADR-0132). The loop publishes them each time it has fed the
/// pacer a frame or a tick and delivered the decisions, so a reading is
/// one consistent set, never ahead of the frames actually sent.
#[derive(Debug, Default)]
pub struct PacingMeter {
    stats: Mutex<PacingStats>,
}

impl PacingMeter {
    /// A meter at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The counters last published.
    #[must_use]
    pub fn snapshot(&self) -> PacingStats {
        *self.stats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn publish(&self, stats: PacingStats) {
        // Whole numbers survive a panicking reader: keep writing them.
        *self.stats.lock().unwrap_or_else(PoisonError::into_inner) = stats;
    }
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
    /// Doubled offset of the last frame received.
    previous_offset: Option<i128>,
    /// The slot the last frame kept (pending or presented) was stamped in.
    /// A frame that came late was given a later one.
    last_placed: Option<i64>,
    stats: PacingStats,
}

const NANOS: i128 = NANOSECOND_TIME_BASE as i128;

fn saturate(slot: i128) -> i64 {
    i64::try_from(slot).unwrap_or(if slot < 0 { i64::MIN } else { i64::MAX })
}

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
            previous_offset: None,
            last_placed: None,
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

    /// The slot nearest to the doubled offset `offset`.
    fn nearest_slot(&self, offset: i128) -> i64 {
        let span = self.slot_span();
        saturate((offset + span / 2).div_euclid(span))
    }

    /// The slot for a frame at the doubled offset `offset`: the nearest
    /// one, or the slot after the last frame placed when this frame came
    /// about one slot after the previous frame received and lies within
    /// `1/2 + 1/PHASE_TOLERANCE` of a slot of that slot. A source at the
    /// canvas rate whose frames sit near slot boundaries then fills one
    /// slot per frame instead of superseding a frame and leaving the next
    /// slot empty when jitter moves two frames to the same side of a
    /// boundary. Frames of a faster source come less than a slot apart and
    /// always go to their nearest slot.
    fn choose_slot(&self, offset: i128) -> i64 {
        let nearest = self.nearest_slot(offset);
        let (Some(previous), Some(slot)) = (self.previous_offset, self.last_placed) else {
            return nearest;
        };
        let span = self.slot_span();
        let tolerance = span / PHASE_TOLERANCE;
        let next = slot.saturating_add(1);
        let one_slot_later = (offset - previous - span).abs() <= tolerance;
        let close_enough = (i128::from(next) * span - offset).abs() <= span / 2 + tolerance;
        if next != nearest && next >= self.next_slot && one_slot_later && close_enough {
            next
        } else {
            nearest
        }
    }

    /// The last slot that no frame stamped at or before `at_nanos` can
    /// still land in.
    fn last_closed_slot(&self, origin: i64, at_nanos: i64) -> i64 {
        let span = self.slot_span();
        saturate((self.doubled_offset(origin, at_nanos) - span / 2).div_euclid(span))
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

    /// A captured frame arrived. With [`PacingMode::OnArrival`] it is
    /// presented in this call, unless its slot was already presented: when
    /// it was a repeat, the frame waits for the next slot to be over.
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
        let offset = self.doubled_offset(origin, nanos.ticks);
        let slot = self.choose_slot(offset);
        self.previous_offset = Some(offset);
        let mut given = slot;
        if slot < self.next_slot {
            // Only repeats fill slots after that of the last frame kept.
            if self.last_placed.is_some_and(|last| slot <= last) {
                self.stats.frames_late += 1;
                if self.config.mode == PacingMode::OnArrival && self.last_placed == Some(slot) {
                    self.stats.frames_late_same_slot += 1;
                }
                return;
            }
            given = self.next_slot;
        }
        match &self.pending {
            Some((pending, _)) if *pending == given => {
                self.stats.frames_superseded += 1;
                self.pending = Some((given, frame));
            }
            Some((pending, _)) if *pending > given => {
                self.stats.frames_late += 1;
                return;
            }
            Some(_) => {
                self.present_pending(out);
                self.pending = Some((given, frame));
            }
            None => self.pending = Some((given, frame)),
        }
        self.last_placed = Some(slot);
        // At once, late frames that come together would fill slots before
        // their time.
        if self.config.mode == PacingMode::OnArrival && given == slot {
            self.present_pending(out);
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

/// The last canvas frame sent to the encoder, kept for repeats. Updated
/// in place, so presenting a frame clones neither its source identifier
/// (unless it changed) nor anything else that allocates.
#[derive(Debug)]
struct LastFrame {
    frame: VideoFrame,
    source: CaptureSourceId,
    capture_pts: Timestamp,
}

/// What [`CanvasLoop::run`] carries between calls: the pacer, its
/// decisions (one list for the whole run) and the last frame sent.
#[derive(Debug)]
struct CanvasState {
    pacer: CanvasPacer,
    decisions: Vec<Paced>,
    last: Option<LastFrame>,
    meter: Arc<PacingMeter>,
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

    /// [`CanvasLoop::spawn`], publishing the pacer's counters to `meter`
    /// while it runs.
    pub fn spawn_metered(
        self,
        thread_name: impl Into<String>,
        meter: Arc<PacingMeter>,
    ) -> std::io::Result<JoinHandle<CanvasLoopReport>> {
        std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || self.run_metered(meter))
    }

    /// Pace, convert and forward frames until the input closes.
    #[must_use]
    pub fn run(self) -> CanvasLoopReport {
        self.run_metered(Arc::new(PacingMeter::new()))
    }

    /// [`CanvasLoop::run`], publishing the pacer's counters to `meter`
    /// after every batch of decisions delivered and once more when the
    /// loop stops, so the meter ends equal to the report's counters.
    #[must_use]
    pub fn run_metered(mut self, meter: Arc<PacingMeter>) -> CanvasLoopReport {
        let mut state = CanvasState {
            pacer: CanvasPacer::new(self.pacing),
            // A pacer call emits at most one new frame and two runs of
            // repeats (`on_tick`), so the list never grows past this.
            decisions: Vec::with_capacity(2 * MAX_REPEATS_AT_ONCE + 1),
            last: None,
            meter,
        };
        let tick = self
            .pacing
            .rate
            .frame_duration()
            .unwrap_or(Duration::from_millis(33));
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
            if let Err(exit) = self.drain_input(&mut state, next, &mut input_closed) {
                break exit;
            }
            if input_closed {
                state.pacer.finish(&mut state.decisions);
                match self.deliver(&mut state) {
                    Ok(()) => break CanvasLoopExit::InputClosed,
                    Err(exit) => break exit,
                }
            }
            // The input is empty right now: slots over by the grace period
            // have no frame coming.
            state.pacer.on_tick(self.clock.now(), &mut state.decisions);
            if let Err(exit) = self.deliver(&mut state) {
                break exit;
            }
        };
        let pacing = state.pacer.stats();
        state.meter.publish(pacing);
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
        state: &mut CanvasState,
        first: Option<CapturedVideoFrame>,
        input_closed: &mut bool,
    ) -> Result<(), CanvasLoopExit> {
        let mut next = first;
        while let Some(frame) = next.take() {
            state.pacer.on_frame(frame, &mut state.decisions);
            self.deliver(state)?;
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
    fn deliver(&mut self, state: &mut CanvasState) -> Result<(), CanvasLoopExit> {
        let CanvasState {
            pacer,
            decisions,
            last,
            meter,
        } = state;
        for decision in decisions.drain(..) {
            match decision {
                Paced::New { pts, frame } => {
                    let converted = self
                        .converter
                        .convert(&frame.frame)
                        .map_err(CanvasLoopExit::Failed)?
                        .with_pts(pts);
                    match last {
                        Some(kept) => {
                            kept.frame = converted.clone();
                            kept.capture_pts = frame.capture_pts;
                            if kept.source != frame.source {
                                kept.source = frame.source.clone();
                            }
                        }
                        None => {
                            *last = Some(LastFrame {
                                frame: converted.clone(),
                                source: frame.source.clone(),
                                capture_pts: frame.capture_pts,
                            });
                        }
                    }
                    let canvas_frame = CapturedVideoFrame {
                        frame: converted,
                        ..frame
                    };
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
                        source: previous.source.clone(),
                        capture_pts: previous.capture_pts,
                        dropped_since_last: 0,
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
        meter.publish(pacer.stats());
        Ok(())
    }
}

#[cfg(test)]
mod pacing_tests;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_media_core::{ColorSpace, PixelFormat};

    use super::*;

    const FPS_30: PacingConfig = PacingConfig {
        rate: FrameRate::FPS_30,
        repeat_after: None,
        mode: PacingMode::NewestInSlot,
    };

    fn repeating(grace_ms: u64) -> PacingConfig {
        PacingConfig {
            repeat_after: Some(Duration::from_millis(grace_ms)),
            ..FPS_30
        }
    }

    /// A captured frame stamped `nanos` after the media epoch, tagged
    /// with `tag` in its first byte.
    fn at_nanos(nanos: i64, tag: u8) -> CapturedVideoFrame {
        let pts = Timestamp::from_nanos(nanos);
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

    /// A captured frame stamped `millis` after the media epoch, tagged
    /// with `tag` in its first byte.
    fn at(millis: i64, tag: u8) -> CapturedVideoFrame {
        at_nanos(millis * 1_000_000, tag)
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
        // A frame stamped in a repeated slot takes the next one, unless a
        // newer frame comes for it.
        pacer.on_frame(at(1000 + 2 * 1000 / 30, 2), &mut out);
        assert_eq!(pacer.stats().frames_late, 0);
        assert_eq!(out.len(), 4);
        pacer.on_frame(at(1000 + 5 * 1000 / 30, 5), &mut out);
        // An older one is late.
        pacer.on_frame(at(1000 + 1000 / 30, 1), &mut out);
        assert_eq!(pacer.stats().frames_late, 1);
        pacer.finish(&mut out);
        assert_eq!(summary(&out)[4..], [(4, Some(2)), (5, Some(5))]);
    }

    /// Scenes composed on a slow processor: every frame comes after its
    /// slot was repeated. The picture still moves, and no slot is filled
    /// before its time.
    #[test]
    fn frames_that_are_always_late_still_move_the_picture() {
        for mode in [PacingMode::NewestInSlot, PacingMode::OnArrival] {
            let mut pacer = CanvasPacer::new(PacingConfig {
                mode,
                ..repeating(50)
            });
            let mut out = Vec::new();
            // Ten frames a second, each 200 ms after its picture was taken.
            for millis in (1_000..3_000).step_by(10) {
                if millis >= 1_200 && millis % 100 == 0 {
                    let taken = millis - 200;
                    let tag = u8::try_from((taken - 1_000) / 100).unwrap();
                    pacer.on_frame(at(taken, tag), &mut out);
                }
                pacer.on_tick(Timestamp::from_nanos(millis * 1_000_000), &mut out);
                let last = summary(&out).last().map_or(0, |(slot, _)| *slot);
                assert!(1_000 + last * 1_000 / 30 <= millis, "{mode:?} {millis}");
            }
            let shown = summary(&out);
            let new: Vec<u8> = shown.iter().filter_map(|(_, tag)| *tag).collect();
            assert_eq!(new, (0..18).collect::<Vec<u8>>(), "{mode:?}");
            // Every slot once, in order.
            assert!((0..).zip(&shown).all(|(slot, (shown, _))| slot == *shown));
            assert_eq!(pacer.stats().frames_late, 0);
        }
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
            mode: PacingMode::NewestInSlot,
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

    /// Uniform jitter in `[-500 µs, 500 µs]` from a fixed linear
    /// congruential sequence.
    fn jitter(state: &mut u64) -> i64 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        i64::try_from((*state >> 33) % 1_000_001).unwrap() - 500_000
    }

    /// A 60 fps source at exactly the canvas rate whose frames sit
    /// `phase_permille` thousandths of a slot after the media clock's
    /// 1/60 s grid points, with ±0.5 ms of jitter, for 1000 frames; the
    /// canvas ticks 1 ms and 9 ms after each frame. Returns the counters
    /// and the output timestamps.
    fn same_rate(mode: PacingMode, phase_permille: i64) -> (PacingStats, Vec<Timestamp>) {
        let rate = FrameRate::FPS_60;
        let mut pacer = CanvasPacer::new(PacingConfig {
            rate,
            repeat_after: Some(Duration::from_millis(50)),
            mode,
        });
        let mut out = Vec::new();
        let mut seed = 0x9E37_79B9_7F4A_7C15 ^ u64::try_from(phase_permille).unwrap();
        for index in 0..1000_i64 {
            // Slot 600 + index of the 1/60 s grid, plus the phase.
            let nominal = ((600 + index) * 1000 + phase_permille) * 1_000_000_000 / 60_000;
            let stamped = nominal + jitter(&mut seed);
            pacer.on_frame(at_nanos(stamped, 0), &mut out);
            pacer.on_tick(Timestamp::from_nanos(stamped + 1_000_000), &mut out);
            pacer.on_tick(Timestamp::from_nanos(stamped + 9_000_000), &mut out);
        }
        pacer.finish(&mut out);
        let pts = out
            .iter()
            .map(|d| match d {
                Paced::New { pts, .. } | Paced::Repeat { pts } => *pts,
            })
            .collect();
        (pacer.stats(), pts)
    }

    #[test]
    fn a_source_at_the_canvas_rate_fills_one_slot_per_frame_at_any_phase() {
        for mode in [PacingMode::NewestInSlot, PacingMode::OnArrival] {
            for phase in [0, 250, 450, 475, 490, 500, 510, 525, 550, 750] {
                let (stats, pts) = same_rate(mode, phase);
                let context = format!("{mode:?} at {phase}/1000 of a slot: {stats:?}");
                assert_eq!(stats.frames_presented, 1000, "{context}");
                assert_eq!(stats.frames_superseded, 0, "{context}");
                assert_eq!(stats.frames_late, 0, "{context}");
                assert_eq!(stats.repeats, 0, "{context}");
                assert_eq!(stats.slots_skipped, 0, "{context}");
                assert_eq!(pts.len(), 1000, "{context}");
                assert!(
                    pts.windows(2)
                        .all(|pair| pair[1].ticks == pair[0].ticks + 1),
                    "{context}: not one slot apart"
                );
            }
        }
    }

    #[test]
    fn a_frame_is_never_more_than_three_quarters_of_a_slot_from_its_slot() {
        // 50 and 70 fps into a 60 fps canvas: frames about one slot apart
        // that drift across slot boundaries.
        for source_hz in [50_i64, 70] {
            let rate = FrameRate::FPS_60;
            let mut pacer = CanvasPacer::new(PacingConfig {
                rate,
                repeat_after: None,
                mode: PacingMode::OnArrival,
            });
            let mut out = Vec::new();
            for index in 0..600_i64 {
                let stamped = 10_000_000_000 + index * 1_000_000_000 / source_hz;
                pacer.on_frame(at_nanos(stamped, 0), &mut out);
            }
            for decision in &out {
                let Paced::New { pts, frame } = decision else {
                    panic!("no repeats without repeat_after");
                };
                let slot_ns = i128::from(pts.ticks) * 1_000_000_000 / 60;
                let error = (slot_ns - i128::from(frame.capture_pts.ticks)).abs();
                assert!(
                    error <= 12_500_000,
                    "{source_hz} Hz: frame at {} in slot at {slot_ns}",
                    frame.capture_pts.ticks
                );
            }
        }
    }

    #[test]
    fn on_arrival_presents_a_frame_in_the_call_that_delivers_it() {
        let mut pacer = CanvasPacer::new(PacingConfig {
            mode: PacingMode::OnArrival,
            ..FPS_30
        });
        let mut out = Vec::new();
        for (index, jitter) in [(0, 0), (1, 4), (2, -6), (3, 2), (5, 1)] {
            let before = out.len();
            pacer.on_frame(
                at(
                    1000 + index * 1000 / 30 + jitter,
                    u8::try_from(index).unwrap(),
                ),
                &mut out,
            );
            assert_eq!(out.len(), before + 1, "frame {index} not presented at once");
        }
        assert_eq!(
            summary(&out),
            vec![
                (0, Some(0)),
                (1, Some(1)),
                (2, Some(2)),
                (3, Some(3)),
                (5, Some(5))
            ]
        );
        // Nothing is held back.
        pacer.finish(&mut out);
        assert_eq!(out.len(), 5);
    }

    #[test]
    fn on_arrival_counts_a_later_frame_of_a_presented_slot_as_late() {
        let mut pacer = CanvasPacer::new(PacingConfig {
            mode: PacingMode::OnArrival,
            ..FPS_30
        });
        let mut out = Vec::new();
        // 100 Hz for 100 ms: nearest slots 0, 0, 1, 1, 1, 2, 2, 2, 2, 3;
        // the first frame of each slot is presented.
        for index in 0..10 {
            pacer.on_frame(
                at(1000 + index * 10, u8::try_from(index).unwrap()),
                &mut out,
            );
        }
        pacer.finish(&mut out);
        assert_eq!(
            summary(&out),
            vec![(0, Some(0)), (1, Some(2)), (2, Some(5)), (3, Some(9))]
        );
        let stats = pacer.stats();
        assert_eq!(stats.frames_in, 10);
        assert_eq!(stats.frames_presented, 4);
        assert_eq!(stats.frames_superseded, 0);
        assert_eq!(stats.frames_late, 6);
        assert_eq!(stats.frames_late_same_slot, 6);
    }

    #[test]
    fn on_arrival_fills_gaps_and_repeats_an_idle_source() {
        let mut pacer = CanvasPacer::new(PacingConfig {
            mode: PacingMode::OnArrival,
            ..repeating(50)
        });
        let mut out = Vec::new();
        pacer.on_frame(at(1000, 0), &mut out);
        pacer.on_frame(at(1000 + 4 * 1000 / 30, 4), &mut out);
        assert_eq!(
            summary(&out),
            vec![(0, Some(0)), (1, None), (2, None), (3, None), (4, Some(4))]
        );
        // Slot 5 closes at 1183.3 ms; with 50 ms of grace, at 1233.3.
        pacer.on_tick(Timestamp::from_nanos(1_240_000_000), &mut out);
        assert_eq!(summary(&out)[5..], [(5, None)]);
        // A frame of a repeated slot waits for the next one to be over.
        pacer.on_frame(at(1000 + 5 * 1000 / 30, 5), &mut out);
        assert_eq!(out.len(), 6);
        pacer.on_tick(Timestamp::from_nanos(1_270_000_000), &mut out);
        assert_eq!(summary(&out)[6..], [(6, Some(5))]);
        // An older one is late, but not of a presented slot.
        pacer.on_frame(at(1000 + 3 * 1000 / 30, 3), &mut out);
        let stats = pacer.stats();
        assert_eq!((stats.frames_late, stats.frames_late_same_slot), (1, 0));
    }

    #[test]
    fn low_latency_encoders_present_on_arrival() {
        assert_eq!(
            PacingMode::for_latency(LatencyMode::ZeroLatency),
            PacingMode::OnArrival
        );
        assert_eq!(
            PacingMode::for_latency(LatencyMode::LowLatency),
            PacingMode::OnArrival
        );
        assert_eq!(
            PacingMode::for_latency(LatencyMode::Balanced),
            PacingMode::NewestInSlot
        );
        assert_eq!(
            PacingMode::for_latency(LatencyMode::HighQuality),
            PacingMode::NewestInSlot
        );
    }
}
