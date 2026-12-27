//! Keeping the blurred backdrop of an app window while it changes size
//! (ADR-0032).
//!
//! Only the system compositor can blur what lies behind a window, and the
//! UI toolkit already asks each compositor for it. The Windows compositor
//! stops blurring a window's backdrop for as long as it animates the window
//! between sizes (maximize, restore): what lies behind shows sharp for 0.1
//! to 0.3 s. Moving between sizes without that animation keeps the blur.
//! Other compositors are expected to keep their blur through resizes, and
//! their adapters decline.

/// The radius the Windows 11 compositor rounds a window by, in logical
/// pixels.
pub const CORNER_RADIUS: f32 = 8.0;

/// A native top-level window, opaque to the application layer: the `HWND`
/// on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWindow(isize);

impl NativeWindow {
    /// The window the platform names `raw`.
    #[must_use]
    pub const fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    /// The platform's name for the window.
    #[must_use]
    pub const fn raw(self) -> isize {
        self.0
    }
}

/// The compositor's handling of a window's blurred backdrop.
pub trait WindowBackdrop: Send + Sync {
    /// Whether the compositor animates `window` when it changes size,
    /// maximizing and restoring included. `false` keeps the backdrop
    /// blurred throughout, where the compositor drops the blur while it
    /// animates. Returns `true` when the compositor took the setting, `false`
    /// where it has no such setting or no such window.
    fn animate_resizes(&self, window: NativeWindow, animate: bool) -> bool;

    /// Round the corners of `window` while it is neither maximized nor full
    /// screen (ADR-0374). `true` when the compositor cuts them, by
    /// [`CORNER_RADIUS`]; `false` where it has no such setting: what the
    /// window draws must then stay square.
    fn round_corners(&self, window: NativeWindow) -> bool {
        let _ = window;
        false
    }
}

/// Leaves the compositor's defaults: the default where no adapter is wired,
/// and on systems whose compositor keeps the blur through resizes.
#[derive(Debug, Clone, Copy, Default)]
pub struct ToolkitBackdrop;

impl WindowBackdrop for ToolkitBackdrop {
    fn animate_resizes(&self, _window: NativeWindow, _animate: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_native_window_keeps_its_handle() {
        assert_eq!(NativeWindow::from_raw(-42).raw(), -42);
    }

    #[test]
    fn the_toolkit_backdrop_always_declines() {
        let window = NativeWindow::from_raw(1);
        assert!(!ToolkitBackdrop.animate_resizes(window, false));
        assert!(!ToolkitBackdrop.animate_resizes(window, true));
        assert!(!ToolkitBackdrop.round_corners(window));
    }
}
