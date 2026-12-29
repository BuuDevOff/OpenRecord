//! DXGI Desktop Duplication: the display capture fallback for Windows
//! builds without Windows.Graphics.Capture (ADR-0008).
//!
//! [`DxgiDuplicationPort`] captures the same `windows.display:` sources as
//! [`WindowsCapturePort`], in the same order, so a caller can switch
//! between the two without translating ids. [`display_capture_port`] picks
//! WGC when the OS supports it and duplication otherwise.
//!
//! Each session runs one thread that owns the DXGI factory, a Direct3D 11
//! device on the adapter that drives the display, and the duplication.
//! It waits for frames with a short timeout (a timeout is no new frame),
//! copies each new desktop image, at most two a frame of the rate asked for,
//! to the CPU through a staging texture and
//! delivers it as `VideoFrame::Cpu` (BGRA, the GPU row pitch kept) with the
//! drop-newest policy of every backend (ADR-0006). `DXGI_ERROR_ACCESS_LOST`
//! (mode change, secure desktop, full-screen exclusive application)
//! re-creates the duplication; while it cannot be re-created the session
//! reports `SignalLost`, then `SignalRestored`.
//!
//! Duplication leaves the pointer out of the desktop image; when the
//! session's `capture_cursor` asks for it, its shape is drawn into each
//! frame where the pointer is, and a move of the pointer alone delivers
//! the last desktop image again with the pointer redrawn (ADR-0140).
//!
//! Not covered yet: rotated displays are delivered unrotated, and there is
//! no zero-copy GPU delivery or HDR format.

mod output;
mod pointer;
mod pump;

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::{bounded, unbounded, Sender};
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureRegion, CaptureSourceId, DisplayLayout, PermissionKind,
    PermissionState, RegionCapturePort, VideoCaptureConfig, VideoCaptureMetricsSnapshot,
    VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSession, VideoCaptureSourceDescriptor,
    VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_gpu::{TransferCounters, TransferStats};
use openrecord_media_core::{FrameRate, MediaClock};
use tracing::info;

use super::{displays, monitors, qpc_nanos, shortest_wait, WindowsCapturePort, DISPLAY_ID_PREFIX};
use crate::region::RegionTracker;
use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};
use output::DesktopDuplicator;
use pump::{Control, ReopenError, Shared, Timing};

/// The Windows display capture port: WGC when this Windows build supports
/// it, DXGI Desktop Duplication otherwise.
#[must_use]
pub fn display_capture_port(clock: Arc<dyn MediaClock>) -> Arc<dyn VideoCapturePort> {
    if WindowsCapturePort::is_supported() {
        Arc::new(WindowsCapturePort::new(clock))
    } else {
        Arc::new(DxgiDuplicationPort::new(clock))
    }
}

/// [`VideoCapturePort`] for Windows displays, backed by DXGI Desktop
/// Duplication.
#[derive(Debug, Clone)]
pub struct DxgiDuplicationPort {
    clock: Arc<dyn MediaClock>,
}

