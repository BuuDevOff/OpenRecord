//! What the user does with the keyboard, the mouse and the gamepads, for
//! the plugins that show it (ADR-0461).
//!
//! On Windows, [`SystemInputWatcher`] asks for Raw Input on a hidden
//! window of a thread of its own: no hook in the path of the keys, and
//! nothing asked again and again. The gamepads are read through XInput, 60
//! times a second and only while one is connected. Another thread is told
//! by UI Automation what has the focus, so that nothing is told of a
//! password. All of it exists only while a watch is held.
//!
//! On Linux and macOS nothing is watched, and
//! [`unavailable`](InputWatcher::unavailable) says why.
//!
//! Nothing here logs, writes or keeps what is typed: a test reads none of
//! this computer's keys either.

#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::Arc;

use openrecord_application::ports::input_watch::{
    InputKinds, InputSink, InputUnavailable, InputWatch, InputWatcher,
};

mod keys;
mod mouse;
mod pads;
mod privacy;
#[cfg(windows)]
mod win32;

/// The keyboard, the mouse and the gamepads of this computer.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemInputWatcher;

impl InputWatcher for SystemInputWatcher {
    fn unavailable(&self) -> Option<InputUnavailable> {
        if cfg!(windows) {
            None
        } else if cfg!(target_os = "macos") {
            Some(InputUnavailable::MacOs)
        } else {
            Some(InputUnavailable::Linux)
        }
    }

    fn watch(
        &self,
        kinds: InputKinds,
        sink: Arc<dyn InputSink>,
    ) -> Result<InputWatch, InputUnavailable> {
        #[cfg(windows)]
        return win32::watch(kinds, sink);
        #[cfg(not(windows))]
        {
            let _ = (kinds, sink);
            Err(self.unavailable().unwrap_or(InputUnavailable::Failed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_is_watched() {
        let why = SystemInputWatcher.unavailable();
        assert_eq!(why.is_none(), cfg!(windows));
    }
}
