//! Windows capture backend: Windows.Graphics.Capture (ADR-0008).
//!
//! Displays are enumerated through GDI, top-level windows through
//! `EnumWindows`, and either is captured with WGC into a free-threaded
//! frame pool. Each frame is then delivered one of two ways,
//! chosen when the port is built, and enqueued with the drop-newest policy
//! shared by every backend:
//!
//! - [`WindowsCapturePort::new`]: copied to the CPU through a staging
//!   texture, as `VideoFrame::Cpu` (ADR-0008). Runs on any device the
//!   session creates for itself.
//! - [`WindowsCapturePort::with_gpu`]: copied once on the GPU into a pooled
//!   texture of a shared `openrecord_gpu` device, as `VideoFrame::Gpu`,
//!   without any readback (ADR-0017).
//! - [`WindowsCapturePort::on_shared_device`]: the same on the device the
//!   process shares, for the previews (ADR-0355).
//!
//! The desktop of a display in HDR is captured in half floats and brought
//! down to 8-bit SDR on either path (`hdr_display`, ADR-0303).
//!
//! A captured window that closes, or whose process exits, ends the capture
//! with `CaptureEvent::SourceClosed`, as a display that is detached does:
//! WGC's `Closed` event does not fire for every window, so a window session
//! also watches its window (see `window_watch`).
//! Window titles are user content: they become the descriptors' display
//! names and are never logged or put in errors.
//!
//! One more source follows the full-screen game in front (`game`).
//!
//! This is the only module of the crate that may use `unsafe`: COM and
//! Direct3D 11 calls require it. Every `unsafe` block states why it is
//! sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod capabilities;
mod d3d;
pub mod device_capture;
mod displays;
pub mod duplication;
mod front_program;
mod game;
mod gpu_delivery;
mod hdr_display;
mod monitors;
mod other_programs;
mod protection;
mod session;
mod top_windows;
pub mod video_devices;
mod window_watch;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::bounded;
use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, CaptureSourceId, DisplayLayout, PermissionKind, PermissionState,
    RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSourceDescriptor, VideoSourceKind, GAME_SOURCE_ID,
};
use openrecord_application::services::window_keys::{self, WindowIdentity};
use openrecord_application::ApplicationError;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use openrecord_gpu::GpuError;
use openrecord_media_core::{FrameRate, MediaClock};
use tracing::info;
use windows::core::IInspectable;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

pub use capabilities::WindowsCaptureCapabilities;
pub use front_program::WindowsFrontPrograms;
pub use other_programs::WindowsOtherProgramDevices;
pub use protection::WindowsContentProtection;
pub use session::{TimingSummary, WgcCaptureSession, WgcStats};

use crate::region::RegionTracker;
use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};
use displays::DisplayWatch;
use gpu_delivery::{GpuDelivery, TEXTURES_BEYOND_QUEUE};
use session::{pixel_format, window_pool_size, FrameSink, Shared, FRAME_BUFFERS};
use window_watch::WindowWatch;

/// Prefix of the display identifiers this backend hands out.
const DISPLAY_ID_PREFIX: &str = "windows.display:";
/// Prefix of the window identifiers this backend hands out, followed by
/// the window handle in hexadecimal and the owning process id, then the
/// window's identity (ADR-0140):
/// `windows.window:<hwnd>:<pid>?image=<image>&class=<class>`. A handle is
/// only valid while its window exists; the process id keeps a reused
/// handle from matching. The identity lets
/// `openrecord_application::services::window_keys` find the window again
/// once the handle is gone, after a restart. Identifiers handed out before
/// the identity was added (`windows.window:<hwnd>:<pid>`) still open.
const WINDOW_ID_PREFIX: &str = "windows.window:";

/// What a source identifier names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetKey {
    Display,
    Window { handle: isize, process_id: u32 },
}

/// What a session captures, resolved at open.
#[derive(Clone, Copy)]
enum Target {
    Display(HMONITOR),
    Window { handle: isize, process_id: u32 },
}