impl DxgiDuplicationPort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = "windows.dxgi-duplication";

    /// A port that stamps frames on `clock` and copies them to the CPU
    /// (`VideoFrame::Cpu`, BGRA, the GPU row pitch kept).
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self { clock }
    }

    /// Every attached display, primary first, with the ids WGC uses.
    fn descriptors() -> Vec<VideoCaptureSourceDescriptor> {
        monitors::enumerate()
            .into_iter()
            .map(|monitor| VideoCaptureSourceDescriptor {
                id: CaptureSourceId::new(format!("{DISPLAY_ID_PREFIX}{}", monitor.device_name)),
                kind: VideoSourceKind::Display,
                display_name: format!(
                    "{}{}",
                    monitor.device_name.trim_start_matches(r"\\.\"),
                    if monitor.primary { " (primary)" } else { "" }
                ),
                native_resolution: Some((monitor.width, monitor.height)),
                max_frame_rate: (monitor.refresh_hz > 1).then_some(FrameRate {
                    num: monitor.refresh_hz,
                    den: 1,
                }),
                supports_hdr: false,
                has_audio: false,
            })
            .collect()
    }

    /// Open `source` and also return its per-frame statistics.
    /// [`VideoCapturePort::open`] calls this and discards the statistics.
    ///
    /// The duplication is created before this returns, so an output that
    /// cannot be duplicated fails here; frames are acquired only once the
    /// session starts. The pointer is drawn into the frames when
    /// `capture_cursor` asks for it.
    pub fn open_with_stats(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
    ) -> Result<(VideoCaptureOpenResult, Arc<DuplicationStats>), CaptureError> {
        self.open_capture(source, config, None)
    }

    /// Open `source` to deliver only `region` of it, and also return its
    /// statistics (ADR-0107). The region is checked against the display's
    /// current mode; each desktop image is read back whole and cropped on
    /// the CPU. After a mode change the region is clamped to the new
    /// size, and while none of it is left the session delivers nothing
    /// and reports `SignalLost`, then `SignalRestored`. A rotated display
    /// is duplicated unrotated, so its region is clamped to the unrotated
    /// image from the first frame.
    pub fn open_region_with_stats(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<(VideoCaptureOpenResult, Arc<DuplicationStats>), CaptureError> {
        self.open_capture(source, config, Some(region))
    }

    fn open_capture(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
    ) -> Result<(VideoCaptureOpenResult, Arc<DuplicationStats>), CaptureError> {
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        let device_name = source
            .id
            .as_str()
            .strip_prefix(DISPLAY_ID_PREFIX)
            .ok_or_else(|| CaptureError::UnsupportedConfig("not a Windows display".into()))?
            .to_owned();
        let region = match region {
            None => None,
            Some(region) => {
                let monitor = monitors::enumerate()
                    .into_iter()
                    .find(|monitor| monitor.device_name == device_name)
                    .ok_or(CaptureError::SourceClosed)?;
                let tracker = RegionTracker::new(region, (monitor.width, monitor.height))?;
                Some(Mutex::new(tracker))
            }
        };

        let (frame_tx, frame_rx) = bounded(config.frame_queue_capacity);
        let (event_tx, event_rx) = bounded(config.event_queue_capacity);
        let stats = Arc::new(DuplicationStats::default());
        let qpc_offset_nanos = self
            .clock
            .now()
            .as_nanos()
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?
            .saturating_sub(qpc_nanos());
        let shared = Arc::new(Shared {
            descriptor: source.clone(),
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            stats: Arc::clone(&stats),
            signal_losses: AtomicU64::new(0),
            device_lost_reported: AtomicBool::new(false),
            region,
        });

        // DXGI and Direct3D objects stay on the thread that creates them.
        let (control_tx, control_rx) = unbounded();
        let (setup_tx, setup_rx) = bounded(1);
        let thread_shared = Arc::clone(&shared);
        let thread_stats = Arc::clone(&stats);
        let draw_pointer = config.capture_cursor;
        // As Windows.Graphics.Capture is asked to (ADR-0359).
        let timing = Timing {
            between_frames: shortest_wait(config.frame_rate).unwrap_or_default(),
            ..Timing::DEFAULT
        };
        let thread = std::thread::Builder::new()
            .name("openrecord-dxgi-duplication".into())
            .spawn(move || {
                let mut duplicator = DesktopDuplicator::new(
                    device_name,
                    qpc_offset_nanos,
                    thread_stats,
                    draw_pointer,
                );
                let opened = pump::Duplicator::reopen(&mut duplicator);
                let failed = opened.is_err();
                let _ = setup_tx.send(opened);
                if failed {
                    return;
                }
                let exit = pump::run(&mut duplicator, &control_rx, &thread_shared, &timing);
                info!(?exit, "desktop duplication thread ended");
            })
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        match setup_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                let _ = thread.join();
                return Err(open_error(error));
            }
            Err(_) => {
                let _ = thread.join();
                return Err(CaptureError::InitializationFailed(
                    "the desktop duplication thread ended during setup".into(),
                ));
            }
        }

        let session = DxgiDuplicationSession {
            shared,
            control: control_tx,
            thread: Some(thread),
        };
        let opened = VideoCaptureOpenResult {
            session: Box::new(session),
            frames: frame_rx,
            events: event_rx,
        };
        Ok((opened, stats))
    }
}

