//! The requests to quit that no window hears (ADR-0489): on macOS, Quit in
//! the Dock's menu and the ones of other programs, which end the process
//! without a word to the window.

use openrecord_application::ports::system_quit::SystemQuit;

#[cfg(target_os = "macos")]
mod macos;

/// The system's requests to quit.
#[derive(Debug)]
pub struct SystemQuitRequests(());

impl SystemQuitRequests {
    /// Hear them. To call before the interface starts, as the system looks
    /// at who answers when it does. `None` where the window hears every
    /// request.
    pub fn hear() -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            macos::answer().then_some(Self(()))
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }
}

impl SystemQuit for SystemQuitRequests {
    fn ask_first(&self, may_quit: Box<dyn FnMut() -> bool>) {
        #[cfg(target_os = "macos")]
        macos::ask(may_quit);
        #[cfg(not(target_os = "macos"))]
        drop(may_quit);
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn the_window_hears_every_request_here() {
        assert!(SystemQuitRequests::hear().is_none());
    }
}