impl Target {
    /// The display it is on, or nearest to.
    fn monitor(self) -> HMONITOR {
        match self {
            Self::Display(monitor) => monitor,
            // SAFETY: any handle is accepted; one that names no window
            // gives no display.
            Self::Window { handle, .. } => unsafe {
                MonitorFromWindow(top_windows::hwnd(handle), MONITOR_DEFAULTTONEAREST)
            },
        }
    }
}

fn window_id(handle: isize, process_id: u32, identity: &WindowIdentity) -> CaptureSourceId {
    CaptureSourceId::new(window_keys::window_key(
        &format!("{WINDOW_ID_PREFIX}{handle:x}:{process_id}"),
        identity,
    ))
}

/// What the source identifier `id` names, if this backend handed it out.
fn parse_id(id: &str) -> Option<TargetKey> {
    if id.starts_with(DISPLAY_ID_PREFIX) {
        return Some(TargetKey::Display);
    }
    let live = window_keys::live_part(id);
    let (handle, process_id) = live.strip_prefix(WINDOW_ID_PREFIX)?.split_once(':')?;
    let handle = isize::from_str_radix(handle, 16).ok()?;
    let process_id = process_id.parse().ok()?;
    (handle > 0).then_some(TargetKey::Window { handle, process_id })
}

fn window_descriptor(window: top_windows::TopWindow) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: window_id(window.handle, window.process_id, &window.identity),
        kind: VideoSourceKind::Window,
        // User content: never logged.
        display_name: window.title,
        native_resolution: window.size,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

/// [`VideoCapturePort`] for Windows displays and windows, backed by WGC.
#[derive(Debug, Clone)]
pub struct WindowsCapturePort {
    clock: Arc<dyn MediaClock>,
    delivery: Delivery,
}

/// Where captured frames end up.
#[derive(Debug, Clone)]
enum Delivery {
    /// CPU memory, through a staging texture on a device of the session's
    /// own.
    Readback,
    /// Pooled textures of this shared device.
    Gpu(Arc<D3d11Device>),
    /// Pooled textures of the device the process shares on this adapter
    /// when the session opens; [`Self::Readback`] when there is none.
    Shared(AdapterPreference),
}

