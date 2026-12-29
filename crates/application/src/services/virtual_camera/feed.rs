//! The virtual camera's feed (ADR-0180, TASK.md 7.9g): the program
//! composed for the camera at the size and rate the application watching
//! it asked for, and handed to [`VirtualCameraPort::push_frame`].
//!
//! [`CameraFeed`] runs a thread between [`CameraFeed::start`] and
//! [`CameraFeed::stop`]. Every [`FeedTiming::poll`] it reads
//! [`VirtualCameraPort::feed_format`]:
//!
//! - `None` (no application watches, or the camera stopped): no canvas is
//!   open, so the program costs nothing for the camera;
//! - a format: a program canvas (a [`VideoCapturePort`] with one source,
//!   made by a [`CameraCanvas`]) is opened at that size and rate, and each
//!   of its frames is pushed to the camera. A new format closes it and
//!   opens another.
//!
//! A canvas that cannot be opened, that ends, or that sends no frame for
//! a while (its graphics device was reset, so nothing composes on it any
//! more) is reported in the status and tried again after
//! [`FeedTiming::retry`], on whatever a new canvas is made with. The feed never
//! waits for the camera: `push_frame` only offers the frame to the
//! camera's writer, which drops it when busy.
//!
//! [`FedVirtualCamera`] is the camera with its feed: starting the camera
//! starts the feed, stopping it stops the feed first.

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender, TryRecvError};
use futures::executor::block_on;
use openrecord_media_core::VideoFrame;
use tracing::{error, info, warn};

use crate::errors::ApplicationError;
use crate::ports::capture::{
    CaptureError, CapturedVideoFrame, VideoCaptureConfig, VideoCapturePort, VideoCaptureSession,
};
use crate::ports::virtual_camera::{
    CameraFeedFormat, CameraName, VirtualCameraPort, VirtualCameraStatus,
};

/// Makes the program canvas the camera is fed from, at a size and rate:
/// a [`VideoCapturePort`] whose first source is the composed program
/// (`ProgramCanvas` in the app). Called on the feed's thread.
pub type CameraCanvas =
    Arc<dyn Fn(CameraFeedFormat) -> Result<Arc<dyn VideoCapturePort>, String> + Send + Sync>;

/// Said when the canvas stopped sending frames on its own.
pub const CANVAS_ENDED: &str = "The program stopped sending pictures to the camera.";

/// Said when the canvas could not be read, for a reason that is only
/// logged.
const NO_PICTURE: &str = "The program has no picture for the camera.";

/// What the feed does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedStatus {
    /// Not running.
    Stopped,
    /// Running, but no application watches the camera: nothing is
    /// composed for it.
    Idle,
    /// Composing the program for the camera.
    Feeding {
        /// The size and rate composed.
        format: CameraFeedFormat,
    },
    /// The program could not be composed for the camera; it is tried
    /// again shortly.
    Failed {
        /// Why, in one sentence for the user.
        reason: String,
    },
}

/// How often the feed looks at the camera's format, and how long it
/// waits before opening a canvas that failed again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeedTiming {
    /// How often the format is read.
    pub poll: Duration,
    /// How long a failed or ended canvas waits before it is opened again.
    pub retry: Duration,
}

impl FeedTiming {
    /// A quarter of a second, and two seconds.
    pub const DEFAULT: Self = Self {
        poll: Duration::from_millis(250),
        retry: Duration::from_secs(2),
    };
}

/// How long an open canvas may send no frame before it is made again. A
/// canvas sends one per slot, a still scene included, and waits a few
/// seconds at most for its first.
const DEFAULT_SILENCE: Duration = Duration::from_secs(10);

/// Slots an open canvas may miss in a row, whatever the rate.
const SILENT_SLOTS: u32 = 4;

/// Frames in flight between the canvas and the feed: the newest is
/// wanted, so the canvas drops frames rather than queue them.
const QUEUE: usize = 2;

/// What the feed thread and its owner share.
#[derive(Debug)]
struct Shared {
    status: Mutex<FeedStatus>,
    /// Why the last canvas failed, until a frame of another reaches the
    /// camera or nobody watches it.
    problem: Mutex<Option<String>>,
    sent: AtomicU64,
    refused: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn set(&self, status: FeedStatus) {
        if matches!(status, FeedStatus::Stopped | FeedStatus::Idle) {
            *lock(&self.problem) = None;
        }
        *lock(&self.status) = status;
    }

