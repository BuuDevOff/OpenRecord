//! Global hotkeys on Linux (ADR-0397): grabbed on an X11 desktop, asked of
//! the desktop's portal on a Wayland one.
//!
//! A Wayland desktop gives no program the keys of another. Grabbing them on
//! its X server for older programs would work over those programs only: it
//! is not done.

mod portal;
mod x11;

use openrecord_application::ports::global_hotkeys::{
    HotkeyBinding, HotkeyError, HotkeyRegistration,
};
use tracing::info;

use crate::dbus::Bus;

/// The desktop Open Record runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Session {
    Wayland,
    X11,
    None,
}

impl Session {
    /// Read from the environment, as the capture crate does.
    fn of(variable: impl Fn(&str) -> Option<String>) -> Self {
        let is_set = |name| variable(name).is_some_and(|value| !value.is_empty());
        // A Wayland desktop also sets DISPLAY, for X11 programs.
        match variable("XDG_SESSION_TYPE").as_deref() {
            Some("wayland") => Self::Wayland,
            _ if is_set("WAYLAND_DISPLAY") => Self::Wayland,
            _ if is_set("DISPLAY") => Self::X11,
            _ => Self::None,
        }
    }
}

/// Register `bindings` where the desktop allows it. `freed` runs once they
/// are given back, as the registration is dropped.
pub(super) fn register(
    bindings: &[HotkeyBinding],
    freed: impl FnOnce() + Send + 'static,
) -> Result<HotkeyRegistration, HotkeyError> {
    match Session::of(|name| std::env::var(name).ok()) {
        Session::X11 => x11::register(None, bindings, freed),
        Session::Wayland => portal::register(&Bus::Session, bindings, freed),
        Session::None => {
            info!("no global shortcuts: there is no desktop session");
            Err(HotkeyError::Unavailable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_is_read_from_the_environment() {
        let of = |set: &[(&str, &str)]| {
            Session::of(|name| {
                let found = set.iter().find(|(key, _)| *key == name);
                found.map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(
            of(&[("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")]),
            Session::Wayland
        );
        assert_eq!(
            of(&[("XDG_SESSION_TYPE", "wayland"), ("DISPLAY", ":0")]),
            Session::Wayland
        );
        assert_eq!(
            of(&[("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")]),
            Session::X11
        );
        assert_eq!(
            of(&[("XDG_SESSION_TYPE", "tty"), ("DISPLAY", "")]),
            Session::None
        );
    }
}