impl WindowsCapturePort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = "windows.wgc";

    /// A port that stamps frames on `clock` and copies them to the CPU
    /// (`VideoFrame::Cpu`, BGRA, the GPU row pitch kept).
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self {
            clock,
            delivery: Delivery::Readback,
        }
    }

    /// A port that stamps frames on `clock` and keeps them on the GPU: each
    /// frame is copied once into a pooled BGRA texture of `device` and
    /// delivered as a `"d3d11"` `VideoFrame::Gpu` (ADR-0017). The pool keeps
    /// `frame_queue_capacity + 3` textures and may grow to twice that; when
    /// every texture is still held downstream, the new frame is dropped and
    /// counted like a full queue.
    #[must_use]
    pub fn with_gpu(clock: Arc<dyn MediaClock>, device: Arc<D3d11Device>) -> Self {
        Self {
            clock,
            delivery: Delivery::Gpu(device),
        }
    }

    /// A port that stamps frames on `clock` and keeps them on the device the
    /// process shares on the adapter `preference` picks
    /// ([`D3d11Device::shared`], ADR-0355), as [`with_gpu`](Self::with_gpu)
    /// does on a given one. The device is taken as each session opens: one
    /// opened after a loss is on the new device. Without any device, frames
    /// are copied to the CPU as [`new`](Self::new) does.
    #[must_use]
    pub fn on_shared_device(clock: Arc<dyn MediaClock>, preference: AdapterPreference) -> Self {
        Self {
            clock,
            delivery: Delivery::Shared(preference),
        }
    }

    /// The given device frames are delivered on, when the port was made
    /// with one.
    #[must_use]
    pub fn gpu_device(&self) -> Option<&Arc<D3d11Device>> {
        match &self.delivery {
            Delivery::Readback | Delivery::Shared(_) => None,
            Delivery::Gpu(device) => Some(device),
        }
    }

    /// Whether this Windows build supports Windows.Graphics.Capture.
    #[must_use]
    pub fn is_supported() -> bool {
        keep_multithreaded_apartment();
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

    /// Displays first (primary first), then the full-screen game, then the
    /// capturable windows, front to back.
    fn descriptors() -> Vec<VideoCaptureSourceDescriptor> {
        let mut sources = Self::display_descriptors();
        sources.push(game::descriptor());
        sources.extend(top_windows::enumerate().into_iter().map(window_descriptor));
        sources
    }

    /// A descriptor of the top-level window `handle` (an `HWND` as an
    /// integer), whether or not [`VideoCapturePort::enumerate`] lists it:
    /// this process's own windows, tool windows and hidden windows are not
    /// listed but can still be opened. `None` when no window has this
    /// handle.
    #[must_use]
    pub fn describe_window(handle: isize) -> Option<VideoCaptureSourceDescriptor> {
        top_windows::describe(handle).map(window_descriptor)
    }

    fn display_id(device_name: &str) -> CaptureSourceId {
        CaptureSourceId::new(format!("{DISPLAY_ID_PREFIX}{device_name}"))
    }

    fn display_descriptors() -> Vec<VideoCaptureSourceDescriptor> {
        monitors::enumerate()
            .into_iter()
            .map(|monitor| VideoCaptureSourceDescriptor {
                id: Self::display_id(&monitor.device_name),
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

    /// The frame sink of a new session and the WinRT device its frame pool
    /// is created from. `sdr_white_nits` is set for an HDR desktop. With
    /// `lends`, frames kept on the GPU are not copied (ADR-0439).
    fn open_sink(
        &self,
        config: &VideoCaptureConfig,
        sdr_white_nits: Option<f32>,
        timed: bool,
        lends: bool,
    ) -> Result<(FrameSink, IDirect3DDevice), CaptureError> {
        let device = match &self.delivery {
            Delivery::Readback => None,
            Delivery::Gpu(device) => Some(Arc::clone(device)),
            Delivery::Shared(preference) => D3d11Device::shared(*preference)
                .inspect_err(|error| info!(%error, "no shared device: frames go to the CPU"))
                .ok(),
        };
        match device {
            None => {
                let gpu = d3d::GpuContext::new(
                    d3d::create_device().map_err(|error| backend_error(&error))?,
                )
                .with_hdr(sdr_white_nits);
                let winrt = gpu.winrt().clone();
                Ok((FrameSink::Readback(Mutex::new(gpu)), winrt))
            }
            Some(device) => {
                let delivery = GpuDelivery::new(
                    device,
                    config.frame_queue_capacity + TEXTURES_BEYOND_QUEUE,
                    sdr_white_nits,
                )
                .and_then(|delivery| {
                    if timed {
                        delivery.timed()
                    } else if lends {
                        Ok(delivery.lending())
                    } else {
                        Ok(delivery)
                    }
                })
                .map_err(|error| gpu_error(&error))?;
                let winrt = delivery.winrt().map_err(|error| gpu_error(&error))?;
                Ok((FrameSink::Gpu(delivery), winrt))
            }
        }
    }

    /// Where each display sits on the virtual desktop, primary first, in
    /// the order [`VideoCapturePort::enumerate`] lists them (ADR-0107).
    #[must_use]
    pub fn display_layout() -> Vec<DisplayLayout> {
        displays::layout(&monitors::enumerate())
    }

    /// Open `source` and also return its per-frame statistics, the times
    /// of its frames among them. Taking those costs GPU queries and memory
    /// on every frame, so [`VideoCapturePort::open`] does not.
    pub fn open_with_stats(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
    ) -> Result<(VideoCaptureOpenResult, Arc<WgcStats>), CaptureError> {
        self.open_capture(source, config, None, true)
    }

    /// Open `source` to deliver only `region` of it, and also return its
    /// per-frame statistics (ADR-0107). Only the region is copied, on
    /// either delivery path. The region must lie inside the source's
    /// current size; when the source is resized it is clamped, and while
    /// none of it is left the session delivers nothing and reports
    /// `SignalLost`, then `SignalRestored`.
    pub fn open_region_with_stats(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<(VideoCaptureOpenResult, Arc<WgcStats>), CaptureError> {
        self.open_capture(source, config, Some(region), true)
    }

    /// Media-clock nanoseconds minus QPC nanoseconds, now.
    fn qpc_offset_nanos(&self) -> Result<i64, CaptureError> {
        let now = self.clock.now().as_nanos();
        now.map(|now| now.saturating_sub(qpc_nanos()))
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))
    }

    fn open_capture(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
        timed: bool,
    ) -> Result<(VideoCaptureOpenResult, Arc<WgcStats>), CaptureError> {
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        if !Self::is_supported() {
            return Err(CaptureError::UnsupportedConfig(
                "Windows.Graphics.Capture is not supported on this Windows build".into(),
            ));
        }
        let target = Self::resolve(source)?;

        keep_multithreaded_apartment();

        let sdr_white_nits = hdr_display::sdr_white_nits(target.monitor());
        let pixel_format = pixel_format(sdr_white_nits.is_some());
        // A display alone fills its buffers, which are as large as it is, and
        // an HDR one is converted.
        let lends =
            matches!(target, Target::Display(_)) && region.is_none() && sdr_white_nits.is_none();
        let (sink, winrt) = self.open_sink(config, sdr_white_nits, timed, lends)?;
        let buffers = match &sink {
            FrameSink::Gpu(delivery) => delivery.buffers(FRAME_BUFFERS),
            FrameSink::Readback(_) => FRAME_BUFFERS,
        };
        let item = capture_item(target)?;
        let open = || -> windows::core::Result<_> {
            let size = item.Size()?;
            let pool_size = match target {
                Target::Display(_) => size,
                Target::Window { .. } => window_pool_size(size, &display_sizes()),
            };
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &winrt,
                pixel_format,
                buffers,
                pool_size,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(config.capture_cursor)?;
            Ok((size, pool_size, pool, session))
        };
        let (size, pool_size, pool, session) = open().map_err(|error| backend_error(&error))?;
        drop(winrt);
        let region = region
            .map(|region| region_tracker(region, size))
            .transpose()?;

        cap_delivery_rate(&session, config);

        let (frame_tx, frame_rx) = bounded(config.frame_queue_capacity);
        let (event_tx, event_rx) = bounded(config.event_queue_capacity);
        let stats = Arc::new(if timed {
            WgcStats::timed()
        } else {
            WgcStats::default()
        });
        let qpc_offset_nanos = self.qpc_offset_nanos()?;
        let shared = Arc::new(Shared {
            descriptor: source.clone(),
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            sink,
            pixel_format,
            buffers,
            pool_size: Mutex::new(pool_size),
            qpc_offset_nanos,
            stats: Arc::clone(&stats),
            device_lost_reported: std::sync::atomic::AtomicBool::new(false),
            source_closed_reported: std::sync::atomic::AtomicBool::new(false),
            region,
            signal_losses: std::sync::atomic::AtomicU64::new(0),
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
        let (closed_token, window_watch) = watch_for_closing(&item, target, &shared)?;
        let display_watch = watch_display(target, &shared).map_err(|error| {
            let _ = item.RemoveClosed(closed_token);
            let _ = pool.RemoveFrameArrived(frame_token);
            CaptureError::InitializationFailed(error.to_string())
        })?;

        let session = WgcCaptureSession {
            shared,
            item,
            pool,
            session,
            frame_token,
            closed_token,
            window_watch,
            display_watch,
        };
        let opened = VideoCaptureOpenResult {
            session: Box::new(session),
            frames: frame_rx,
            events: event_rx,
        };
        Ok((opened, stats))
    }

    /// The display or window `source` names, if it is still there.
    fn resolve(source: &VideoCaptureSourceDescriptor) -> Result<Target, CaptureError> {
        let id = source.id.as_str();
        match parse_id(id) {
            Some(TargetKey::Display) => {
                let device_name = id.strip_prefix(DISPLAY_ID_PREFIX).unwrap_or_default();
                monitors::enumerate()
                    .into_iter()
                    .find(|monitor| monitor.device_name == device_name)
                    .map(|monitor| Target::Display(monitor.handle))
                    .ok_or(CaptureError::SourceClosed)
            }
            Some(TargetKey::Window { handle, process_id }) => {
                if top_windows::still_open(handle, process_id) {
                    Ok(Target::Window { handle, process_id })
                } else {
                    Err(CaptureError::SourceClosed)
                }
            }
            None => Err(CaptureError::UnsupportedConfig(format!(
                "not a Windows display or window: {}",
                source.id
            ))),
        }
    }
}

/// Cap the delivery rate of `session` where the OS supports it (Windows 11
/// 24H2 and later); older builds ignore the request and deliver on every
/// change.
fn cap_delivery_rate(session: &GraphicsCaptureSession, config: &VideoCaptureConfig) {
    if let Some(interval) = shortest_wait(config.frame_rate) {
        let ticks_100ns = i64::try_from(interval.as_nanos() / 100).unwrap_or(i64::MAX);
        let _ = session.SetMinUpdateInterval(TimeSpan {
            duration: ticks_100ns,
        });
    }
}

/// The shortest time between two frames asked of Windows for `rate`: half
/// a frame (ADR-0359).
///
/// Windows shows a change on the next refresh of its compositor and passes
/// over one that comes sooner than this after the last delivered. Asked
/// for a whole frame, it waits for the first refresh after it: 60 frames a
/// second are 50 on a screen of 100 Hz. Half a frame, rounded up to a
/// refresh, is never longer than a frame on a screen that refreshes at
/// least twice as often, and one refresh on the others.
fn shortest_wait(rate: FrameRate) -> Option<Duration> {
    rate.frame_duration().map(|frame| frame / 2)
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
        if source.id.as_str() == GAME_SOURCE_ID {
            return game::open(self, config);
        }
        self.open_capture(source, &config, None, false)
            .map(|(opened, _stats)| opened)
    }
}

#[async_trait]
impl RegionCapturePort for WindowsCapturePort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Self::display_layout())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_capture(source, &config, Some(region), false)
            .map(|(opened, _stats)| opened)
    }
}

