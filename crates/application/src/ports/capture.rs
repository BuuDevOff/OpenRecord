//! Capture port.
//!
//! Defines the trait boundary between the application layer and the
//! capture adapter crates. See `docs/adr/0006-capture-abstraction.md`.
//!
//! The port is split into two parallel trait families — video and
//! audio — because their descriptors, configs and event semantics
//! differ, but the lifecycle shape is identical: an async factory
//! enumerates sources and opens sessions; sessions are sync producers
//! that push `Captured*Frame` into a bounded FIFO and lifecycle
//! signals into an event FIFO.

use async_trait::async_trait;
use crossbeam_channel::Receiver;
use openrecord_media_core::{AudioFrame, FrameRate, Timestamp, VideoFrame};
use thiserror::Error;

use crate::errors::ApplicationError;

mod consent;
pub mod displays;
mod region;

pub use consent::{open_with_consent, permission_for};
pub use displays::{DisplayPictures, NoDisplayPictures, PlacedDisplay};
pub use region::{
    locate_region, CaptureRegion, CaptureRegionError, DesktopRect, DisplayLayout, RegionCapturePort,
};

// ---------------------------------------------------------------------------
// Source identifiers and permissions
// ---------------------------------------------------------------------------

/// Opaque, backend-specific identifier of a capture source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CaptureSourceId(pub String);

impl CaptureSourceId {
    /// Build a new identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Return the identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for CaptureSourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// OS permission families relevant to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionKind {
    /// Screen capture of displays, windows or games.
    ScreenCapture,
    /// Access to a camera.
    Camera,
    /// Access to a microphone.
    Microphone,
    /// System audio loopback.
    SystemAudio,
    /// Per-application audio loopback (Windows 10 2004+, macOS 14+).
    ApplicationAudio,
}

/// State of an OS permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionState {
    /// The user has granted the permission to this application.
    Granted,
    /// The user has explicitly refused.
    Denied,
    /// The system has never prompted the user yet.
    NotDetermined,
}

// ---------------------------------------------------------------------------
// Video capture
// ---------------------------------------------------------------------------

/// Kind of video capture source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoSourceKind {
    /// Whole display.
    Display,
    /// Specific window.
    Window,
    /// Specific game process.
    Game,
    /// Camera (built-in or external).
    Camera,
    /// External capture card.
    CaptureCard,
    /// Synthetic source for testing.
    SyntheticTest,
    /// A canvas the scene compositor draws (ADR-0061 section 14).
    Canvas,
}

/// Identifier of the source that follows the full-screen game in front,
/// where a backend has one: a source of kind [`VideoSourceKind::Game`]
/// that names no window, so it outlives every one it shows.
pub const GAME_SOURCE_ID: &str = "game:full-screen";

/// Descriptor of a video capture source.
#[derive(Debug, Clone)]
pub struct VideoCaptureSourceDescriptor {
    /// Opaque identifier.
    pub id: CaptureSourceId,
    /// Kind of source.
    pub kind: VideoSourceKind,
    /// Human-readable name.
    pub display_name: String,
    /// Native resolution if known.
    pub native_resolution: Option<(u32, u32)>,
    /// Maximum supported frame rate if known.
    pub max_frame_rate: Option<FrameRate>,
    /// Whether the source can deliver HDR frames.
    pub supports_hdr: bool,
    /// Whether this source has an accompanying audio stream.
    pub has_audio: bool,
}

/// Configuration for opening a video capture session.
#[derive(Debug, Clone)]
pub struct VideoCaptureConfig {
    /// Desired frame rate. Backends may deliver lower if the source
    /// cannot keep up.
    pub frame_rate: FrameRate,
    /// Whether to capture the mouse cursor.
    pub capture_cursor: bool,
    /// Bounded queue capacity for `CapturedVideoFrame`. Default `3`.
    pub frame_queue_capacity: usize,
    /// Bounded queue capacity for [`CaptureEvent`]. Default `8`.
    pub event_queue_capacity: usize,
}

impl Default for VideoCaptureConfig {
    fn default() -> Self {
        Self {
            frame_rate: FrameRate::FPS_60,
            capture_cursor: true,
            frame_queue_capacity: 3,
            event_queue_capacity: 8,
        }
    }
}

/// A frame as delivered by a video capture session.
#[derive(Debug, Clone)]
pub struct CapturedVideoFrame {
    /// Underlying frame (CPU or GPU).
    pub frame: VideoFrame,
    /// Source identifier.
    pub source: CaptureSourceId,
    /// Timestamp captured at the producer.
    pub capture_pts: Timestamp,
    /// Number of frames discarded by the backend since the previous
    /// accepted frame (full output queue).
    pub dropped_since_last: u32,
}

