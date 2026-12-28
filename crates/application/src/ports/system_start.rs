//! Open Record started with the user's session (`TASK.md` 18.5b, ADR-0391).
//! The system keeps the choice, so it is asked each time and never copied to
//! the preferences.

use thiserror::Error;

/// The argument of a start made by the system: the window stays hidden where
/// closing it would hide it too.
pub const BACKGROUND_ARG: &str = "--background";

/// Whether the system starts Open Record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemStart {
    /// It does not.
    Off,
    /// It does.
    On,
    /// It was asked to, and the user turned that off in the system's own
    /// settings, which come first.
    Refused,
}

/// Why the choice was not read or changed. Holds no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SystemStartError {
    /// The system refused.
    #[error("the system refused the change")]
    Denied,
    /// Another failure.
    #[error("the startup setting of the system could not be reached")]
    Unavailable,
}

/// The programs the system starts with the user's session. Every call may
/// block: make it on a background executor.
pub trait SystemStarts: Send + Sync {
    /// Whether this program is one of them.
    ///
    /// # Errors
    ///
    /// Why it could not be read.
    fn state(&self) -> Result<SystemStart, SystemStartError>;

    /// Make it one, or no longer. A refusal made in the system's settings is
    /// left as it is.
    ///
    /// # Errors
    ///
    /// Why it was not changed.
    fn set(&self, on: bool) -> Result<(), SystemStartError>;
}
