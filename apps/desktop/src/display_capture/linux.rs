//! Linux: the desktop's portal on Wayland, the X server on X11.
//!
//! Which of the two is found out once, on a thread of its own: the portal
//! may take seconds to answer, and the window must not wait for it.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_capture::linux::portal::{FileTokens, MemoryTokens, PortalTokens};
use openrecord_capture::linux::{display_capture_port_with, LinuxCapturePort, NoDisplayCapture};
use openrecord_media_core::MediaClock;

pub(crate) const NAME: &str = "linux-desktop";

/// The file, in the app's data folder, of what the user chose in the
/// desktop's portal, so that a scene does not ask again at every launch.
const CHOICES: &str = "screen-choices";

type Found = Result<LinuxCapturePort, NoDisplayCapture>;

/// The capture of this desktop, shared by everything that reads the same
/// clock: the program and the previews then capture a display once, and
/// the portal asks the user once.
#[derive(Debug, Clone)]
pub(super) struct Capture {
    clock: Arc<dyn MediaClock>,
    found: Arc<OnceLock<Found>>,
}

/// The capture stamped on `clock`. The desktop is looked at on another
/// thread; what asks first waits for it.
pub(super) fn capture(clock: &Arc<dyn MediaClock>) -> Capture {
    static KNOWN: Mutex<Vec<Capture>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(capture) = known.iter().find(|held| Arc::ptr_eq(&held.clock, clock)) {
        return capture.clone();
    }
    let capture = Capture {
        clock: Arc::clone(clock),
        found: Arc::default(),
    };
    known.push(capture.clone());
    let looking = capture.clone();
    // Without the thread, the first to ask looks.
    let _ = std::thread::Builder::new()
        .name("openrecord-find-capture".into())
        .spawn(move || looking.port().is_ok());
    capture
}

impl Capture {
    fn port(&self) -> Result<&LinuxCapturePort, NoDisplayCapture> {
        self.found
            .get_or_init(|| display_capture_port_with(Arc::clone(&self.clock), tokens()))
            .as_ref()
            .map_err(|problem| *problem)
    }

    fn listed(&self) -> Result<&LinuxCapturePort, ApplicationError> {
        self.port()
            .map_err(|problem| ApplicationError::Adapter(problem.to_string()))
    }

    fn opened(&self) -> Result<&LinuxCapturePort, CaptureError> {
        self.port()
            .map_err(|problem| CaptureError::InitializationFailed(problem.to_string()))
    }
}

/// Where the user's choices are kept: until the app ends when it has no
/// data folder, and in tests.
fn tokens() -> Arc<dyn PortalTokens> {
    let folder = if cfg!(test) {
        None
    } else {
        openrecord_storage::paths::data_dir()
    };
    match folder {
        Some(folder) if std::fs::create_dir_all(&folder).is_ok() => {
            Arc::new(FileTokens::new(folder.join(CHOICES)))
        }
        _ => Arc::new(MemoryTokens::default()),
    }
}

/// What an async method of a port returns.
type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl VideoCapturePort for Capture {
    fn enumerate<'a, 'r>(
        &'a self,
    ) -> Reply<'r, Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(async move { self.listed()?.enumerate().await })
    }

    fn permission_state<'a, 'r>(
        &'a self,
        kind: PermissionKind,
    ) -> Reply<'r, Result<PermissionState, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(async move { self.listed()?.permission_state(kind).await })
    }

    fn open<'a, 's, 'r>(
        &'a self,
        source: &'s VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
    ) -> Reply<'r, Result<VideoCaptureOpenResult, CaptureError>>
    where
        'a: 'r,
        's: 'r,
        Self: 'r,
    {
        Box::pin(async move { self.opened()?.open(source, config).await })
    }
}

impl RegionCapturePort for Capture {
    fn display_layout<'a, 'r>(&'a self) -> Reply<'r, Result<Vec<DisplayLayout>, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(async move { self.listed()?.display_layout().await })
    }

    fn open_region<'a, 's, 'r>(
        &'a self,
        source: &'s VideoCaptureSourceDescriptor,
        config: VideoCaptureConfig,
        region: CaptureRegion,
    ) -> Reply<'r, Result<VideoCaptureOpenResult, CaptureError>>
    where
        'a: 'r,
        's: 'r,
        Self: 'r,
    {
        Box::pin(async move { self.opened()?.open_region(source, config, region).await })
    }
}
