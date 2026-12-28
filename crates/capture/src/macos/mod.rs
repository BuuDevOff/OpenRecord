//! macOS capture backend: ScreenCaptureKit for displays and windows,
//! AVFoundation for cameras and capture cards (ADR-0385).
//!
//! Displays and windows are listed through Core Graphics, which never
//! prompts, and captured with ScreenCaptureKit, whose frames are copied to
//! the CPU as BGRA (`VideoFrame::Cpu`) and enqueued with the drop-newest
//! policy shared by every backend. Opening a source is what makes macOS ask
//! for the Screen Recording permission (`permissions`).
//!
//! A captured window that closes, a display that is unplugged and a capture
//! the user stops from the menu bar end the session with
//! `CaptureEvent::SourceClosed` (`watch`). Window titles are user content:
//! they become the descriptors' display names and are never logged or put
//! in errors.
//!
//! macOS 13 is the oldest version meant to run this. ScreenCaptureKit is
//! there since macOS 12.3; nothing newer than macOS 13 is linked, and what
//! macOS 14 adds is used only where the system has it.
//!
//! This module may use `unsafe`: Apple's frameworks require it. Every
//! `unsafe` block states why it is sound.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

mod app_windows;
mod capabilities;
mod content;
pub mod device_capture;
mod displays;
pub mod permissions;
mod pixels;
mod session;
pub mod video_devices;
mod watch;

use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crossbeam_channel::bounded;
use objc2::runtime::AnyClass;
use objc2_core_media::CMTime;
use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::services::window_keys;
use openrecord_application::ApplicationError;
use openrecord_media_core::{FrameRate, MediaClock};

pub use capabilities::MacOsCaptureCapabilities;
pub use session::MacOsCaptureSession;

use crate::region::RegionTracker;
use crate::shared::{require_queue_capacity, DropNewestProducer, Lifecycle};
use session::{Settings, Shared, Stream};
use watch::SourceWatch;

/// Prefix of the display identifiers this backend hands out, followed by
/// the UUID macOS keeps for the display.
const DISPLAY_ID_PREFIX: &str = "macos.display:";
/// Prefix of the window identifiers this backend hands out, followed by the
/// window's number in hexadecimal and the owning process id, then the
/// window's identity (ADR-0140):
/// `macos.window:<number>:<pid>?image=<program>&class=`. macOS has no window
/// class, so that part is empty.
const WINDOW_ID_PREFIX: &str = "macos.window:";

/// The macOS display and window capture port.
#[must_use]
pub fn display_capture_port(clock: Arc<dyn MediaClock>) -> Arc<dyn VideoCapturePort> {
    Arc::new(MacOsCapturePort::new(clock))
}

/// What a session captures.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Display { key: String },
    Window { number: u32, process_id: i32 },
}

/// What the source identifier `id` names, if this backend handed it out.
fn parse_id(id: &str) -> Option<Target> {
    if let Some(key) = id.strip_prefix(DISPLAY_ID_PREFIX) {
        return (!key.is_empty()).then(|| Target::Display {
            key: key.to_owned(),
        });
    }
    let live = window_keys::live_part(id);
    let (number, process_id) = live.strip_prefix(WINDOW_ID_PREFIX)?.split_once(':')?;
    let number = u32::from_str_radix(number, 16).ok()?;
    let process_id: i32 = process_id.parse().ok()?;
    (number > 0 && process_id > 0).then_some(Target::Window { number, process_id })
}

/// A source found on the desktop now.
struct Found {
    target: Target,
    size: (u32, u32),
    /// Refreshes a second of the display it is on.
    refresh_hz: Option<f64>,
    /// Core Graphics' number of the display or window.
    number: u32,
}

/// The display or window `source` names, if it is still there.
fn resolve(source: &VideoCaptureSourceDescriptor) -> Result<Found, CaptureError> {
    let target = parse_id(source.id.as_str()).ok_or_else(|| {
        CaptureError::UnsupportedConfig(format!("not a macOS display or window: {}", source.id))
    })?;
    match &target {
        Target::Display { key } => {
            let display = displays::find(key).ok_or(CaptureError::SourceClosed)?;
            Ok(Found {
                target,
                size: display.pixels,
                refresh_hz: display.refresh_hz,
                number: display.id,
            })
        }
        Target::Window { number, process_id } => {
            let number = *number;
            let window = app_windows::find(number)
                .filter(|window| window.process_id == *process_id)
                .ok_or(CaptureError::SourceClosed)?;
            let displays = displays::enumerate();
            Ok(Found {
                size: app_windows::pixel_size(window.bounds, &displays),
                refresh_hz: displays::nearest(window.bounds, &displays)
                    .and_then(|display| display.refresh_hz),
                target,
                number,
            })
        }
    }
}