/// Keep the process's multithreaded COM apartment for as long as it runs.
///
/// WinRT calls from a thread that joined no apartment run in that one, if
/// it exists. Without a hold of our own it is some other thread's, an audio
/// or a Media Foundation one's, and goes away under a call in progress when
/// that thread leaves it: the call then crashes the process.
fn keep_multithreaded_apartment() {
    static HELD: OnceLock<()> = OnceLock::new();
    HELD.get_or_init(|| {
        // SAFETY: no arguments. Never given back, on purpose: the process
        // ends with it.
        if let Err(error) = unsafe { CoIncrementMTAUsage() } {
            tracing::warn!(code = %error.code(), "keeping the COM apartment failed");
        }
    });
}

/// The size of every display, in pixels.
fn display_sizes() -> Vec<(u32, u32)> {
    monitors::enumerate()
        .iter()
        .map(|monitor| (monitor.width, monitor.height))
        .collect()
}

/// The tracker of `region` on a source of `size`, checked against it.
fn region_tracker(
    region: CaptureRegion,
    size: SizeInt32,
) -> Result<Mutex<RegionTracker>, CaptureError> {
    let source_size = (
        u32::try_from(size.Width).unwrap_or(0),
        u32::try_from(size.Height).unwrap_or(0),
    );
    Ok(Mutex::new(RegionTracker::new(region, source_size)?))
}

