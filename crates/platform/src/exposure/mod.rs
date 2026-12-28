//! Whether a region of one of the app's windows can be seen: the platform
//! implementation of [`ExposureTracker`] (ADR-0034).
//!
//! GPUI reports a window as hidden only when it is minimised or not shown.
//! On Windows it has no occlusion notification, so a window under another
//! one, a cloaked window, a display turned off or a locked session all
//! read as visible to it. [`SystemExposureTracker`] tells those apart on
//! Windows:
//!
//! - **Occlusion.** The watched region is mapped to the screen, clipped to
//!   the displays, and every opaque top-level window above the watched one
//!   in Z order is taken away from it, by its DWM frame. Covered means
//!   nothing is left. Windows that are not shown, minimised or cloaked,
//!   click-through windows, layered windows that are not clearly opaque,
//!   empty windows, the shell's desktop window and the windows of the
//!   watched window's own process never cover.
//! - **Triggers.** Out-of-context WinEvent hooks on a dedicated thread
//!   with a message loop: foreground, move and size end, minimise start
//!   and end, show, hide and reorder, location changes of top-level
//!   windows, cloak and uncloak. Checks are spaced at least 16 ms apart
//!   while every region is drawn; a region that is not drawn is checked at
//!   once on a change, and every 2 s without one.
//! - **Display and session.** `GUID_SESSION_DISPLAY_STATUS` power
//!   notifications and `WTSRegisterSessionNotification`, received by a
//!   hidden window of the same thread.
//!
//! - **Refresh rate.** The display that holds most of the watched window
//!   (`MonitorFromWindow` of that window, never of the pointer or of the
//!   foreground window) is looked up at each check while the region is
//!   drawn, so a window moved to another display is followed from the same
//!   events. The rate of a display is kept for 2 s of events, and read again after
//!   `WM_DISPLAYCHANGE` (a mode changed, a display plugged or unplugged),
//!   which the hidden window receives (ADR-0372).
//!
//! On an X11 desktop (ADR-0398) the window is minimised when its manager
//! says so (`_NET_WM_STATE_HIDDEN`), hidden when it is not shown, covered
//! when the server says that nothing of it shows (`VisibilityNotify`,
//! which a compositor silences: the window then counts as visible), and
//! the region off screen when it is on no monitor. On macOS the window
//! server tells whether anything of the window shows (`occlusionState`).
//! Both tell the refresh rate of the display that holds most of the window.
//!
//! A locked session and a display turned off (ADR-0409) are told on Linux
//! by logind and the desktop's screen saver, on X11 and Wayland, and by the
//! X server's DPMS; on macOS by the window server's session and by the
//! workspace's notices.
//!
//! When unsure, the answer is "visible". Wayland tells a program nothing of
//! where its window is or what covers it: while the session is neither
//! locked nor blanked the answer there is [`Exposure::Unknown`], and
//! callers rely on GPUI's own visibility.
//!
//! The rectangle arithmetic ([`region`]), the decisions ([`occlusion`]) and
//! the schedule ([`schedule`]) are pure and tested on every platform.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, test))]
mod occlusion;
#[cfg(any(windows, test))]
mod region;
#[cfg(any(windows, target_os = "linux", test))]
mod schedule;
#[cfg(target_os = "linux")]
mod session;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "macos")]
use self::macos as system;
#[cfg(windows)]
use self::windows as system;
#[cfg(target_os = "linux")]
use self::x11 as system;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use openrecord_application::ports::exposure::UnknownExposure;
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
};

/// The operating system's exposure tracker. See the module documentation.
///
/// Creating one is cheap: the thread and its hooks start with the first
/// watch and end with the last one. On macOS there is no thread: AppKit
/// tells the main one, on which regions must be watched.
#[derive(Debug)]
pub struct SystemExposureTracker {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    inner: system::Tracker,
}

impl SystemExposureTracker {
    /// A tracker for the windows of this desktop.
    #[must_use]
    pub fn new() -> Self {
        Self {
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            inner: system::Tracker::new(),
        }
    }

    /// One check of `region` of `window`, now, on the calling thread: what
    /// the tracker's thread does after each change, without the display
    /// and session state, which only its notifications tell. For
    /// diagnostics and measurements; views use [`ExposureTracker::watch`].
    #[must_use]
    pub fn check_now(window: NativeWindow, region: ClientRect) -> Exposure {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            system::check_now(window, region)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (window, region);
            Exposure::Unknown
        }
    }
}

impl Default for SystemExposureTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ExposureTracker for SystemExposureTracker {
    fn watch(&self, window: NativeWindow, region: ClientRect) -> ExposureWatch {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            self.inner.watch(window, region)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            UnknownExposure.watch(window, region)
        }
    }
}
