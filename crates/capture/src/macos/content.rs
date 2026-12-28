//! What ScreenCaptureKit can capture: its own objects for the display or
//! window a source names.
//!
//! Asking for them makes macOS prompt when screen recording was never
//! allowed, so it is asked only once the permission is there.

use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCShareableContent, SCStreamErrorCode, SCWindow};
use openrecord_application::ports::capture::{CaptureError, PermissionKind};

use super::{MacOsCapturePort, Target};

/// How long ScreenCaptureKit may take to answer.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// An object of ScreenCaptureKit handed from the queue that answers to the
/// thread that asked.
struct Handed<T>(T);

// SAFETY: the objects handed over are immutable once made
// (`SCShareableContent`), and each is used by one thread at a time: the
// queue lets go of it before the other thread takes it.
unsafe impl<T> Send for Handed<T> {}

/// Everything ScreenCaptureKit can capture now, windows on other desktops
/// included.
fn shareable() -> Result<Retained<SCShareableContent>, CaptureError> {
    let (answer, answered) = crossbeam_channel::bounded(1);
    let handler = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: null or a live object, kept past this call by the
            // count added here.
            let content = unsafe { Retained::retain(content) };
            // SAFETY: null or a live error for the length of this call.
            let code = unsafe { error.as_ref() }.map(NSError::code);
            let _ = answer.try_send(Handed(content.ok_or(code)));
        },
    );
    // SAFETY: the block only uses a channel, which any thread may.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, false, &handler,
        );
    }
    let Handed(content) = answered
        .recv_timeout(ANSWER_WAIT)
        .map_err(|_| CaptureError::InitializationFailed("macOS did not list the screen".into()))?;
    content.map_err(|code| stream_error("listing the screen", code.unwrap_or_default()))
}

/// What the stream of `target`, whose number macOS knows as `number`,
/// shows.
pub(super) fn filter(
    target: &Target,
    number: u32,
) -> Result<Retained<SCContentFilter>, CaptureError> {
    match target {
        Target::Display { .. } => display_filter(number),
        Target::Window { .. } => window_filter(number),
    }
}

/// The whole of the display `id`, with every window on it.
fn display_filter(id: u32) -> Result<Retained<SCContentFilter>, CaptureError> {
    let content = shareable()?;
    // SAFETY: reads of immutable objects.
    let display = unsafe { content.displays() }
        .iter()
        .find(|display| unsafe { display.displayID() } == id)
        .ok_or(CaptureError::SourceClosed)?;
    // SAFETY: a display macOS listed, and no window left out.
    Ok(unsafe {
        SCContentFilter::initWithDisplay_excludingWindows(
            SCContentFilter::alloc(),
            &display,
            &NSArray::<SCWindow>::new(),
        )
    })
}

/// The window `number`, wherever it is and whatever covers it.
fn window_filter(number: u32) -> Result<Retained<SCContentFilter>, CaptureError> {
    let content = shareable()?;
    // SAFETY: reads of immutable objects.
    let window = unsafe { content.windows() }
        .iter()
        .find(|window| unsafe { window.windowID() } == number)
        // It was there a moment ago: macOS keeps it from being captured.
        .ok_or(CaptureError::WindowRefused)?;
    // SAFETY: a window macOS listed.
    Ok(unsafe {
        SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &window)
    })
}

/// The port error for an error of ScreenCaptureKit, by its code alone: its
/// words may name a window.
pub(super) fn stream_error(action: &str, code: isize) -> CaptureError {
    let is = |known: SCStreamErrorCode| known.0 == code;
    if is(SCStreamErrorCode::UserDeclined) {
        CaptureError::PermissionDenied(PermissionKind::ScreenCapture)
    } else if is(SCStreamErrorCode::NoCaptureSource) || is(SCStreamErrorCode::UserStopped) {
        CaptureError::SourceClosed
    } else {
        CaptureError::BackendError {
            backend: MacOsCapturePort::BACKEND.into(),
            message: format!("{action} failed with ScreenCaptureKit error {code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_told_apart_by_their_code() {
        assert!(matches!(
            stream_error("starting", -3801),
            CaptureError::PermissionDenied(PermissionKind::ScreenCapture)
        ));
        assert!(matches!(
            stream_error("starting", -3815),
            CaptureError::SourceClosed
        ));
        assert_eq!(
            stream_error("starting the capture", -3802).to_string(),
            "backend macos.screencapturekit failed: starting the capture failed with \
             ScreenCaptureKit error -3802"
        );
    }
}