    fn fail(&self, reason: String) {
        *lock(&self.problem) = Some(reason.clone());
        self.set(FeedStatus::Failed { reason });
    }
}

/// The program fed to a virtual camera, on a thread of its own.
pub struct CameraFeed {
    camera: Arc<dyn VirtualCameraPort>,
    canvas: CameraCanvas,
    timing: FeedTiming,
    silence: Duration,
    shared: Arc<Shared>,
    /// The thread, and the sender whose drop stops it.
    worker: Mutex<Option<(Sender<()>, JoinHandle<()>)>>,
}

impl fmt::Debug for CameraFeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CameraFeed")
            .field("timing", &self.timing)
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl CameraFeed {
    /// A stopped feed of `camera`, composing with `canvas`.
    pub fn new(camera: Arc<dyn VirtualCameraPort>, canvas: CameraCanvas) -> Self {
        Self {
            camera,
            canvas,
            timing: FeedTiming::DEFAULT,
            silence: DEFAULT_SILENCE,
            shared: Arc::new(Shared {
                status: Mutex::new(FeedStatus::Stopped),
                problem: Mutex::new(None),
                sent: AtomicU64::new(0),
                refused: AtomicU64::new(0),
            }),
            worker: Mutex::new(None),
        }
    }

    /// The same feed with other timings.
    #[must_use]
    pub fn with_timing(mut self, timing: FeedTiming) -> Self {
        self.timing = timing;
        self
    }

    /// The same feed, making a canvas that sent no frame for `silence`
    /// again (never sooner than a few frames of its rate).
    #[must_use]
    pub fn with_silence_limit(mut self, silence: Duration) -> Self {
        self.silence = silence;
        self
    }

    /// Start the feed's thread. Starting a running feed does nothing.
    ///
    /// # Errors
    ///
    /// The thread could not be started.
    pub fn start(&self) -> Result<(), ApplicationError> {
        let mut worker = lock(&self.worker);
        if worker.is_some() {
            return Ok(());
        }
        let (stop, stopped) = bounded::<()>(0);
        let runner = Runner {
            camera: Arc::clone(&self.camera),
            canvas: Arc::clone(&self.canvas),
            timing: self.timing,
            silence: self.silence,
            shared: Arc::clone(&self.shared),
            open: None,
            retry: None,
            warned_push: false,
            failed: false,
        };
        self.shared.set(FeedStatus::Idle);
        let thread = std::thread::Builder::new()
            .name("openrecord-camera-feed".into())
            .spawn(move || runner.run(&stopped))
            .map_err(|error| {
                self.shared.set(FeedStatus::Stopped);
                ApplicationError::Adapter(format!("virtual camera feed: {error}"))
            })?;
        *worker = Some((stop, thread));
        info!("the virtual camera feed started");
        Ok(())
    }

    /// Stop the feed: its canvas is closed when this returns. Stopping a
    /// stopped feed does nothing.
    pub fn stop(&self) {
        let worker = lock(&self.worker).take();
        if let Some((stop, thread)) = worker {
            drop(stop);
            if thread.join().is_err() {
                error!("the virtual camera feed panicked");
            }
            self.shared.set(FeedStatus::Stopped);
            info!(
                sent = self.frames_sent(),
                refused = self.frames_refused(),
                "the virtual camera feed stopped"
            );
        }
    }

    /// What the feed does now.
    #[must_use]
    pub fn status(&self) -> FeedStatus {
        lock(&self.shared.status).clone()
    }

    /// Why the watched camera gets no frame, for the user: what the last
    /// canvas failed for. It stays while another one is tried, until that
    /// one's first frame, so that it does not come and go with each try.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        lock(&self.shared.problem).clone()
    }

    /// Program frames handed to the camera since the feed was made.
    #[must_use]
    pub fn frames_sent(&self) -> u64 {
        self.shared.sent.load(Ordering::Relaxed)
    }

    /// Program frames the camera refused since the feed was made.
    #[must_use]
    pub fn frames_refused(&self) -> u64 {
        self.shared.refused.load(Ordering::Relaxed)
    }
}

impl Drop for CameraFeed {
    fn drop(&mut self) {
        self.stop();
    }
}

