//! Keeping the system out of idle sleep (ADR-0065).
//!
//! The system only, never the display: a recording may run unattended and
//! the display may sleep. The user can still put the machine to sleep,
//! which ends every hold. [`KeepAwake::hold`] may wait for the system (a
//! D-Bus round trip on Linux): call it from a control thread or a
//! background executor, never from a real-time thread.
//! [`StayAwake`](crate::services::stay_awake::StayAwake) decides when a
//! hold is taken and dropped.

use std::fmt;

use thiserror::Error;

/// Why the system is kept awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AwakeReason {
    /// A recording is running.
    Recording,
    /// A stream is live.
    Streaming,
}

/// Keeps the system out of idle sleep until dropped.
pub struct AwakeHold {
    release: Option<Box<dyn FnOnce() + Send>>,
}

impl AwakeHold {
    /// A hold that runs `release` once, when dropped.
    pub fn new(release: impl FnOnce() + Send + 'static) -> Self {
        Self {
            release: Some(Box::new(release)),
        }
    }
}

impl Drop for AwakeHold {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

impl fmt::Debug for AwakeHold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AwakeHold").finish_non_exhaustive()
    }
}

/// Why the system could not be kept awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum KeepAwakeError {
    /// This build or system has no way to do it.
    #[error("Keeping the computer awake is not available.")]
    Unavailable,
    /// The system was asked and said no.
    #[error("The system refused to keep the computer awake.")]
    Refused,
}

/// Takes holds that keep the system out of idle sleep.
pub trait KeepAwake: Send + Sync {
    /// Keep the system awake for `reason` until the hold is dropped.
    fn hold(&self, reason: AwakeReason) -> Result<AwakeHold, KeepAwakeError>;
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_hold_releases_once_when_dropped() {
        let released = Arc::new(AtomicUsize::new(0));
        let counter = released.clone();
        let hold = AwakeHold::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(released.load(Ordering::SeqCst), 0);
        assert_eq!(format!("{hold:?}"), "AwakeHold { .. }");
        drop(hold);
        assert_eq!(released.load(Ordering::SeqCst), 1);
    }
}
