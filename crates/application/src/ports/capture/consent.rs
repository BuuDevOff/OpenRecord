//! Capture consent: a capture opens only the way the system allows it
//! (ADR-0132, `TASK.md` 4.9).
//!
//! [`open_with_consent`] reads the system's answer for the permission a
//! source needs before it opens the source:
//!
//! - refused: nothing opens, and the caller gets
//!   [`CaptureError::PermissionDenied`];
//! - granted, or never asked yet: the source opens once. A system that
//!   asks the user does so while the source opens (the macOS Screen
//!   Recording prompt, the Linux ScreenCast portal's picker); the answer
//!   is the system's, not ours;
//! - the system cannot say: the source opens once, and the system's own
//!   check at open time stays the gate.
//!
//! An open the system refuses is returned as it is. It is never retried,
//! and no other source, backend or capture method is tried in its place:
//! falling back from a refused or protected capture to another way of
//! reading the same pixels would be working around the user's or the
//! content owner's choice.
//!
//! Protected content is the platform's business too. A window that asks
//! not to be captured, or a surface holding DRM-protected video, reaches
//! us as the platform renders it for capture (black, or left out of the
//! picture), and those frames are recorded as they arrive.

use super::{
    CaptureError, PermissionKind, PermissionState, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};

/// The permission a source of `kind` needs; `None` for synthetic test
/// sources, which read nothing of the user's, and for a canvas, which is
/// drawn from sources that were each opened with their own permission.
#[must_use]
pub fn permission_for(kind: VideoSourceKind) -> Option<PermissionKind> {
    match kind {
        VideoSourceKind::Display | VideoSourceKind::Window | VideoSourceKind::Game => {
            Some(PermissionKind::ScreenCapture)
        }
        VideoSourceKind::Camera | VideoSourceKind::CaptureCard => Some(PermissionKind::Camera),
        VideoSourceKind::SyntheticTest | VideoSourceKind::Canvas => None,
    }
}

/// Open `source` on `port` once, unless the system refuses the permission
/// it needs; see the module documentation.
///
/// # Errors
///
/// [`CaptureError::PermissionDenied`] without opening anything when the
/// system refuses the permission, and whatever the port's
/// [`open`](VideoCapturePort::open) returns otherwise.
pub async fn open_with_consent<P>(
    port: &P,
    source: &VideoCaptureSourceDescriptor,
    config: VideoCaptureConfig,
) -> Result<VideoCaptureOpenResult, CaptureError>
where
    P: VideoCapturePort + ?Sized,
{
    if let Some(kind) = permission_for(source.kind) {
        if let Ok(PermissionState::Denied) = port.permission_state(kind).await {
            return Err(CaptureError::PermissionDenied(kind));
        }
    }
    port.open(source, config).await
}

#[cfg(test)]
mod tests;
