//! Keeping the blurred backdrop of the app window while it changes size
//! (ADR-0032).
//!
//! Windows stops blurring a window's backdrop while DWM animates the window
//! between sizes; [`SystemWindowBackdrop`] turns that animation off when
//! asked. On macOS and Linux the compositor keeps its blur through resizes
//! (not verified on those systems yet), so the adapter declines there.

use openrecord_application::ports::window_backdrop::{NativeWindow, WindowBackdrop};

#[cfg(windows)]
mod win32;

/// The operating system's compositor settings for the window backdrop.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemWindowBackdrop;

impl SystemWindowBackdrop {
    /// The adapter for this operating system.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl WindowBackdrop for SystemWindowBackdrop {
    fn animate_resizes(&self, window: NativeWindow, animate: bool) -> bool {
        #[cfg(windows)]
        {
            win32::set_transitions(window.raw(), animate)
        }
        #[cfg(not(windows))]
        {
            let _ = (window, animate);
            false
        }
    }

    fn round_corners(&self, window: NativeWindow) -> bool {
        #[cfg(windows)]
        {
            win32::round_corners(window.raw())
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_does_not_exist_takes_no_setting() {
        // No window has the null handle: DWM refuses it on Windows, and
        // other systems take no setting at all.
        let nothing = NativeWindow::from_raw(0);
        assert!(!SystemWindowBackdrop::new().animate_resizes(nothing, false));
        assert!(!SystemWindowBackdrop::new().animate_resizes(nothing, true));
        assert!(!SystemWindowBackdrop::new().round_corners(nothing));
    }
}