/// An open canvas.
struct Open {
    format: CameraFeedFormat,
    /// Kept alive while its session runs.
    _port: Arc<dyn VideoCapturePort>,
    session: Box<dyn VideoCaptureSession>,
    frames: Receiver<CapturedVideoFrame>,
    /// When it last sent a frame, or was opened.
    heard: Instant,
}

impl Open {
    /// Whether it sent nothing for `silence`, and for a few slots.
    fn is_silent(&self, silence: Duration) -> bool {
        let rate = self.format.frame_rate;
        let slots =
            Duration::from_secs(u64::from(rate.den) * u64::from(SILENT_SLOTS)) / rate.num.max(1);
        self.heard.elapsed() >= silence.max(slots)
    }

    fn close(mut self) {
        if let Err(error) = self.session.stop() {
            warn!(%error, "the camera's canvas did not stop cleanly");
        }
    }
}

/// The feed thread's state.
struct Runner {
    camera: Arc<dyn VirtualCameraPort>,
    canvas: CameraCanvas,
    timing: FeedTiming,
    silence: Duration,
    shared: Arc<Shared>,
    open: Option<Open>,
    /// The format that failed and when it may be tried again.
    retry: Option<(CameraFeedFormat, Instant)>,
    /// Whether a refused frame was logged since the canvas opened.
    warned_push: bool,
    /// Whether a canvas failed since the last frame handed over.
    failed: bool,
}

impl Runner {
    fn run(mut self, stop: &Receiver<()>) {
        loop {
            self.follow(self.camera.feed_format());
            let until = Instant::now() + self.timing.poll;
            if !self.pump(stop, until) {
                break;
            }
        }
        if let Some(open) = self.open.take() {
            open.close();
        }
    }

    /// Open, close or keep the canvas so that it composes `wanted`.
    fn follow(&mut self, wanted: Option<CameraFeedFormat>) {
        if self.open.as_ref().map(|open| open.format) != wanted {
            if let Some(open) = self.open.take() {
                info!("the virtual camera's canvas closed");
                open.close();
            }
        }
        let Some(format) = wanted else {
            self.retry = None;
            self.shared.set(FeedStatus::Idle);
            return;
        };
        if self.open.is_some() {
            return;
        }
        if let Some((failed, at)) = self.retry {
            if failed == format && Instant::now() < at {
                return;
            }
        }
        match self.open_canvas(format) {
            Ok(open) => {
                info!(
                    width = format.width,
                    height = format.height,
                    fps_num = format.frame_rate.num,
                    fps_den = format.frame_rate.den,
                    "the virtual camera's canvas opened"
                );
                self.open = Some(open);
                self.retry = None;
                self.warned_push = false;
                self.shared.set(FeedStatus::Feeding { format });
            }
            Err(reason) => {
                warn!(%reason, "the virtual camera's canvas did not open");
                self.fail(format, reason);
            }
        }
    }

    fn fail(&mut self, format: CameraFeedFormat, reason: String) {
        self.retry = Some((format, Instant::now() + self.timing.retry));
        self.failed = true;
        self.shared.fail(reason);
    }

    fn open_canvas(&self, format: CameraFeedFormat) -> Result<Open, String> {
        if format.width == 0 || format.height == 0 || !format.frame_rate.is_valid() {
            return Err("The camera asked for a picture with no size or rate.".to_owned());
        }
        let port = (self.canvas)(format)?;
        let source = block_on(port.enumerate())
            .map_err(|error| no_picture(&error))?
            .into_iter()
            .next()
            .ok_or_else(|| NO_PICTURE.to_owned())?;
        let config = VideoCaptureConfig {
            frame_rate: format.frame_rate,
            capture_cursor: false,
            frame_queue_capacity: QUEUE,
            ..VideoCaptureConfig::default()
        };
        let mut opened = block_on(port.open(&source, config)).map_err(|error| match error {
            // What the canvas says of itself, which is for the user.
            CaptureError::InitializationFailed(reason) => reason,
            error => no_picture(&error),
        })?;
        opened.session.start().map_err(|error| no_picture(&error))?;
        Ok(Open {
            format,
            _port: port,
            session: opened.session,
            frames: opened.frames,
            heard: Instant::now(),
        })
    }

