//! Windows capture backend: Windows.Graphics.Capture (ADR-0008).
//!
//! Displays are enumerated through GDI and captured with WGC into a
//! free-threaded frame pool. Each frame is copied to the CPU through a
//! staging texture and enqueued with the drop-newest policy shared by
//! every backend. Window capture, game capture and a zero-copy GPU path
//! come later; see ADR-0008.
//!
//! This is the only module of the crate that may use `unsafe`: COM and
//! Direct3D 11 calls require it. Every `unsafe` block states why it is
//! sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod d3d;
mod monitors;
mod session;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use crossbeam_channel::bounded;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureSourceId, PermissionKind, PermissionState,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
    VideoSourceKind,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::{FrameRate, MediaClock};
use windows::core::IInspectable;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

pub use session::{WgcCaptureSession, WgcStats};

use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};
use session::{Shared, FRAME_BUFFERS, PIXEL_FORMAT};

/// Prefix of the source identifiers this backend hands out.
const DISPLAY_ID_PREFIX: &str = "windows.display:";

/// [`VideoCapturePort`] for Windows displays, backed by WGC.
#[derive(Debug, Clone)]
pub struct WindowsCapturePort {
    clock: Arc<dyn MediaClock>,
}

impl WindowsCapturePort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = "windows.wgc";

    /// A port that stamps frames on `clock`.
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self { clock }
    }

    /// Whether this Windows build supports Windows.Graphics.Capture.
    #[must_use]
    pub fn is_supported() -> bool {
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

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

    /// Open `source` and also return its readback statistics.
    /// [`VideoCapturePort::open`] calls this and discards the statistics.
    pub fn open_with_stats(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
    ) -> Result<(VideoCaptureOpenResult, Arc<WgcStats>), CaptureError> {
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        if !Self::is_supported() {
            return Err(CaptureError::UnsupportedConfig(
                "Windows.Graphics.Capture is not supported on this Windows build".into(),
            ));
        }
        let device_name = source
            .id
            .as_str()
            .strip_prefix(DISPLAY_ID_PREFIX)
            .ok_or_else(|| {
                CaptureError::UnsupportedConfig(format!("not a Windows display: {}", source.id))
            })?;
        let monitor = monitors::enumerate()
            .into_iter()
            .find(|monitor| monitor.device_name == device_name)
            .ok_or(CaptureError::SourceClosed)?;

        // WinRT needs an initialized apartment on the calling thread. A
        // thread that is already single-threaded reports RPC_E_CHANGED_MODE,
        // which is fine: the WGC objects are agile.
        // SAFETY: RoInitialize has no preconditions; it is balanced by the
        // process exit, as for any long-lived WinRT client thread.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };

        let open = || -> windows::core::Result<_> {
            let gpu = d3d::create_device()?;
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            // SAFETY: `monitor.handle` comes from EnumDisplayMonitors and the
            // display was still attached a moment ago; WGC reports an error
            // if it is not.
            let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(monitor.handle)? };
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &gpu.winrt,
                PIXEL_FORMAT,
                FRAME_BUFFERS,
                size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(config.capture_cursor)?;
            Ok((gpu, item, size, pool, session))
        };
        let (gpu, item, size, pool, session) = open().map_err(|error| backend_error(&error))?;

        // Cap the delivery rate where the OS supports it (Windows 11 24H2
        // and later); older builds ignore the request and deliver on
        // every change.
        if let Some(interval) = config.frame_rate.frame_duration() {
            let ticks_100ns = i64::try_from(interval.as_nanos() / 100).unwrap_or(i64::MAX);
            let _ = session.SetMinUpdateInterval(TimeSpan {
                duration: ticks_100ns,
            });
        }

        let (frame_tx, frame_rx) = bounded(config.frame_queue_capacity);
        let (event_tx, event_rx) = bounded(config.event_queue_capacity);
        let stats = Arc::new(WgcStats::default());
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
            gpu: Mutex::new(d3d::GpuContext::new(gpu)),
            pool_size: Mutex::new(size),
            qpc_offset_nanos,
            stats: Arc::clone(&stats),
        });

        let on_frame = Arc::clone(&shared);
        let frame_token = pool
            .FrameArrived(
                &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                    move |pool, _| {
                        if let Ok(pool) = pool.ok() {
                            on_frame.on_frame_arrived(pool);
                        }
                        Ok(())
                    },
                ),
            )
            .map_err(|error| backend_error(&error))?;
        let on_closed = Arc::clone(&shared);
        let closed_token = item
            .Closed(
                &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
                    on_closed.emit(CaptureEvent::SourceClosed);
                    Ok(())
                }),
            )
            .map_err(|error| backend_error(&error))?;

        let session = WgcCaptureSession {
            shared,
            item,
            pool,
            session,
            frame_token,
            closed_token,
        };
        let opened = VideoCaptureOpenResult {
            session: Box::new(session),
            frames: frame_rx,
            events: event_rx,
        };
        Ok((opened, stats))
    }
}

#[async_trait]
impl VideoCapturePort for WindowsCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Ok(Self::descriptors())
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        // Desktop apps need no consent prompt for display capture; WGC
        // availability is the only gate. Other kinds are not handled here.
        Ok(match kind {
            PermissionKind::ScreenCapture if Self::is_supported() => PermissionState::Granted,
            PermissionKind::ScreenCapture => PermissionState::Denied,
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

/// Map a Windows error into the port's error type.
fn backend_error(error: &windows::core::Error) -> CaptureError {
    CaptureError::BackendError {
        backend: WindowsCapturePort::BACKEND.into(),
        message: error.to_string(),
    }
}

/// Current QPC time in nanoseconds, the clock WGC frame times use.
fn qpc_nanos() -> i64 {
    let mut counter = 0_i64;
    let mut frequency = 0_i64;
    // SAFETY: both pointers are valid for writes; these calls cannot fail on
    // Windows XP and later.
    unsafe {
        let _ = QueryPerformanceCounter(&raw mut counter);
        let _ = QueryPerformanceFrequency(&raw mut frequency);
    }
    let nanos = i128::from(counter) * 1_000_000_000 / i128::from(frequency.max(1));
    i64::try_from(nanos).unwrap_or(i64::MAX)
}
