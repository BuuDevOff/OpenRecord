//! The capture loop of a duplication session.
//!
//! It is written against the small [`Duplicator`] trait so that its
//! recovery rules (a timeout is no new frame; `ACCESS_LOST` re-creates the
//! duplication; a lost device or a detached output ends the session) can
//! be tested without a display.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use openrecord_application::ports::capture::{
    CaptureEvent, CapturedVideoFrame, VideoCaptureSourceDescriptor,
};
use openrecord_media_core::VideoFrame;
use tracing::{info, warn};

use super::DuplicationStats;
use crate::region::RegionTracker;
use crate::shared::{DropNewestProducer, Lifecycle};

/// What one acquisition produced.
#[derive(Debug)]
pub(super) enum Acquired {
    /// A new desktop image.
    Frame(VideoFrame),
    /// Nothing new: the wait timed out, or only the pointer moved.
    NoNewFrame,
}

/// Why an acquisition failed.
#[derive(Debug)]
pub(super) enum AcquireError {
    /// The duplication is no longer valid (mode change, desktop switch to
    /// the secure desktop, full-screen exclusive application): re-create
    /// it.
    AccessLost,
    /// The Direct3D device is gone.
    DeviceLost(String),
    /// Any other failure. The duplication is re-created after a delay.
    Failed(String),
}

/// Why the duplication could not be (re-)created.
#[derive(Debug)]
pub(super) enum ReopenError {
    /// Not possible right now: the secure desktop is shown, the session is
    /// disconnected, or another duplication holds the output. Retried.
    NotNow(String),
    /// No attached output has the display's device name. Retried for a
    /// grace period, then the source counts as closed.
    OutputMissing,
    /// The Direct3D device is gone.
    DeviceLost(String),
}

/// A desktop duplication the loop can acquire frames from, drop and
/// re-create.
pub(super) trait Duplicator {
    /// Wait up to `timeout` for the next desktop image.
    fn acquire(&mut self, timeout: Duration) -> Result<Acquired, AcquireError>;
    /// Drop the current duplication, if any.
    fn release(&mut self);
    /// Create a new duplication of the same display.
    fn reopen(&mut self) -> Result<(), ReopenError>;
}

/// Commands from the session to its capture thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Start,
    Stop,
}

/// How long the loop waits for frames and between re-creation attempts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Timing {
    /// Longest wait for one frame; also bounds how long a stop request
    /// waits for the loop.
    pub acquire_timeout: Duration,
    /// Delay before the second re-creation attempt (the first one is
    /// immediate after `ACCESS_LOST`); it doubles up to `max_retry`.
    pub first_retry: Duration,
    /// Longest delay between re-creation attempts.
    pub max_retry: Duration,
    /// How long the output may be missing before the source counts as
    /// closed.
    pub missing_grace: Duration,
    /// The shortest time from asking for one frame to asking for the next,
    /// the copy of the first included. What changes meanwhile, the pointer
    /// too, is in the next frame.
    pub between_frames: Duration,
}

impl Timing {
    pub(super) const DEFAULT: Self = Self {
        acquire_timeout: Duration::from_millis(50),
        first_retry: Duration::from_millis(10),
        max_retry: Duration::from_millis(250),
        missing_grace: Duration::from_secs(2),
        between_frames: Duration::ZERO,
    };
}

/// Why the loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Exit {
    Stopped,
    DeviceLost,
    SourceClosed,
}

/// State shared between a session and its capture thread.
#[derive(Debug)]
pub(super) struct Shared {
    pub descriptor: VideoCaptureSourceDescriptor,
    pub lifecycle: Lifecycle,
    pub frames: DropNewestProducer<CapturedVideoFrame>,
    pub events: Sender<CaptureEvent>,
    pub stats: std::sync::Arc<DuplicationStats>,
    pub signal_losses: AtomicU64,
    pub device_lost_reported: AtomicBool,
    /// The region a region capture keeps, clamped to each desktop image
    /// (ADR-0107); `None` delivers whole images.
    pub region: Option<Mutex<RegionTracker>>,
}