/// Map a failure to create the first duplication into the port's error.
fn open_error(error: ReopenError) -> CaptureError {
    match error {
        ReopenError::OutputMissing => CaptureError::SourceClosed,
        ReopenError::DeviceLost(_) => CaptureError::DeviceLost { recoverable: true },
        ReopenError::NotNow(message) => CaptureError::BackendError {
            backend: DxgiDuplicationPort::BACKEND.into(),
            message,
        },
    }
}

#[async_trait]
impl VideoCapturePort for DxgiDuplicationPort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(Self::descriptors())
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        // Desktop duplication needs no consent prompt on Windows 8 and
        // later. Other kinds are not handled here.
        Ok(match kind {
            PermissionKind::ScreenCapture => PermissionState::Granted,
            _ => PermissionState::NotDetermined,
        })
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_with_stats(source, &config)
            .map(|(opened, _stats)| opened)
    }
}

#[async_trait]
impl RegionCapturePort for DxgiDuplicationPort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(displays::layout(&monitors::enumerate()))
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_region_with_stats(source, &config, region)
            .map(|(opened, _stats)| opened)
    }
}

/// Counters of one duplication session, for diagnostics and the live
/// tests.
#[derive(Debug, Default)]
pub struct DuplicationStats {
    acquired: AtomicU64,
    timeouts: AtomicU64,
    pointer_only: AtomicU64,
    pointer_frames: AtomicU64,
    access_lost: AtomicU64,
    failures: AtomicU64,
    reopened: AtomicU64,
    frames_read: AtomicU64,
    readback_nanos_total: AtomicU64,
    readback_nanos_max: AtomicU64,
    transfers: TransferCounters,
}

impl DuplicationStats {
    /// Frames acquired from the duplication, pointer-only updates included.
    pub fn acquired(&self) -> u64 {
        self.acquired.load(Ordering::Relaxed)
    }

    /// Waits that ended without a new frame.
    pub fn timeouts(&self) -> u64 {
        self.timeouts.load(Ordering::Relaxed)
    }

    /// Acquired frames in which only the pointer changed. They deliver
    /// nothing unless the pointer is drawn (see [`Self::pointer_frames`]).
    pub fn pointer_only(&self) -> u64 {
        self.pointer_only.load(Ordering::Relaxed)
    }

    /// Frames delivered because only the drawn pointer changed: the last
    /// desktop image again, read from the staging texture, with the
    /// pointer redrawn. Each counts as a readback.
    pub fn pointer_frames(&self) -> u64 {
        self.pointer_frames.load(Ordering::Relaxed)
    }

    /// Times the duplication reported `DXGI_ERROR_ACCESS_LOST`.
    pub fn access_lost(&self) -> u64 {
        self.access_lost.load(Ordering::Relaxed)
    }

    /// Acquisitions that failed for another reason than a lost access or
    /// device.
    pub fn failures(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }

    /// Times the duplication was re-created after it was lost.
    pub fn reopened(&self) -> u64 {
        self.reopened.load(Ordering::Relaxed)
    }

    /// Desktop images copied to the CPU.
    pub fn frames_read(&self) -> u64 {
        self.frames_read.load(Ordering::Relaxed)
    }

    /// Mean time to copy one desktop image to the CPU, if any was read.
    pub fn mean_readback(&self) -> Option<Duration> {
        let frames = self.frames_read();
        (frames > 0).then(|| {
            Duration::from_nanos(self.readback_nanos_total.load(Ordering::Relaxed) / frames)
        })
    }