/// For a display, a watch that reports `SourceClosed` through `shared` once
/// the display is detached (see `displays`); `None` for a window.
fn watch_display(target: Target, shared: &Arc<Shared>) -> std::io::Result<Option<DisplayWatch>> {
    let Target::Display(_) = target else {
        return Ok(None);
    };
    let device_name = shared
        .descriptor
        .id
        .as_str()
        .strip_prefix(DISPLAY_ID_PREFIX)
        .unwrap_or_default()
        .to_owned();
    DisplayWatch::start(device_name, Arc::clone(shared)).map(Some)
}

/// Report `SourceClosed` through `shared` when the captured item closes:
/// on WGC's `Closed` event, and for a window also when a watch sees it
/// gone, since WGC does not raise `Closed` for every closed window (not for
/// one of this process, as measured). Returns the event's registration
/// token and the watch.
fn watch_for_closing(
    item: &GraphicsCaptureItem,
    target: Target,
    shared: &Arc<Shared>,
) -> Result<(i64, Option<WindowWatch>), CaptureError> {
    let on_closed = Arc::clone(shared);
    let closed_token = item
        .Closed(
            &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
                on_closed.report_source_closed();
                Ok(())
            }),
        )
        .map_err(|error| backend_error(&error))?;
    let window_watch = match target {
        Target::Display(_) => None,
        Target::Window { handle, process_id } => {
            match WindowWatch::start(handle, process_id, Arc::clone(shared)) {
                Ok(watch) => Some(watch),
                Err(error) => {
                    let _ = item.RemoveClosed(closed_token);
                    return Err(CaptureError::InitializationFailed(error.to_string()));
                }
            }
        }
    };
    Ok((closed_token, window_watch))
}

