//! What the user does with the keyboard, the mouse and the gamepads, for
//! the plugins that show it (ADR-0461).
//!
//! An adapter watches only between [`InputWatcher::watch`] and the drop of
//! the [`InputWatch`] it gives. It keeps nothing, logs nothing of what it
//! sees, and says when what is typed is not to be told to anyone.

use std::fmt;
use std::sync::Arc;

/// What is watched, or asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct InputKinds {
    /// The keys.
    pub keyboard: bool,
    /// The buttons, the moves and the wheel of the mouse.
    pub mouse: bool,
    /// The gamepads.
    pub gamepads: bool,
}

impl InputKinds {
    /// Whether it is anything at all.
    #[must_use]
    pub const fn any(self) -> bool {
        self.keyboard || self.mouse || self.gamepads
    }

    /// What `self` or `other` has.
    #[must_use]
    pub const fn or(self, other: Self) -> Self {
        Self {
            keyboard: self.keyboard || other.keyboard,
            mouse: self.mouse || other.mouse,
            gamepads: self.gamepads || other.gamepads,
        }
    }

    /// Whether `event` is of one of them.
    #[must_use]
    pub const fn has(self, event: &InputEvent) -> bool {
        match event {
            InputEvent::Key { .. } => self.keyboard,
            InputEvent::Button { .. } | InputEvent::Move { .. } | InputEvent::Wheel { .. } => {
                self.mouse
            }
            InputEvent::PadButton { .. } | InputEvent::PadAxis { .. } => self.gamepads,
        }
    }
}

/// One thing the user did, by its place and never by what it writes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// A key.
    Key {
        /// Its place, the `code` of the web: `KeyA`, `ShiftLeft`.
        code: &'static str,
        /// Whether it is held.
        down: bool,
    },
    /// A button of the mouse.
    Button {
        /// 1 left, 2 right, 3 middle, 4 back, 5 forward.
        button: u8,
        /// Whether it is held.
        down: bool,
    },
    /// How far the mouse moved.
    Move {
        /// To the right.
        dx: i32,
        /// Down.
        dy: i32,
    },
    /// The wheel, 120 for a step.
    Wheel {
        /// Down.
        dy: i32,
    },
    /// A button of a gamepad.
    PadButton {
        /// Which gamepad, from 0.
        pad: u8,
        /// `south`, `l1`, `start` and so on.
        button: &'static str,
        /// Whether it is held.
        down: bool,
    },
    /// An axis of a gamepad.
    PadAxis {
        /// Which gamepad, from 0.
        pad: u8,
        /// `lx`, `ly`, `rx`, `ry`, `l2` or `r2`.
        axis: &'static str,
        /// -32767 to 32767; down and right are more.
        value: i16,
    },
}

/// Never says which key: whatever prints one, a log or a crash report,
/// says nothing of what was typed.
impl fmt::Debug for InputEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InputEvent(..)")
    }
}

/// Where an adapter hands what it sees, from any thread of its own. Both
/// calls return at once.
pub trait InputSink: Send + Sync {
    /// The user did `event`. Repeats of a held key may come: they are left
    /// out later.
    fn event(&self, event: InputEvent);

    /// Whether what is typed now is the user's own business: a password
    /// field has the focus, the computer is locked, or the adapter cannot
    /// tell. It is until the adapter first says otherwise.
    fn private(&self, private: bool);
}

/// Why nothing can be watched here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputUnavailable {
    /// This build, or this view, has no way to do it.
    NotInThisBuild,
    /// Linux: Wayland tells a program nothing of the keys of others, and
    /// reading the devices needs rights over every key of the computer.
    Linux,
    /// macOS: it needs the permission Input Monitoring, which this version
    /// does not ask for.
    MacOs,
    /// The system refused, or cannot say where a password is typed.
    Failed,
}

/// Something is watched until it is dropped. Once the drop returns, its
/// sink may still be called a last time by a thread that is ending.
pub struct InputWatch(Option<Box<dyn FnOnce() + Send>>);

impl InputWatch {
    /// A watch that runs `stop` once, when dropped.
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(stop)))
    }
}

impl Drop for InputWatch {
    fn drop(&mut self) {
        if let Some(stop) = self.0.take() {
            stop();
        }
    }
}

impl fmt::Debug for InputWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InputWatch")
    }
}

/// Watches what the user does, only while it is asked to.
pub trait InputWatcher: Send + Sync {
    /// Why nothing can be watched here, known without trying.
    fn unavailable(&self) -> Option<InputUnavailable>;

    /// Tell `sink` of `kinds` until the watch is dropped. One at a time.
    /// Not for the interface's thread: it may wait for the system.
    fn watch(
        &self,
        kinds: InputKinds,
        sink: Arc<dyn InputSink>,
    ) -> Result<InputWatch, InputUnavailable>;
}

/// Watches nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoInputWatcher;

impl InputWatcher for NoInputWatcher {
    fn unavailable(&self) -> Option<InputUnavailable> {
        Some(InputUnavailable::NotInThisBuild)
    }

    fn watch(&self, _: InputKinds, _: Arc<dyn InputSink>) -> Result<InputWatch, InputUnavailable> {
        Err(InputUnavailable::NotInThisBuild)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_never_prints_what_was_pressed() {
        let key = InputEvent::Key {
            code: "KeyA",
            down: true,
        };
        assert_eq!(format!("{key:?}"), "InputEvent(..)");
    }

    #[test]
    fn each_event_is_of_one_kind() {
        let keyboard = InputKinds {
            keyboard: true,
            ..InputKinds::default()
        };
        let mouse = InputKinds {
            mouse: true,
            ..InputKinds::default()
        };
        let wheel = InputEvent::Wheel { dy: 120 };
        assert!(mouse.has(&wheel) && !keyboard.has(&wheel));
        assert!(keyboard.or(mouse).has(&wheel));
        assert!(!InputKinds::default().any() && mouse.any());
    }
}
