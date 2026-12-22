//! How Windows shows a window to capture (ADR-0132, ADR-0197).
//!
//! A window can ask the system to draw it black in captures
//! (`WDA_MONITOR`) or to leave it out of them (`WDA_EXCLUDEFROMCAPTURE`,
//! Windows 10 version 2004 and later). This reads that setting with
//! `GetWindowDisplayAffinity`, for the source tree to say why a window
//! source shows black or nothing. It only reads: Open Record never
//! changes another window's protection, and a protected picture is
//! recorded as the system delivers it. Content protected by hardware DRM
//! is not visible here.

use openrecord_application::ports::source_status::{CaptureProtection, ContentProtectionProbe};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR,
};

use super::top_windows::{hwnd, still_open};
use super::{parse_id, TargetKey};

/// Reads a window source's display affinity. Two user32 queries to check
/// the window is still the one the key names, then one more: cheap enough
/// to call once a second per window source.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsContentProtection;

impl WindowsContentProtection {
    /// A probe.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ContentProtectionProbe for WindowsContentProtection {
    fn window_protection(&self, key: &str) -> CaptureProtection {
        let Some(TargetKey::Window { handle, process_id }) = parse_id(key) else {
            return CaptureProtection::Visible;
        };
        if !still_open(handle, process_id) {
            return CaptureProtection::Visible;
        }
        let mut affinity = 0_u32;
        // SAFETY: the call accepts any window handle (it fails for one that
        // names no window) and the out-pointer is valid for one write.
        let read = unsafe { GetWindowDisplayAffinity(hwnd(handle), &raw mut affinity) };
        if read.is_err() {
            return CaptureProtection::Visible;
        }
        protection_of(affinity)
    }
}

/// What a display affinity means for capture. Values Windows does not
/// document read as visible.
fn protection_of(affinity: u32) -> CaptureProtection {
    if affinity == WDA_EXCLUDEFROMCAPTURE.0 {
        CaptureProtection::Excluded
    } else if affinity == WDA_MONITOR.0 {
        CaptureProtection::DrawnBlack
    } else {
        CaptureProtection::Visible
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::WDA_NONE;

    use super::*;

    #[test]
    fn each_affinity_reads_as_what_capture_shows() {
        assert_eq!(protection_of(WDA_NONE.0), CaptureProtection::Visible);
        assert_eq!(protection_of(WDA_MONITOR.0), CaptureProtection::DrawnBlack);
        assert_eq!(
            protection_of(WDA_EXCLUDEFROMCAPTURE.0),
            CaptureProtection::Excluded
        );
        assert_eq!(protection_of(0x42), CaptureProtection::Visible);
    }

    #[test]
    fn keys_that_name_no_open_window_read_as_visible() {
        let probe = WindowsContentProtection::new();
        for key in [
            "",
            "windows.display:0",
            "not a key",
            "windows.window:0:1",
            // A handle no window has, in the live part of a full key.
            "windows.window:7ffffff0:1?image=a.exe&class=B",
        ] {
            assert_eq!(probe.window_protection(key), CaptureProtection::Visible);
        }
    }
}