impl Shared {
    /// Lifecycle events are best effort, as in every capture backend.
    pub(super) fn emit(&self, event: CaptureEvent) {
        let _ = self.events.try_send(event);
    }

    fn deliver(&self, frame: VideoFrame) {
        let frame = match &self.region {
            None => frame,
            Some(tracker) => {
                let cropped = tracker
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .crop(&frame);
                if let Some(event) = cropped.event {
                    if event == CaptureEvent::SignalLost {
                        self.signal_losses.fetch_add(1, Ordering::Relaxed);
                    }
                    info!(?event, "capture region changed visibility");
                    self.emit(event);
                }
                match cropped.frame {
                    Some(frame) => frame,
                    None => return,
                }
            }
        };
        let source = self.descriptor.id.clone();
        let pts = frame.pts();
        self.frames.submit(|dropped_since_last| CapturedVideoFrame {
            frame,
            source,
            capture_pts: pts,
            dropped_since_last,
        });
    }

    fn device_lost(&self, message: &str) {
        if !self.device_lost_reported.swap(true, Ordering::AcqRel) {
            warn!(error = message, "desktop duplication device lost");
            self.emit(CaptureEvent::DeviceLost);
        }
    }
}

/// Whether the session asked the loop to end.
fn stop_requested(control: &Receiver<Control>) -> bool {
    match control.try_recv() {
        Ok(Control::Stop) | Err(TryRecvError::Disconnected) => true,
        Ok(Control::Start) | Err(TryRecvError::Empty) => false,
    }
}

/// Wait `delay`, or less if the session asks the loop to end. `true` when
/// it did.
fn wait_or_stop(control: &Receiver<Control>, delay: Duration) -> bool {
    match control.recv_timeout(delay) {
        Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => true,
        Ok(Control::Start) | Err(RecvTimeoutError::Timeout) => false,
    }
}

/// Longest sleep between two looks at the session's commands.
const LOOK_EVERY: Duration = Duration::from_millis(10);

/// Sleep until `until`; `true` when the session asked the loop to end. A
/// wait on the channel may end 15 ms late, a frame of 60 a second: `sleep`
/// does not.
fn pause_or_stop(control: &Receiver<Control>, until: Instant) -> bool {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(LOOK_EVERY));
        if stop_requested(control) {
            return true;
        }
    }
}

/// Wait for `Start`, then acquire and deliver frames until the session
/// stops, the device is lost or the output goes away.
pub(super) fn run(
    duplicator: &mut impl Duplicator,
    control: &Receiver<Control>,
    shared: &Shared,
    timing: &Timing,
) -> Exit {
    // The first acquisition after a duplication is created returns the
    // whole desktop, even a still one, so nothing is acquired before the
    // session starts.
    match control.recv() {
        Ok(Control::Start) => {}
        Ok(Control::Stop) | Err(_) => return Exit::Stopped,
    }
    loop {
        if stop_requested(control) {
            return Exit::Stopped;
        }
        let asked = Instant::now();
        let initial_delay = match duplicator.acquire(timing.acquire_timeout) {
            Ok(Acquired::Frame(frame)) => {
                shared.deliver(frame);
                if pause_or_stop(control, asked + timing.between_frames) {
                    return Exit::Stopped;
                }
                continue;
            }
            Ok(Acquired::NoNewFrame) => continue,
            Err(AcquireError::AccessLost) => {
                shared.stats.access_lost.fetch_add(1, Ordering::Relaxed);
                info!("desktop duplication access lost; re-creating it");
                Duration::ZERO
            }
            Err(AcquireError::DeviceLost(message)) => {
                shared.device_lost(&message);
                return Exit::DeviceLost;
            }
            Err(AcquireError::Failed(message)) => {
                shared.stats.failures.fetch_add(1, Ordering::Relaxed);
                warn!(
                    error = message,
                    "desktop duplication failed; re-creating it"
                );
                timing.first_retry
            }
        };
        duplicator.release();
        if let Err(exit) = recover(duplicator, control, shared, timing, initial_delay) {
            return exit;
        }
    }
}

