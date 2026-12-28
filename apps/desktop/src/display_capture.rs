//! Display and window capture of Linux and macOS, for the program, the
//! previews and the pickers (ADR-0382).

use std::future::{ready, Future};
use std::pin::Pin;
use std::sync::Arc;

use openrecord_application::ports::capture::{
    CaptureError, CaptureRegion, DisplayLayout, PermissionKind, PermissionState, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::MediaClock;

/// The name logs give the capture of this system.
pub(crate) const NAME: &str = "none";

/// Captures displays and windows, stamped on `clock`.
pub(crate) fn port(_clock: &Arc<dyn MediaClock>) -> Box<dyn VideoCapturePort> {
    Box::new(NotAvailable)
}

/// Captures regions of the displays [`port`] lists.
pub(crate) fn regions(_clock: &Arc<dyn MediaClock>) -> Arc<dyn RegionCapturePort> {
    Arc::new(NotAvailable)
}

struct NotAvailable;

const REASON: &str = "Display capture is not available on this system yet.";

type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// `async_trait` written out: the app does not depend on the macro.
impl VideoCapturePort for NotAvailable {
    fn enumerate<'a, 'r>(
        &'a self,
    ) -> Reply<'r, Result<Vec<VideoCaptureSourceDescriptor>, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(ready(Err(ApplicationError::Adapter(REASON.to_owned()))))
    }

    fn permission_state<'a, 'r>(
        &'a self,
        _kind: PermissionKind,
    ) -> Reply<'r, Result<PermissionState, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(ready(Err(ApplicationError::Adapter(REASON.to_owned()))))
    }

    fn open<'a, 's, 'r>(
        &'a self,
        _source: &'s VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
    ) -> Reply<'r, Result<VideoCaptureOpenResult, CaptureError>>
    where
        'a: 'r,
        's: 'r,
        Self: 'r,
    {
        Box::pin(ready(Err(CaptureError::InitializationFailed(
            REASON.to_owned(),
        ))))
    }
}

impl RegionCapturePort for NotAvailable {
    fn display_layout<'a, 'r>(&'a self) -> Reply<'r, Result<Vec<DisplayLayout>, ApplicationError>>
    where
        'a: 'r,
        Self: 'r,
    {
        Box::pin(ready(Err(ApplicationError::Adapter(REASON.to_owned()))))
    }

    fn open_region<'a, 's, 'r>(
        &'a self,
        _source: &'s VideoCaptureSourceDescriptor,
        _config: VideoCaptureConfig,
        _region: CaptureRegion,
    ) -> Reply<'r, Result<VideoCaptureOpenResult, CaptureError>>
    where
        'a: 'r,
        's: 'r,
        Self: 'r,
    {
        Box::pin(ready(Err(CaptureError::InitializationFailed(
            REASON.to_owned(),
        ))))
    }
}