/// What WGC captures `target` through.
fn capture_item(target: Target) -> Result<GraphicsCaptureItem, CaptureError> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
        .map_err(|error| backend_error(&error))?;
    match target {
        Target::Display(monitor) => {
            // SAFETY: the handle comes from EnumDisplayMonitors and the
            // display was still attached a moment ago; WGC reports an error
            // if it is not.
            unsafe { interop.CreateForMonitor(monitor) }.map_err(|error| backend_error(&error))
        }
        Target::Window { handle, process_id } => {
            // SAFETY: the window existed a moment ago; WGC reports an error
            // for a handle that no longer names one.
            unsafe { interop.CreateForWindow(top_windows::hwnd(handle)) }.map_err(|error| {
                window_item_error(&error, top_windows::still_open(handle, process_id))
            })
        }
    }
}

/// Why Windows made no capture item of a window. `E_INVALIDARG` is its
/// answer for a window it does not let anyone capture, and for one that
/// closed: `open` tells them apart.
fn window_item_error(error: &windows::core::Error, open: bool) -> CaptureError {
    if open && error.code() == E_INVALIDARG {
        CaptureError::WindowRefused
    } else {
        backend_error(error)
    }
}

/// Map a Windows error into the port's error type.
fn backend_error(error: &windows::core::Error) -> CaptureError {
    CaptureError::BackendError {
        backend: WindowsCapturePort::BACKEND.into(),
        message: error.to_string(),
    }
}