/// [`VideoCapturePort`] and [`RegionCapturePort`] for macOS displays and
/// windows, backed by ScreenCaptureKit.
#[derive(Debug, Clone)]
pub struct MacOsCapturePort {
    clock: Arc<dyn MediaClock>,
}

impl MacOsCapturePort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = "macos.screencapturekit";

    /// A port that stamps frames on `clock` and copies them to the CPU
    /// (`VideoFrame::Cpu`, BGRA, rows tightly packed).
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self { clock }
    }

    /// Whether this macOS has ScreenCaptureKit. Says nothing of the
    /// permission.
    #[must_use]
    pub fn is_supported() -> bool {
        AnyClass::get(c"SCStream").is_some()
    }

    /// A descriptor of the window `number` (an `NSWindow`'s
    /// `windowNumber`), whether or not [`VideoCapturePort::enumerate`] lists
    /// it: this process's own windows are not listed but can still be
    /// opened. `None` when no window has this number.
    #[must_use]
    pub fn describe_window(number: u32) -> Option<VideoCaptureSourceDescriptor> {
        app_windows::describe(number)
    }

    /// Where each display sits on the desktop, the main one first, in the
    /// order [`VideoCapturePort::enumerate`] lists them (ADR-0107).
    #[must_use]
    pub fn display_layout() -> Vec<DisplayLayout> {
        displays::layout(&displays::enumerate())
    }

    /// Media-clock nanoseconds minus the host clock's, now.
    fn host_offset_nanos(&self) -> Result<i64, CaptureError> {
        let host = pixels::host_nanos().ok_or_else(|| {
            CaptureError::InitializationFailed("the system clock gave no time".into())
        })?;
        let now = self.clock.now().as_nanos();
        now.map(|now| now.saturating_sub(host))
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))
    }

    fn open_capture(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        require_queue_capacity("frame", config.frame_queue_capacity)?;
        require_queue_capacity("event", config.event_queue_capacity)?;
        if !Self::is_supported() {
            return Err(CaptureError::UnsupportedConfig(
                "capturing the screen needs macOS 13 or later".into(),
            ));
        }
        let found = resolve(source)?;
        let region = region
            .map(|region| RegionTracker::new(region, found.size).map(Mutex::new))
            .transpose()?;
        if !permissions::ask_for_screen_recording() {
            return Err(CaptureError::PermissionDenied(
                PermissionKind::ScreenCapture,
            ));
        }
        let filter = match found.target {
            Target::Display { .. } => content::display_filter(found.number)?,
            Target::Window { .. } => content::window_filter(found.number)?,
        };
        let (frame_tx, frames) = bounded(config.frame_queue_capacity);
        let (event_tx, events) = bounded(config.event_queue_capacity);
        let shared = Arc::new(Shared {
            descriptor: source.clone(),
            lifecycle: Lifecycle::default(),
            frames: DropNewestProducer::new(frame_tx),
            events: event_tx,
            host_offset_nanos: self.host_offset_nanos()?,
            source_closed_reported: AtomicBool::new(false),
            region,
            signal_losses: AtomicU64::new(0),
        });
        let settings = Settings {
            cursor: config.capture_cursor,
            interval: interval(config.frame_rate, found.refresh_hz),
        };
        let stream = Arc::new(Stream::new(
            &filter,
            settings,
            found.size,
            Arc::clone(&shared),
        )?);
        let watch = SourceWatch::start(
            found.target,
            found.size,
            Arc::clone(&stream),
            Arc::clone(&shared),
        )
        .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        Ok(VideoCaptureOpenResult {
            session: Box::new(MacOsCaptureSession {
                shared,
                stream,
                watch: Some(watch),
            }),
            frames,
            events,
        })
    }
}

/// The least time between two frames asked of macOS for `rate` on a display
/// that refreshes `refresh_hz` times a second.
///
/// A change is shown at a refresh of the display, and one that comes sooner
/// than this after the last frame waits for the next: asked for a whole
/// frame, a display of 100 Hz would give 50 frames a second for 60. So the
/// time asked for falls half a refresh before the last one that keeps the
/// rate (as ADR-0359 does on Windows): never slower than `rate`, and no more
/// frames than the display needs for that. Half a frame when the refresh
/// rate is not known.
fn shortest_wait(rate: FrameRate, refresh_hz: Option<f64>) -> Option<Duration> {
    let frame = rate.frame_duration()?;
    let Some(refresh) = refresh_hz.filter(|hz| *hz >= 1.0) else {
        return Some(frame / 2);
    };
    // A little over, for a display of 59.94 Hz asked for 60.
    let refreshes = (frame.as_secs_f64() * refresh * 1.005).floor().max(1.0);
    Some(Duration::from_secs_f64((refreshes - 0.5) / refresh))
}