/// Re-create the duplication until it works, the session stops, the
/// device is lost or the output has been missing for the grace period.
/// `SignalLost` is emitted when the first attempt fails, and
/// `SignalRestored` once an attempt succeeds after that.
fn recover(
    duplicator: &mut impl Duplicator,
    control: &Receiver<Control>,
    shared: &Shared,
    timing: &Timing,
    initial_delay: Duration,
) -> Result<(), Exit> {
    let mut delay = initial_delay;
    let mut signal_lost = false;
    let mut missing_since: Option<Instant> = None;
    loop {
        if delay.is_zero() {
            if stop_requested(control) {
                return Err(Exit::Stopped);
            }
        } else if wait_or_stop(control, delay) {
            return Err(Exit::Stopped);
        }
        match duplicator.reopen() {
            Ok(()) => {
                shared.stats.reopened.fetch_add(1, Ordering::Relaxed);
                if signal_lost {
                    shared.emit(CaptureEvent::SignalRestored);
                }
                info!("desktop duplication re-created");
                return Ok(());
            }
            Err(ReopenError::NotNow(message)) => {
                missing_since = None;
                if !signal_lost {
                    info!(error = message, "desktop duplication unavailable; retrying");
                }
            }
            Err(ReopenError::OutputMissing) => {
                let since = *missing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= timing.missing_grace {
                    info!("duplicated display detached");
                    shared.emit(CaptureEvent::SourceClosed);
                    return Err(Exit::SourceClosed);
                }
            }
            Err(ReopenError::DeviceLost(message)) => {
                shared.device_lost(&message);
                return Err(Exit::DeviceLost);
            }
        }
        if !signal_lost {
            signal_lost = true;
            shared.signal_losses.fetch_add(1, Ordering::Relaxed);
            shared.emit(CaptureEvent::SignalLost);
        }
        delay = if delay.is_zero() {
            timing.first_retry
        } else {
            (delay * 2).min(timing.max_retry)
        };
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use crossbeam_channel::{bounded, unbounded};
    use openrecord_application::ports::capture::{CaptureSourceId, VideoSourceKind};
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp};

    use super::*;

    /// One scripted step of a fake duplication.
    #[derive(Debug)]
    enum Step {
        Frame(i64),
        /// A frame whose copy takes this long.
        Slow(i64, Duration),
        /// A frame of this width and height, every pixel [x, y, 0, 0xFF].
        Sized(u32, u32),
        Timeout,
        AccessLost,
        AcquireDeviceLost,
        Failed,
        ReopenOk,
        ReopenNotNow,
        ReopenMissing,
        ReopenDeviceLost,
    }

    /// Plays `steps` in order: `acquire` takes the next acquisition step and
    /// `reopen` the next re-creation step. When the script is exhausted the
    /// session is asked to stop.
    struct Scripted {
        steps: VecDeque<Step>,
        stop: Sender<Control>,
        log: Vec<&'static str>,
        /// When each acquisition was asked for.
        asked: Vec<Instant>,
    }

    impl Scripted {
        fn next(&mut self) -> Option<Step> {
            let step = self.steps.pop_front();
            if self.steps.is_empty() {
                let _ = self.stop.try_send(Control::Stop);
            }
            step
        }
    }

    impl Duplicator for Scripted {
        fn acquire(&mut self, _timeout: Duration) -> Result<Acquired, AcquireError> {
            self.log.push("acquire");
            self.asked.push(Instant::now());
            match self.next() {
                Some(Step::Frame(pts)) => Ok(Acquired::Frame(frame(pts))),
                Some(Step::Slow(pts, copy)) => {
                    std::thread::sleep(copy);
                    Ok(Acquired::Frame(frame(pts)))
                }
                Some(Step::Sized(width, height)) => Ok(Acquired::Frame(sized(width, height))),
                Some(Step::Timeout) | None => Ok(Acquired::NoNewFrame),
                Some(Step::AccessLost) => Err(AcquireError::AccessLost),
                Some(Step::AcquireDeviceLost) => Err(AcquireError::DeviceLost("removed".into())),
                Some(Step::Failed) => Err(AcquireError::Failed("invalid call".into())),
                Some(step) => panic!("acquire met a re-creation step {step:?}"),
            }
        }

        fn release(&mut self) {
            self.log.push("release");
        }

        fn reopen(&mut self) -> Result<(), ReopenError> {
            self.log.push("reopen");
            match self.next() {
                Some(Step::ReopenOk) => Ok(()),
                Some(Step::ReopenNotNow) => Err(ReopenError::NotNow("access denied".into())),
                Some(Step::ReopenMissing) => Err(ReopenError::OutputMissing),
                Some(Step::ReopenDeviceLost) => Err(ReopenError::DeviceLost("removed".into())),
                step => panic!("reopen met {step:?}"),
            }
        }
    }

    fn frame(pts: i64) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 1,
            height: 1,
            stride: 4,
            data: Arc::from(vec![0_u8; 4]),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(pts),
        }
    }

    fn sized(width: u32, height: u32) -> VideoFrame {
        let mut data = Vec::new();
        for y in 0..height {
            for x in 0..width {
                data.extend_from_slice(&[
                    u8::try_from(x).unwrap(),
                    u8::try_from(y).unwrap(),
                    0,
                    0xFF,
                ]);
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(data),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(i64::from(width)),
        }
    }

    const FAST: Timing = Timing {
        acquire_timeout: Duration::from_millis(1),
        first_retry: Duration::from_millis(1),
        max_retry: Duration::from_millis(4),
        missing_grace: Duration::ZERO,
        between_frames: Duration::ZERO,
    };

    struct Outcome {
        exit: Exit,
        pts: Vec<i64>,
        events: Vec<CaptureEvent>,
        log: Vec<&'static str>,
        asked: Vec<Instant>,
        shared: Shared,
        frames: Vec<VideoFrame>,
    }

    fn play(steps: Vec<Step>, timing: &Timing) -> Outcome {
        play_with_region(steps, timing, None)
    }

    fn play_with_region(
        steps: Vec<Step>,
        timing: &Timing,
        region: Option<RegionTracker>,
    ) -> Outcome {
        let (frame_tx, frame_rx) = bounded(64);
        let (event_tx, event_rx) = bounded(64);
        let shared = Shared {
            descriptor: VideoCaptureSourceDescriptor {
                id: CaptureSourceId::new("windows.display:test"),
                kind: VideoSourceKind::Display,
                display_name: "test".into(),
                native_resolution: Some((1, 1)),
                max_frame_rate: None,
                supports_hdr: false,
                has_audio: false,
            },
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            stats: Arc::default(),
            signal_losses: AtomicU64::new(0),
            device_lost_reported: AtomicBool::new(false),
            region: region.map(Mutex::new),
        };
        let (control_tx, control_rx) = unbounded();
        control_tx.send(Control::Start).unwrap();
        let mut duplicator = Scripted {
            steps: steps.into(),
            stop: control_tx.clone(),
            log: Vec::new(),
            asked: Vec::new(),
        };
        let exit = run(&mut duplicator, &control_rx, &shared, timing);
        let frames: Vec<VideoFrame> = frame_rx
            .try_iter()
            .map(|captured: CapturedVideoFrame| captured.frame)
            .collect();
        let pts = frames
            .iter()
            .map(|frame| frame.pts().as_nanos().unwrap())
            .collect();
        Outcome {
            exit,
            pts,
            frames,
            events: event_rx.try_iter().collect(),
            log: duplicator.log,
            asked: duplicator.asked,
            shared,
        }
    }

    #[test]
    fn a_timeout_is_no_new_frame() {
        let outcome = play(
            vec![Step::Frame(1), Step::Timeout, Step::Timeout, Step::Frame(2)],
            &FAST,
        );
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.pts, vec![1, 2]);
        assert!(outcome.events.is_empty(), "{:?}", outcome.events);
        assert_eq!(outcome.log, vec!["acquire"; 4]);
    }

    #[test]
    fn a_frame_is_followed_by_a_pause_and_nothing_else_is() {
        let timing = Timing {
            between_frames: Duration::from_millis(25),
            ..FAST
        };
        let outcome = play(
            vec![
                Step::Frame(1),
                Step::Frame(2),
                Step::Timeout,
                Step::Timeout,
                // The last change before a still screen.
                Step::Frame(3),
                Step::Timeout,
            ],
            &timing,
        );
        assert_eq!(outcome.pts, vec![1, 2, 3]);
        let waits: Vec<Duration> = outcome.asked.windows(2).map(|w| w[1] - w[0]).collect();
        for (wait, paused) in waits.iter().zip([true, true, false, false, true]) {
            assert!(!paused || *wait >= timing.between_frames, "{waits:?}");
        }
    }

    #[test]
    fn a_slow_copy_is_not_followed_by_a_pause() {
        let timing = Timing {
            between_frames: Duration::from_millis(400),
            ..FAST
        };
        let copy = Duration::from_millis(450);
        let begun = Instant::now();
        let outcome = play(
            vec![Step::Slow(1, copy), Step::Slow(2, copy), Step::Timeout],
            &timing,
        );
        assert_eq!(outcome.pts, vec![1, 2]);
        // Two copies are 0.9 s; with a pause after each, 1.7 s.
        assert!(begun.elapsed() < Duration::from_millis(1_500));
    }

    #[test]
    fn a_stop_does_not_wait_for_the_pause_after_a_frame() {
        let timing = Timing {
            between_frames: Duration::from_secs(60),
            ..FAST
        };
        // The script runs out on the frame, which asks to stop.
        let begun = Instant::now();
        let outcome = play(vec![Step::Frame(1)], &timing);
        assert_eq!((outcome.exit, outcome.pts), (Exit::Stopped, vec![1]));
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn access_lost_recreates_the_duplication_at_once_and_frames_continue() {
        let outcome = play(
            vec![
                Step::Frame(1),
                Step::AccessLost,
                Step::ReopenOk,
                Step::Frame(2),
            ],
            &FAST,
        );
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.pts, vec![1, 2]);
        // A re-creation that works at once is not a signal loss.
        assert!(outcome.events.is_empty(), "{:?}", outcome.events);
        assert_eq!(
            outcome.log,
            vec!["acquire", "acquire", "release", "reopen", "acquire"]
        );
        let stats = &outcome.shared.stats;
        assert_eq!(stats.access_lost(), 1);
        assert_eq!(stats.reopened(), 1);
        assert_eq!(outcome.shared.signal_losses.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn the_secure_desktop_is_a_signal_loss_until_the_duplication_comes_back() {
        let outcome = play(
            vec![
                Step::Frame(1),
                Step::AccessLost,
                Step::ReopenNotNow,
                Step::ReopenNotNow,
                Step::ReopenNotNow,
                Step::ReopenOk,
                Step::Frame(2),
            ],
            &FAST,
        );
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.pts, vec![1, 2]);
        assert_eq!(
            outcome.events,
            vec![CaptureEvent::SignalLost, CaptureEvent::SignalRestored]
        );
        assert_eq!(outcome.shared.signal_losses.load(Ordering::Relaxed), 1);
        assert_eq!(outcome.shared.stats.reopened(), 1);
    }

    #[test]
    fn a_detached_output_closes_the_source_after_the_grace_period() {
        let outcome = play(
            vec![
                Step::AccessLost,
                Step::ReopenMissing,
                Step::Frame(9), // never reached
            ],
            &FAST,
        );
        assert_eq!(outcome.exit, Exit::SourceClosed);
        assert_eq!(outcome.pts, Vec::<i64>::new());
        assert_eq!(outcome.events, vec![CaptureEvent::SourceClosed]);
    }

    #[test]
    fn an_output_missing_briefly_is_waited_for() {
        let timing = Timing {
            missing_grace: Duration::from_secs(60),
            ..FAST
        };
        let outcome = play(
            vec![
                Step::AccessLost,
                Step::ReopenMissing,
                Step::ReopenMissing,
                Step::ReopenOk,
                Step::Frame(3),
            ],
            &timing,
        );
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.pts, vec![3]);
        assert_eq!(
            outcome.events,
            vec![CaptureEvent::SignalLost, CaptureEvent::SignalRestored]
        );
    }

    #[test]
    fn a_lost_device_ends_the_loop_with_one_event() {
        let outcome = play(vec![Step::Frame(1), Step::AcquireDeviceLost], &FAST);
        assert_eq!(outcome.exit, Exit::DeviceLost);
        assert_eq!(outcome.pts, vec![1]);
        assert_eq!(outcome.events, vec![CaptureEvent::DeviceLost]);

        let outcome = play(
            vec![Step::AccessLost, Step::ReopenNotNow, Step::ReopenDeviceLost],
            &FAST,
        );
        assert_eq!(outcome.exit, Exit::DeviceLost);
        assert_eq!(
            outcome.events,
            vec![CaptureEvent::SignalLost, CaptureEvent::DeviceLost]
        );
    }

    #[test]
    fn other_failures_recreate_the_duplication_after_a_delay() {
        let outcome = play(vec![Step::Failed, Step::ReopenOk, Step::Frame(5)], &FAST);
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.pts, vec![5]);
        assert_eq!(outcome.shared.stats.failures(), 1);
        assert_eq!(outcome.log, vec!["acquire", "release", "reopen", "acquire"]);
    }

    #[test]
    fn a_stop_during_recovery_ends_the_loop() {
        // The script runs out on the failed re-creation, which asks to stop.
        let outcome = play(vec![Step::AccessLost, Step::ReopenNotNow], &FAST);
        assert_eq!(outcome.exit, Exit::Stopped);
        assert_eq!(outcome.events, vec![CaptureEvent::SignalLost]);
    }

    #[test]
    fn nothing_is_acquired_before_start() {
        let (frame_tx, _frame_rx) = bounded(1);
        let (event_tx, _event_rx) = bounded(1);
        let shared = Shared {
            descriptor: VideoCaptureSourceDescriptor {
                id: CaptureSourceId::new("windows.display:test"),
                kind: VideoSourceKind::Display,
                display_name: "test".into(),
                native_resolution: None,
                max_frame_rate: None,
                supports_hdr: false,
                has_audio: false,
            },
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            stats: Arc::default(),
            signal_losses: AtomicU64::new(0),
            device_lost_reported: AtomicBool::new(false),
            region: None,
        };
        let (control_tx, control_rx) = unbounded();
        let mut duplicator = Scripted {
            steps: VecDeque::new(),
            stop: control_tx.clone(),
            log: Vec::new(),
            asked: Vec::new(),
        };
        control_tx.send(Control::Stop).unwrap();
        assert_eq!(
            run(&mut duplicator, &control_rx, &shared, &FAST),
            Exit::Stopped
        );
        assert_eq!(duplicator.log, Vec::<&str>::new());
    }

    /// Width, height and the first pixel's (x, y) of a delivered frame.
    fn geometry(frame: &VideoFrame) -> (u32, u32, (u8, u8)) {
        let VideoFrame::Cpu {
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("not a CPU frame");
        };
        assert_eq!(*stride, width * 4);
        (*width, *height, (data[0], data[1]))
    }

    #[test]
    fn a_region_capture_delivers_the_region_and_follows_mode_changes() {
        use openrecord_application::ports::capture::CaptureRegion;

        let region = RegionTracker::new(CaptureRegion::new(4, 2, 8, 6), (16, 12)).unwrap();
        let outcome = play_with_region(
            vec![
                Step::Sized(16, 12),
                // A lower mode: the region is clamped.
                Step::AccessLost,
                Step::ReopenOk,
                Step::Sized(10, 12),
                // Smaller than the region's origin: nothing is delivered.
                Step::Sized(3, 3),
                Step::Sized(4, 2),
                // The first mode again: the whole region comes back.
                Step::Sized(16, 12),
            ],
            &FAST,
            Some(region),
        );
        assert_eq!(outcome.exit, Exit::Stopped);
        let geometry: Vec<_> = outcome.frames.iter().map(geometry).collect();
        assert_eq!(
            geometry,
            vec![(8, 6, (4, 2)), (6, 6, (4, 2)), (8, 6, (4, 2))]
        );
        assert_eq!(
            outcome.events,
            vec![CaptureEvent::SignalLost, CaptureEvent::SignalRestored]
        );
        assert_eq!(outcome.shared.signal_losses.load(Ordering::Relaxed), 1);
    }
}