    /// Hand the canvas's frames to the camera until `until`. `false` once
    /// the feed is told to stop.
    fn pump(&mut self, stop: &Receiver<()>, until: Instant) -> bool {
        loop {
            match stop.try_recv() {
                Err(TryRecvError::Empty) => {}
                Ok(()) | Err(TryRecvError::Disconnected) => return false,
            }
            let left = until.saturating_duration_since(Instant::now());
            let Some(open) = &mut self.open else {
                return !matches!(
                    stop.recv_timeout(left),
                    Ok(()) | Err(RecvTimeoutError::Disconnected)
                );
            };
            if left.is_zero() {
                return true;
            }
            // Wakes for a frame, or within a few milliseconds of a stop.
            let wait = left.min(STOP_CHECK);
            match open.frames.recv_timeout(wait) {
                Ok(captured) => {
                    open.heard = Instant::now();
                    self.push(&captured.frame);
                }
                Err(RecvTimeoutError::Timeout) => {
                    if open.is_silent(self.silence) {
                        warn!("the virtual camera's canvas sends no frame");
                        self.end();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    warn!("the virtual camera's canvas ended");
                    self.end();
                }
            }
        }
    }

    /// Close a canvas that sends nothing any more and say so; another one
    /// is made after the retry time.
    fn end(&mut self) {
        if let Some(open) = self.open.take() {
            let format = open.format;
            open.close();
            self.fail(format, CANVAS_ENDED.to_owned());
        }
    }

    fn push(&mut self, frame: &VideoFrame) {
        match self.camera.push_frame(frame) {
            Ok(()) => {
                self.shared.sent.fetch_add(1, Ordering::Relaxed);
                if self.failed {
                    self.failed = false;
                    *lock(&self.shared.problem) = None;
                }
            }
            Err(error) => {
                self.shared.refused.fetch_add(1, Ordering::Relaxed);
                if !self.warned_push {
                    warn!(%error, "the virtual camera refused a program frame");
                    self.warned_push = true;
                }
            }
        }
    }
}

/// What the user is told of `error`, whose own words are only logged.
fn no_picture(error: &dyn fmt::Display) -> String {
    warn!(%error, "the camera's canvas could not be read");
    NO_PICTURE.to_owned()
}

/// Longest the feed waits for a frame before it looks for a stop.
const STOP_CHECK: Duration = Duration::from_millis(20);

/// A virtual camera fed with the program: starting it starts its
/// [`CameraFeed`], stopping it stops the feed first. Everything else is
/// the camera's own.
pub struct FedVirtualCamera {
    camera: Arc<dyn VirtualCameraPort>,
    feed: CameraFeed,
}

impl fmt::Debug for FedVirtualCamera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FedVirtualCamera")
            .field("feed", &self.feed)
            .finish_non_exhaustive()
    }
}

impl FedVirtualCamera {
    /// `camera`, fed from the canvases `canvas` makes.
    pub fn new(camera: Arc<dyn VirtualCameraPort>, canvas: CameraCanvas) -> Self {
        Self::with_feed(Arc::clone(&camera), CameraFeed::new(camera, canvas))
    }

    /// `camera` with `feed`, which must feed `camera`.
    pub fn with_feed(camera: Arc<dyn VirtualCameraPort>, feed: CameraFeed) -> Self {
        Self { camera, feed }
    }

    /// The feed, for its status.
    #[must_use]
    pub fn feed(&self) -> &CameraFeed {
        &self.feed
    }
}

impl VirtualCameraPort for FedVirtualCamera {
    fn status(&self) -> VirtualCameraStatus {
        self.camera.status()
    }

    fn start(&self, name: &CameraName) -> Result<(), ApplicationError> {
        self.camera.start(name)?;
        if let Err(error) = self.feed.start() {
            // A camera nobody feeds shows its placeholder: stop it rather
            // than leave it running without the program.
            if let Err(stop) = self.camera.stop() {
                warn!(%stop, "the virtual camera did not stop");
            }
            return Err(error);
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        self.feed.stop();
        self.camera.stop()
    }

    fn list(&self, name: &CameraName) -> Result<bool, ApplicationError> {
        self.camera.list(name)
    }

    fn forget(&self) -> Result<bool, ApplicationError> {
        self.feed.stop();
        self.camera.forget()
    }

    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
        self.camera.push_frame(frame)
    }

    fn feed_format(&self) -> Option<CameraFeedFormat> {
        self.camera.feed_format()
    }

    fn problem(&self) -> Option<String> {
        self.feed.problem()
    }
}

#[cfg(test)]
mod tests;
