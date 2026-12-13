//! Keeping the window's blurred backdrop while the window changes size
//! (ADR-0032).
//!
//! GPUI asks each system compositor for its native blur: the accent acrylic
//! or Mica on Windows, an `NSVisualEffectView` on macOS, the KDE blur
//! protocol on Wayland. The Windows compositor drops that blur for as long
//! as it animates a maximize or a restore, so while the backdrop is blurred
//! the window changes size without the animation. The [`WindowBackdrop`]
//! port says whether the compositor needs that.

use std::sync::Arc;

use gpui::{App, Window, WindowBackgroundAppearance};
use openrecord_application::ports::window_backdrop::{
    NativeWindow, ToolkitBackdrop, WindowBackdrop,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::services::UiServices;
use crate::theme::ThemeSettings;

/// Whether the window may animate its size changes with `settings`: only
/// when the compositor blurs nothing behind it.
pub(crate) fn animate_resizes(settings: ThemeSettings) -> bool {
    matches!(
        settings.background_appearance(),
        WindowBackgroundAppearance::Opaque | WindowBackgroundAppearance::Transparent
    )
}

/// Tell the compositor, through `backdrop`, whether `window` animates its
/// size changes. `applied` is what it was last told, if it took it; the
/// result is what it is now told. Asks again only on a change.
pub(crate) fn sync(
    window: Option<NativeWindow>,
    backdrop: &dyn WindowBackdrop,
    applied: Option<bool>,
    animate: bool,
) -> Option<bool> {
    if applied == Some(animate) {
        return applied;
    }
    match window {
        Some(window) if backdrop.animate_resizes(window, animate) => Some(animate),
        _ => applied,
    }
}

/// The operating-system handle of `window`, where the port knows the
/// system: the `HWND` on Windows.
pub(crate) fn native_window(window: &Window) -> Option<NativeWindow> {
    // `Window` has an inherent `window_handle` too: call the trait's.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(NativeWindow::from_raw(win32.hwnd.get())),
        _ => None,
    }
}

/// The port the composition root wired, or none outside the app.
pub(crate) fn port(cx: &App) -> Arc<dyn WindowBackdrop> {
    cx.try_global::<UiServices>().map_or_else(
        || Arc::new(ToolkitBackdrop) as Arc<dyn WindowBackdrop>,
        |services| Arc::clone(&services.window_backdrop),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::theme::{BlurMaterial, Percent};

    const WINDOW: NativeWindow = NativeWindow::from_raw(7);

    /// A compositor that takes the setting or not, and records it.
    struct FakeBackdrop {
        takes: bool,
        told: Mutex<Vec<bool>>,
    }

    impl FakeBackdrop {
        fn new(takes: bool) -> Self {
            Self {
                takes,
                told: Mutex::new(Vec::new()),
            }
        }

        fn told(&self) -> Vec<bool> {
            self.told.lock().expect("the record lock").clone()
        }
    }

    impl WindowBackdrop for FakeBackdrop {
        fn animate_resizes(&self, window: NativeWindow, animate: bool) -> bool {
            assert_eq!(window, WINDOW);
            self.told.lock().expect("the record lock").push(animate);
            self.takes
        }
    }

    fn with(material: BlurMaterial, blur: u8, opaque: bool) -> ThemeSettings {
        ThemeSettings {
            material,
            blur: Percent::new(blur),
            opaque,
            ..ThemeSettings::default()
        }
    }

    #[test]
    fn only_a_blurred_backdrop_stops_the_resize_animation() {
        assert!(!animate_resizes(with(BlurMaterial::Acrylic, 20, false)));
        assert!(!animate_resizes(with(BlurMaterial::Mica, 20, false)));
        assert!(animate_resizes(with(BlurMaterial::Acrylic, 0, false)));
        assert!(animate_resizes(with(BlurMaterial::Acrylic, 20, true)));
    }

    #[test]
    fn the_compositor_is_told_once_per_change() {
        let backdrop = FakeBackdrop::new(true);
        let applied = sync(Some(WINDOW), &backdrop, None, false);
        assert_eq!(applied, Some(false));
        let applied = sync(Some(WINDOW), &backdrop, applied, false);
        assert_eq!(applied, Some(false));
        let applied = sync(Some(WINDOW), &backdrop, applied, true);
        assert_eq!(applied, Some(true));
        assert_eq!(backdrop.told(), [false, true]);
    }

    #[test]
    fn a_refused_setting_is_asked_again_on_the_next_change() {
        let backdrop = FakeBackdrop::new(false);
        let applied = sync(Some(WINDOW), &backdrop, None, false);
        assert_eq!(applied, None);
        let applied = sync(Some(WINDOW), &backdrop, applied, true);
        assert_eq!(applied, None);
        assert_eq!(backdrop.told(), [false, true]);
    }

    #[test]
    fn without_a_native_window_nothing_is_asked() {
        let backdrop = FakeBackdrop::new(true);
        assert_eq!(sync(None, &backdrop, None, false), None);
        assert_eq!(backdrop.told(), [] as [bool; 0]);
    }
}
