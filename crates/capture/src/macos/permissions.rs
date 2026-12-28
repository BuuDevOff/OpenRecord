//! The macOS permissions capture needs: Screen Recording and Camera
//! (ADR-0385).
//!
//! Reading a permission never shows anything. macOS is asked to prompt only
//! when a source is opened, and prompts once in the life of an
//! installation: after that, only System Settings changes the answer.
//!
//! Core Graphics says whether screen recording is allowed, not whether the
//! user was ever asked. Until this process has asked, a missing permission
//! therefore reads as [`PermissionState::NotDetermined`], so that opening a
//! source reaches the prompt; once it has asked, as
//! [`PermissionState::Denied`]. A permission given while the app runs may
//! count only after the app is opened again, which
//! [`SCREEN_RECORDING_HELP`] says.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeVideo};
use objc2_core_graphics::{CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess};
use objc2_foundation::{ns_string, NSBundle};
use openrecord_application::ports::capture::{PermissionKind, PermissionState};
use tracing::info;

/// What to tell the user when screen recording is not allowed.
pub const SCREEN_RECORDING_HELP: &str = "macOS does not allow Open Record to record the screen. \
     Turn it on in System Settings > Privacy & Security > Screen & System Audio Recording, \
     then quit Open Record and open it again.";

/// What to tell the user when the camera is not allowed.
pub const CAMERA_HELP: &str = "macOS does not allow Open Record to use the camera. \
     Turn it on in System Settings > Privacy & Security > Camera.";

/// The page of System Settings with the screen recording permission.
pub const SCREEN_RECORDING_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

/// The page of System Settings with the camera permission.
pub const CAMERA_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera";

/// How long opening a camera waits for the user to answer the prompt. The
/// session that opens it tries again by itself later.
const CAMERA_ANSWER_WAIT: Duration = Duration::from_secs(15);

/// Whether this process asked macOS for screen recording.
static SCREEN_ASKED: AtomicBool = AtomicBool::new(false);

/// What to tell the user when `kind` is refused, and the address of the
/// page of System Settings that changes it; `None` for the permissions of
/// sound, which this crate does not ask for.
#[must_use]
pub fn help(kind: PermissionKind) -> Option<(&'static str, &'static str)> {
    match kind {
        PermissionKind::ScreenCapture => Some((SCREEN_RECORDING_HELP, SCREEN_RECORDING_SETTINGS)),
        PermissionKind::Camera => Some((CAMERA_HELP, CAMERA_SETTINGS)),
        PermissionKind::Microphone
        | PermissionKind::SystemAudio
        | PermissionKind::ApplicationAudio => None,
    }
}

/// Where the screen recording permission stands. Shows nothing.
#[must_use]
pub fn screen_recording() -> PermissionState {
    screen_state(
        CGPreflightScreenCaptureAccess(),
        SCREEN_ASKED.load(Ordering::Acquire),
    )
}

const fn screen_state(allowed: bool, asked: bool) -> PermissionState {
    match (allowed, asked) {
        (true, _) => PermissionState::Granted,
        (false, true) => PermissionState::Denied,
        (false, false) => PermissionState::NotDetermined,
    }
}

/// Whether the screen may be recorded now, after asking macOS to prompt if
/// this process has not yet. The prompt does not wait for its answer.
pub(super) fn ask_for_screen_recording() -> bool {
    if CGPreflightScreenCaptureAccess() {
        return true;
    }
    if SCREEN_ASKED.swap(true, Ordering::AcqRel) {
        return false;
    }
    info!("asking macOS for the screen recording permission");
    CGRequestScreenCaptureAccess()
}

/// Where the camera permission stands. Shows nothing.
#[must_use]
pub fn camera() -> PermissionState {
    // SAFETY: a constant string of AVFoundation, set for as long as it is
    // loaded.
    let Some(video) = (unsafe { AVMediaTypeVideo }) else {
        return PermissionState::Denied;
    };
    // SAFETY: video is one of the two media types the call accepts.
    camera_state(unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) })
}

fn camera_state(status: AVAuthorizationStatus) -> PermissionState {
    match status {
        AVAuthorizationStatus::Authorized => PermissionState::Granted,
        AVAuthorizationStatus::NotDetermined => PermissionState::NotDetermined,
        // Denied by the user, or restricted by a profile.
        _ => PermissionState::Denied,
    }
}

/// Whether the camera may be used now, after asking macOS to prompt if the
/// user was never asked, and waiting a moment for the answer.
pub(super) fn ask_for_camera() -> bool {
    match camera() {
        PermissionState::Granted => return true,
        PermissionState::Denied => return false,
        PermissionState::NotDetermined => {}
    }
    if !may_ask_for_camera() {
        info!("this bundle does not say why it uses the camera: macOS is not asked");
        return false;
    }
    // SAFETY: as in `camera`.
    let Some(video) = (unsafe { AVMediaTypeVideo }) else {
        return false;
    };
    info!("asking macOS for the camera permission");
    let (answer, answered) = crossbeam_channel::bounded(1);
    let handler = RcBlock::new(move |granted: Bool| {
        let _ = answer.try_send(granted.as_bool());
    });
    // SAFETY: video is an accepted media type; the block only uses a
    // channel, which any thread may.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &handler) };
    answered.recv_timeout(CAMERA_ANSWER_WAIT).unwrap_or(false)
}

/// macOS ends an app that asks for the camera without saying why in its
/// `Info.plist`. A program without a bundle, run from a terminal, asks in
/// the terminal's name.
fn may_ask_for_camera() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_none()
        || bundle
            .objectForInfoDictionaryKey(ns_string!("NSCameraUsageDescription"))
            .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_permission_is_a_refusal_only_once_asked_for() {
        assert_eq!(screen_state(true, false), PermissionState::Granted);
        assert_eq!(screen_state(true, true), PermissionState::Granted);
        // Opening a source must reach the prompt.
        assert_eq!(screen_state(false, false), PermissionState::NotDetermined);
        assert_eq!(screen_state(false, true), PermissionState::Denied);
    }

    #[test]
    fn a_restricted_camera_is_refused() {
        assert_eq!(
            camera_state(AVAuthorizationStatus::Authorized),
            PermissionState::Granted
        );
        assert_eq!(
            camera_state(AVAuthorizationStatus::NotDetermined),
            PermissionState::NotDetermined
        );
        for refused in [
            AVAuthorizationStatus::Denied,
            AVAuthorizationStatus::Restricted,
        ] {
            assert_eq!(camera_state(refused), PermissionState::Denied);
        }
    }

    #[test]
    fn only_the_permissions_asked_for_here_have_help() {
        let (sentence, page) = help(PermissionKind::ScreenCapture).unwrap();
        assert!(sentence.contains("open it again"));
        assert!(page.ends_with("Privacy_ScreenCapture"));
        assert!(help(PermissionKind::Camera).is_some());
        assert!(help(PermissionKind::Microphone).is_none());
    }
}
