//! Capture of X11 desktops: monitors and windows, as CPU frames
//! (ADR-0383).
//!
//! The protocol is spoken in Rust (`x11rb`), without libX11 or libxcb.
//! Pictures come through memory shared with the server (MIT-SHM), or over
//! the connection where it cannot share any. A window is read from the
//! picture the server keeps of it (Composite), so windows that cover it do
//! not show. A minimized window has no picture: nothing is delivered until
//! it is back.

mod grab;
mod monitors;
mod segment;
mod server;
mod session;
mod windows;

use std::sync::Arc;

use async_trait::async_trait;
use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::MediaClock;
use x11rb::protocol::xproto::ConnectionExt as _;

use super::output::Output;
use super::pacing::Pacer;
use crate::region::RegionTracker;
use grab::{Grabber, Look, Target};
use server::{backend_error, Server};
use session::{Worker, X11Session};

/// Backend identifier used in errors and logs.
const BACKEND: &str = "linux.x11";
/// Prefix of the monitor identifiers, followed by the connector's name.
const DISPLAY_ID_PREFIX: &str = "linux.x11.display:";
/// Prefix of the window identifiers, followed by the window's number in
/// hexadecimal and the owning process id, then the window's identity
/// (ADR-0140), as on Windows.
const WINDOW_ID_PREFIX: &str = "linux.x11.window:";

/// [`VideoCapturePort`] for the monitors and windows of an X11 desktop.
#[derive(Debug, Clone)]
pub struct X11CapturePort {
    clock: Arc<dyn MediaClock>,
    plain: bool,
}

impl X11CapturePort {
    /// Backend identifier used in errors and logs.
    pub const BACKEND: &'static str = BACKEND;

    /// A port that stamps frames on `clock`. It connects to the X server
    /// `DISPLAY` names each time it is used.
    #[must_use]
    pub fn new(clock: Arc<dyn MediaClock>) -> Self {
        Self {
            clock,
            plain: false,
        }
    }

    /// The same port, with pictures that come over the connection as they
    /// do from a server that shares no memory.
    #[must_use]
    pub fn without_shared_memory(self) -> Self {
        Self {
            plain: true,
            ..self
        }
    }

    /// Why this desktop cannot be captured through X11, or `Ok` when it
    /// can: the server answers, uses 24-bit colour and is not the one a
    /// Wayland desktop keeps for X11 programs.
    pub fn check() -> Result<(), X11Problem> {
        let server = Server::connect().map_err(|_| X11Problem::NoServer)?;
        if server.is_xwayland() {
            return Err(X11Problem::Xwayland);
        }
        let (depth, visual) = server.root_format();
        server
            .check_pixels(depth, visual)
            .map_err(|_| X11Problem::Colours)
    }

    /// A descriptor of the window numbered `window`, whether or not
    /// [`VideoCapturePort::enumerate`] lists it: this process's own windows
    /// are not listed but can still be opened. `None` when there is no such
    /// window.
    #[must_use]
    pub fn describe_window(window: u32) -> Option<VideoCaptureSourceDescriptor> {
        windows::describe(&Server::connect().ok()?, window).ok()
    }

    fn descriptors() -> Result<Vec<VideoCaptureSourceDescriptor>, CaptureError> {
        let server = Server::connect()?;
        let monitors = monitors::list(&server).map_err(|error| backend_error(&error))?;
        let windows = windows::list(&server).map_err(|error| backend_error(&error))?;
        let mut sources: Vec<_> = monitors.iter().map(monitors::descriptor).collect();
        sources.extend(windows);
        Ok(sources)
    }

    fn open_capture(
        &self,
        source: &VideoCaptureSourceDescriptor,
        config: &VideoCaptureConfig,
        region: Option<CaptureRegion>,
    ) -> Result<VideoCaptureOpenResult, CaptureError> {
        let pacer = Pacer::new(config.frame_rate)?;
        let server = Server::connect()?;
        let target = resolve(&server, source)?;
        let mut grabber = Grabber::new(server, target, self.plain)?;
        let look = grabber.look().map_err(|error| backend_error(&error))?;
        let region = match (region, look) {
            (_, Look::Missing | Look::Closed) => return Err(CaptureError::SourceClosed),
            (None, _) => None,
            (Some(region), Look::Shown(size)) => Some(RegionTracker::new(region, size)?),
            (Some(region), Look::Hidden) => {
                let size = source.native_resolution.unwrap_or((0, 0));
                Some(RegionTracker::new(region, size)?)
            }
        };
        let (output, frames, events) = Output::open(source, config, region)?;
        let session = X11Session::new(Worker {
            grabber,
            output,
            clock: Arc::clone(&self.clock),
            pacer,
            draw_pointer: config.capture_cursor,
        });
        Ok(VideoCaptureOpenResult {
            session: Box::new(session),
            frames,
            events,
        })
    }
}

/// The monitor or window `source` names, if it is still there.
fn resolve(server: &Server, source: &VideoCaptureSourceDescriptor) -> Result<Target, CaptureError> {
    let id = source.id.as_str();
    if let Some(name) = id.strip_prefix(DISPLAY_ID_PREFIX) {
        let (depth, visual) = server.root_format();
        server.check_pixels(depth, visual)?;
        return Ok(Target::Monitor(name.to_owned()));
    }
    let Some((window, process)) = windows::parse_id(id) else {
        return Err(CaptureError::UnsupportedConfig(
            "not a monitor or window of the X11 desktop".into(),
        ));
    };
    let conn = &server.conn;
    let asked = || -> Result<_, x11rb::errors::ReplyError> {
        let geometry = conn.get_geometry(window)?;
        let attributes = conn.get_window_attributes(window)?;
        let owner = windows::process_of(server, window)?;
        Ok((geometry.reply()?.depth, attributes.reply()?.visual, owner))
    };
    match asked() {
        Ok((depth, visual, owner)) if owner == process => {
            server.check_pixels(depth, visual)?;
            Ok(Target::Window(window))
        }
        // Closed, or its number was given to a window of another program.
        Ok(_) | Err(x11rb::errors::ReplyError::X11Error(_)) => Err(CaptureError::SourceClosed),
        Err(error) => Err(backend_error(&error)),
    }
}

/// Why an X11 desktop cannot be captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum X11Problem {
    /// No X server answers.
    NoServer,
    /// The server is the one of a Wayland desktop: it knows nothing of the
    /// desktop's picture.
    Xwayland,
    /// The desktop does not use 24-bit colour.
    Colours,
}

#[async_trait]
impl VideoCapturePort for X11CapturePort {
    /// Monitors first (primary first), then the windows, front to back.
    async fn enumerate(&self) -> Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError> {
        Self::descriptors().map_err(|error| ApplicationError::Adapter(error.to_string()))
    }

    async fn permission_state(
        &self,
        kind: PermissionKind,
    ) -> Result<PermissionState, ApplicationError> {
        // X11 lets every program of the session read the screen.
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
        self.open_capture(source, &config, None)
    }
}

#[async_trait]
impl RegionCapturePort for X11CapturePort {
    async fn display_layout(&self) -> Result<Vec<DisplayLayout>, ApplicationError> {
        let server =
            Server::connect().map_err(|error| ApplicationError::Adapter(error.to_string()))?;
        monitors::list(&server)
            .map(|monitors| monitors::layout(&monitors))
            .map_err(|error| ApplicationError::Adapter(error.to_string()))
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