fn interval(rate: FrameRate, refresh_hz: Option<f64>) -> CMTime {
    let wait = shortest_wait(rate, refresh_hz).unwrap_or_default();
    // SAFETY: plain values; a wait is far below what they hold.
    unsafe { CMTime::new(i64::try_from(wait.as_nanos()).unwrap_or(0), 1_000_000_000) }
}

#[async_trait]
impl VideoCapturePort for MacOsCapturePort {
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        let displays = displays::enumerate();
        let titled = permissions::screen_recording() == PermissionState::Granted;
        let mut sources = displays::descriptors(&displays);
        sources.extend(app_windows::enumerate(&displays, titled));
        Ok(sources)
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        Ok(match kind {
            PermissionKind::ScreenCapture => permissions::screen_recording(),
            PermissionKind::Camera => permissions::camera(),
            // Those of sound are not handled here.
            _ => PermissionState::NotDetermined,
        })
    }

    async fn open(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_capture(source, &config, None)
    }
}

#[async_trait]
impl RegionCapturePort for MacOsCapturePort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        Ok(Self::display_layout())
    }

    async fn open_region(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        self.open_capture(source, &config, Some(region))
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::window_keys::WindowIdentity;

    use super::*;

    /// Frames a second of a picture that changes at every refresh: the wait
    /// asked for, rounded up to a refresh.
    fn delivered(rate: FrameRate, refresh: f64) -> f64 {
        let wait = shortest_wait(rate, Some(refresh)).unwrap().as_secs_f64();
        refresh / (wait * refresh - 1e-6).ceil().max(1.0)
    }

    #[test]
    fn no_display_is_captured_slower_than_asked_nor_twice_as_fast() {
        for rate in [FrameRate::FPS_30, FrameRate::FPS_60] {
            let wanted = f64::from(rate.num) / f64::from(rate.den);
            for refresh in [50.0, 59.94, 60.0, 75.0, 100.0, 120.0, 144.0, 165.0, 240.0] {
                let got = delivered(rate, refresh);
                assert!(
                    got >= wanted.min(refresh) * 0.99 && got < wanted * 2.0,
                    "{got} frames a second of {wanted} at {refresh} Hz"
                );
            }
        }
        assert_eq!(
            shortest_wait(FrameRate::FPS_60, None),
            FrameRate::FPS_60.frame_duration().map(|frame| frame / 2)
        );
        assert_eq!(shortest_wait(FrameRate { num: 0, den: 1 }, None), None);
    }

    #[test]
    fn identifiers_name_a_display_or_a_window() {
        let id = app_windows::window_id(0x1F, 501, &WindowIdentity::new("Safari", ""));
        assert_eq!(id.as_str(), "macos.window:1f:501?image=Safari&class=");
        for id in [id.as_str(), "macos.window:1f:501"] {
            assert_eq!(
                parse_id(id),
                Some(Target::Window {
                    number: 0x1F,
                    process_id: 501
                })
            );
        }
        assert_eq!(
            parse_id("macos.display:37D8832A"),
            Some(Target::Display {
                key: "37D8832A".to_owned()
            })
        );
        for foreign in [
            "macos.display:",
            "macos.window:1f",
            "macos.window:0:1",
            "macos.window:1f:-1",
            "windows.window:1f:501",
        ] {
            assert_eq!(parse_id(foreign), None, "{foreign}");
        }
    }

    #[test]
    fn this_macos_has_screencapturekit() {
        assert!(MacOsCapturePort::is_supported());
    }

    #[test]
    fn a_display_that_is_not_there_does_not_open() {
        let clock = Arc::new(openrecord_media_core::SystemMediaClock::new());
        let port = MacOsCapturePort::new(clock);
        let mut source = VideoCaptureSourceDescriptor {
            id: openrecord_application::ports::capture::CaptureSourceId::new(
                "macos.display:nothing",
            ),
            kind: openrecord_application::ports::capture::VideoSourceKind::Display,
            display_name: String::new(),
            native_resolution: None,
            max_frame_rate: None,
            supports_hdr: false,
            has_audio: false,
        };
        let config = VideoCaptureConfig::default();
        assert!(matches!(
            port.open_capture(&source, &config, None),
            Err(CaptureError::SourceClosed)
        ));
        source.id = openrecord_application::ports::capture::CaptureSourceId::new("elsewhere:1");
        assert!(matches!(
            port.open_capture(&source, &config, None),
            Err(CaptureError::UnsupportedConfig(_))
        ));
    }
}