/// Observable metrics of a running capture session.
#[derive(Debug, Clone, Copy, Default)]
pub struct VideoCaptureMetricsSnapshot {
    /// Frames delivered to the output queue.
    pub frames_delivered: u64,
    /// Frames dropped at the producer because the output queue was full.
    pub frames_dropped: u64,
    /// Count of signal-lost transitions observed.
    pub signal_losses: u64,
}

/// Lifecycle events emitted by a capture session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureEvent {
    /// Capture has started producing frames.
    Started,
    /// Capture has been paused.
    Paused,
    /// Capture has resumed.
    Resumed,
    /// The source stopped delivering frames while remaining open
    /// (HDMI signal drop, camera standby).
    SignalLost,
    /// The source resumed delivering frames after a signal loss.
    SignalRestored,
    /// The underlying device was lost. Recoverability is reported
    /// through the subsequent `Result` on `start` / `open`, not on the
    /// event itself.
    DeviceLost,
    /// The source has been closed by the OS (window closed, camera
    /// unplugged, portal revoked). The session is no longer usable.
    SourceClosed,
    /// Capture has stopped.
    Stopped,
}

/// Receiver side for captured video frames.
pub type VideoFrameReceiver = Receiver<CapturedVideoFrame>;

/// Receiver side for capture lifecycle events.
pub type CaptureEventReceiver = Receiver<CaptureEvent>;

/// Result returned when a video capture session is opened.
#[derive(Debug)]
pub struct VideoCaptureOpenResult {
    /// The session handle.
    pub session: Box<dyn VideoCaptureSession>,
    /// Bounded receiver for captured frames.
    pub frames: VideoFrameReceiver,
    /// Bounded receiver for lifecycle events.
    pub events: CaptureEventReceiver,
}

/// Convenience helpers on top of [`VideoFrameReceiver`].
pub trait VideoFrameReceiverExt {
    /// Drain the queue and return the most recent frame, discarding
    /// any older ones. Returns `None` if the queue was empty.
    fn drain_to_latest(&self) -> Option<CapturedVideoFrame>;
}

impl VideoFrameReceiverExt for VideoFrameReceiver {
    fn drain_to_latest(&self) -> Option<CapturedVideoFrame> {
        let mut latest = None;
        while let Ok(frame) = self.try_recv() {
            latest = Some(frame);
        }
        latest
    }
}

/// A live video capture session.
pub trait VideoCaptureSession: Send + std::fmt::Debug {
    /// Start producing frames.
    fn start(&mut self) -> Result<(), CaptureError>;

    /// Stop producing frames and close the frame stream: its receiver
    /// disconnects once the frames already queued are drained, which is how
    /// downstream stages learn that the input ended. Idempotent.
    fn stop(&mut self) -> Result<(), CaptureError>;

    /// Return the descriptor this session was opened for.
    fn descriptor(&self) -> &VideoCaptureSourceDescriptor;

    /// Snapshot of observable metrics.
    fn metrics(&self) -> VideoCaptureMetricsSnapshot;

    /// Whether the graphics device its frames live on is gone. A session
    /// also says so with [`CaptureEvent::DeviceLost`], but only when a frame
    /// arrives, and none may arrive any more.
    fn is_device_lost(&self) -> bool {
        false
    }
}

/// Why nothing of this desktop can be captured, when `error`, a refusal to
/// list the sources, says so in a sentence for the user: a Linux desktop
/// without what a capture needs.
#[must_use]
pub fn desktop_problem(error: &ApplicationError) -> Option<&str> {
    match error {
        ApplicationError::Adapter(said) if said.starts_with("The screen cannot be captured: ") => {
            Some(said)
        }
        _ => None,
    }
}

/// Video capture factory port.
#[async_trait]
pub trait VideoCapturePort: Send + Sync {
    /// Enumerate every video capture source currently available.
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError>;

    /// Return the OS permission state for `kind`.
    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError>;

    /// Open a capture session on `source` with `config`.
    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError>;
}

/// A port held by several: each of them opens its sessions through it.
#[async_trait]
impl<T: VideoCapturePort + ?Sized> VideoCapturePort for std::sync::Arc<T> {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        (**self).enumerate().await
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        (**self).permission_state(kind).await
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        (**self).open(source, config).await
    }
}

// ---------------------------------------------------------------------------
// Audio capture
// ---------------------------------------------------------------------------

/// Kind of audio capture source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioSourceKind {
    /// Microphone input.
    Microphone,
    /// Whole-system audio loopback.
    SystemLoopback,
    /// Per-application audio loopback.
    Application,
    /// Analog line-in or hardware mixer input.
    LineIn,
}