    /// Slowest single readback.
    pub fn max_readback(&self) -> Duration {
        Duration::from_nanos(self.readback_nanos_max.load(Ordering::Relaxed))
    }

    /// What the duplication moved (ADR-0128): one readback per desktop
    /// image, with its bytes (row padding included) and the time it took.
    /// The duplication has no zero-copy path, so this is its whole cost.
    pub fn transfers(&self) -> TransferStats {
        self.transfers.snapshot()
    }

    fn record_readback(&self, elapsed: Duration, bytes: u64) {
        self.transfers.record_readback(bytes, elapsed);
        let nanos = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.frames_read.fetch_add(1, Ordering::Relaxed);
        self.readback_nanos_total
            .fetch_add(nanos, Ordering::Relaxed);
        self.readback_nanos_max.fetch_max(nanos, Ordering::Relaxed);
    }
}

/// A live DXGI duplication of one display.
pub struct DxgiDuplicationSession {
    shared: Arc<Shared>,
    control: Sender<Control>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for DxgiDuplicationSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DxgiDuplicationSession")
            .field("running", &self.thread.is_some())
            .finish_non_exhaustive()
    }
}

impl DxgiDuplicationSession {
    /// End the capture thread and the frame stream, once.
    fn shutdown(&mut self) {
        if !self.shared.lifecycle.stop() {
            return;
        }
        let _ = self.control.send(Control::Stop);
        if let Some(thread) = self.thread.take() {
            // The thread checks for the stop between waits of at most
            // `Timing::DEFAULT.acquire_timeout`.
            let _ = thread.join();
        }
        self.shared.frames.close();
        self.shared.emit(CaptureEvent::Stopped);
        info!("desktop duplication stopped");
    }
}

impl VideoCaptureSession for DxgiDuplicationSession {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.shared.lifecycle.start()? {
            // Started goes out before the thread can report anything.
            self.shared.emit(CaptureEvent::Started);
            if self.control.send(Control::Start).is_err() {
                self.shutdown();
                return Err(CaptureError::InitializationFailed(
                    "the desktop duplication thread is gone".into(),
                ));
            }
            info!("desktop duplication started");
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        self.shutdown();
        Ok(())
    }

    fn descriptor(&self) -> &VideoCaptureSourceDescriptor {
        &self.shared.descriptor
    }

    fn metrics(&self) -> VideoCaptureMetricsSnapshot {
        VideoCaptureMetricsSnapshot {
            frames_delivered: self.shared.frames.delivered(),
            frames_dropped: self.shared.frames.dropped(),
            signal_losses: self.shared.signal_losses.load(Ordering::Relaxed),
        }
    }
}

impl Drop for DxgiDuplicationSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readbacks_count_as_the_duplication_cost() {
        let stats = DuplicationStats::default();
        assert!(stats.transfers().is_zero_copy());
        stats.record_readback(Duration::from_millis(4), 1920 * 4 * 1080);
        stats.record_readback(Duration::from_millis(6), 1920 * 4 * 1080);
        let transfers = stats.transfers();
        assert_eq!(transfers.readbacks, 2);
        assert_eq!(transfers.readback_bytes, 2 * 1920 * 4 * 1080);
        assert_eq!(transfers.readback_time, Duration::from_millis(10));
        assert_eq!(
            transfers.per_frame(stats.frames_read()).unwrap().cpu_time,
            Duration::from_millis(5)
        );
        assert_eq!(stats.mean_readback(), Some(Duration::from_millis(5)));
    }

    #[test]
    fn first_open_failures_map_to_port_errors() {
        assert!(matches!(
            open_error(ReopenError::OutputMissing),
            CaptureError::SourceClosed
        ));
        assert!(matches!(
            open_error(ReopenError::DeviceLost("removed".into())),
            CaptureError::DeviceLost { recoverable: true }
        ));
        match open_error(ReopenError::NotNow("access denied".into())) {
            CaptureError::BackendError { backend, .. } => {
                assert_eq!(backend, DxgiDuplicationPort::BACKEND);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