/// Map a GPU interop error into the port's error type. A lost shared
/// device is not recoverable by reopening this port, which would reuse it:
/// the composition root has to build a new device (ADR-0017).
fn gpu_error(error: &GpuError) -> CaptureError {
    if error.is_device_lost() {
        CaptureError::DeviceLost { recoverable: false }
    } else {
        CaptureError::InitializationFailed(error.to_string())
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

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{
        CoGetApartmentType, APTTYPE, APTTYPEQUALIFIER, APTTYPEQUALIFIER_IMPLICIT_MTA, APTTYPE_MTA,
    };

    use super::*;

    /// The apartment a thread that joined none finds itself in.
    fn implicit_apartment() -> Option<(APTTYPE, APTTYPEQUALIFIER)> {
        let mut kind = APTTYPE::default();
        let mut qualifier = APTTYPEQUALIFIER::default();
        // SAFETY: both out-pointers are valid for one write.
        unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }.ok()?;
        Some((kind, qualifier))
    }

    /// Frames a second Windows delivers of a picture that changes on every
    /// refresh: the wait asked for, rounded up to a refresh.
    fn delivered(rate: FrameRate, refresh_hz: f64) -> f64 {
        let wait = shortest_wait(rate).unwrap().as_secs_f64();
        refresh_hz / (wait * refresh_hz - 1e-6).ceil().max(1.0)
    }

    #[test]
    fn no_screen_is_captured_slower_than_the_canvas_or_than_it_refreshes() {
        for rate in [FrameRate::FPS_30, FrameRate::FPS_60] {
            let wanted = f64::from(rate.num) / f64::from(rate.den);
            for refresh in [
                50.0, 59.94, 60.0, 75.0, 100.0, 120.0, 144.0, 165.0, 240.0, 360.0,
            ] {
                let got = delivered(rate, refresh);
                assert!(
                    got >= wanted.min(refresh) - 1e-3,
                    "{got} frames a second of {wanted} at {refresh} Hz"
                );
            }
        }
    }

    #[test]
    fn asking_for_support_keeps_an_apartment_for_the_whole_process() {
        // Asked on a thread that ends at once, as an audio thread would.
        std::thread::spawn(WindowsCapturePort::is_supported)
            .join()
            .unwrap();
        let found = std::thread::spawn(implicit_apartment).join().unwrap();
        assert_eq!(found, Some((APTTYPE_MTA, APTTYPEQUALIFIER_IMPLICIT_MTA)));
    }

    #[test]
    fn only_an_open_window_refused_as_an_argument_is_one_windows_does_not_allow() {
        use windows::Win32::Foundation::E_ACCESSDENIED;

        let refused = windows::core::Error::from(E_INVALIDARG);
        assert!(matches!(
            window_item_error(&refused, true),
            CaptureError::WindowRefused
        ));
        // The answer for a window that closed a moment ago.
        assert!(matches!(
            window_item_error(&refused, false),
            CaptureError::BackendError { .. }
        ));
        let other = windows::core::Error::from(E_ACCESSDENIED);
        assert!(matches!(
            window_item_error(&other, true),
            CaptureError::BackendError { .. }
        ));
    }

    #[test]
    fn window_ids_carry_the_handle_the_process_and_the_identity() {
        let identity = WindowIdentity::new("notepad.exe", "Notepad");
        let id = window_id(0x0001_02A4, 4242, &identity);
        assert_eq!(
            id.as_str(),
            "windows.window:102a4:4242?image=notepad.exe&class=Notepad"
        );
        assert_eq!(window_keys::identity_of(id.as_str()), Some(identity));
        // Identifiers saved before the identity was added still open.
        for id in [id.as_str(), "windows.window:102a4:4242"] {
            assert_eq!(
                parse_id(id),
                Some(TargetKey::Window {
                    handle: 0x0001_02A4,
                    process_id: 4242
                }),
                "{id}"
            );
        }
        assert_eq!(
            parse_id(r"windows.display:\\.\DISPLAY1"),
            Some(TargetKey::Display)
        );
        for foreign in [
            "windows.window:",
            "windows.window:102a4",
            "windows.window:zz:1",
            "windows.window:0:1",
            "windows.window:-1:1",
            "windows.window:102a4:-1",
            "windows.window:102a4?image=a.exe&class=A",
            "display:one",
        ] {
            assert_eq!(parse_id(foreign), None, "{foreign}");
        }
    }

    #[test]
    fn a_lost_shared_device_is_not_worth_reopening_the_port() {
        let lost = GpuError::DeviceRemoved {
            call: "CreateTexture2D",
            hresult: openrecord_gpu::DXGI_ERROR_DEVICE_REMOVED,
        };
        assert!(matches!(
            gpu_error(&lost),
            CaptureError::DeviceLost { recoverable: false }
        ));
        assert!(matches!(
            gpu_error(&GpuError::Invalid("zero-sized texture".into())),
            CaptureError::InitializationFailed(_)
        ));
    }
}