/// Descriptor of an audio capture source.
#[derive(Debug, Clone)]
pub struct AudioCaptureSourceDescriptor {
    /// Opaque identifier.
    pub id: CaptureSourceId,
    /// Kind of source.
    pub kind: AudioSourceKind,
    /// Human-readable name.
    pub display_name: String,
    /// Native default sample rate in Hertz.
    pub default_sample_rate: u32,
    /// Maximum channel count the source can deliver.
    pub max_channels: u8,
    /// Whether the source can be opened in loopback mode.
    pub supports_loopback: bool,
}

/// Configuration for opening an audio capture session.
#[derive(Debug, Clone)]
pub struct AudioCaptureConfig {
    /// Requested sample rate.
    pub sample_rate: u32,
    /// Requested channel count.
    pub channels: u8,
    /// Bounded queue capacity for frames. Default `8`.
    pub frame_queue_capacity: usize,
    /// Bounded queue capacity for events. Default `8`.
    pub event_queue_capacity: usize,
}

impl Default for AudioCaptureConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            channels: 2,
            frame_queue_capacity: 8,
            event_queue_capacity: 8,
        }
    }
}

/// An audio frame as delivered by a capture session.
#[derive(Debug, Clone)]
pub struct CapturedAudioFrame {
    /// Underlying frame.
    pub frame: AudioFrame,
    /// Source identifier.
    pub source: CaptureSourceId,
    /// Timestamp captured at the producer.
    pub capture_pts: Timestamp,
    /// Number of frames discarded by the backend since the previous
    /// accepted frame.
    pub dropped_since_last: u32,
}

/// Observable metrics of a running audio capture session.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioCaptureMetricsSnapshot {
    /// Frames delivered to the output queue.
    pub frames_delivered: u64,
    /// Frames dropped at the producer because the output queue was full.
    pub frames_dropped: u64,
    /// Count of under-run or drift-reset events observed.
    pub glitches: u64,
}

/// Receiver side for captured audio frames.
pub type AudioFrameReceiver = Receiver<CapturedAudioFrame>;

/// Result returned when an audio capture session is opened.
#[derive(Debug)]
pub struct AudioCaptureOpenResult {
    /// The session handle.
    pub session: Box<dyn AudioCaptureSession>,
    /// Bounded receiver for captured frames.
    pub frames: AudioFrameReceiver,
    /// Bounded receiver for lifecycle events.
    pub events: CaptureEventReceiver,
}

/// A live audio capture session.
pub trait AudioCaptureSession: Send + std::fmt::Debug {
    /// Start producing frames.
    fn start(&mut self) -> Result<(), CaptureError>;

    /// Stop producing frames and close the frame stream: its receiver
    /// disconnects once the frames already queued are drained. Idempotent.
    fn stop(&mut self) -> Result<(), CaptureError>;

    /// Return the descriptor this session was opened for.
    fn descriptor(&self) -> &AudioCaptureSourceDescriptor;

    /// Snapshot of observable metrics.
    fn metrics(&self) -> AudioCaptureMetricsSnapshot;
}

/// Audio capture factory port.
#[async_trait]
pub trait AudioCapturePort: Send + Sync {
    /// Enumerate every audio capture source currently available.
    async fn enumerate(&self) -> Result<Vec<AudioCaptureSourceDescriptor>, ApplicationError>;

    /// Return the OS permission state for `kind`.
    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError>;

    /// Open a capture session on `source` with `config`.
    async fn open(
        &self,
        source: &AudioCaptureSourceDescriptor,
        config: AudioCaptureConfig,
    ) -> Result<AudioCaptureOpenResult, CaptureError>;
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Errors raised by capture backends.
#[derive(Debug, Clone, Error)]
pub enum CaptureError {
    /// The OS has not granted the permission needed to capture.
    #[error("permission denied: {0:?}")]
    PermissionDenied(PermissionKind),

    /// The system refuses to capture this window, which is open, though it
    /// captures others: Windows Server 2025 does so for a window that is
    /// never activated, as some overlays and on-screen keyboards are.
    #[error("the system refuses to capture this window")]
    WindowRefused,

    /// The caller asked for a combination the backend declines.
    #[error("unsupported capture config: {0}")]
    UnsupportedConfig(String),

    /// Backend-specific initialisation failed.
    #[error("capture init failed: {0}")]
    InitializationFailed(String),

    /// The underlying device was lost. Carries a hint about whether a
    /// transparent reopen is worth attempting.
    #[error("device lost (recoverable={recoverable})")]
    DeviceLost {
        /// Whether orchestration should attempt one transparent reopen.
        recoverable: bool,
    },

    /// The source has been closed or disappeared (window closed, camera
    /// unplugged, portal revoked).
    #[error("source closed")]
    SourceClosed,

    /// Any other backend error.
    #[error("backend {backend} failed: {message}")]
    BackendError {
        /// Backend identifier.
        backend: String,
        /// Error message from the backend.
        message: String,
    },
}
