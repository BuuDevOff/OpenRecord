//! An event Windows sets when the GPU has finished what was flushed with
//! it, so a thread that needs a picture sleeps until it is there instead
//! of asking again and again (ADR-0358).

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

use crate::GpuError;

/// An event for [`ContextGuard::flush_then_set`](super::ContextGuard).
/// One wait takes one signal.
#[derive(Debug)]
pub(super) struct Done(OwnedHandle);

impl Done {
    pub(super) fn new() -> Result<Self, GpuError> {
        // SAFETY: no attributes and no name; an auto-reset event, not set.
        let event = unsafe { CreateEventW(None, false, false, None) }
            .map_err(|error| GpuError::Invalid(format!("CreateEventW: {error}")))?;
        // SAFETY: the handle was just made and is owned by nothing else.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(event.0) }))
    }

    pub(super) fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    /// Let the next wait return at once.
    pub(super) fn set(&self) {
        // SAFETY: the handle is an event that lives as long as `self`.
        // It fails only for a handle that is none.
        let _ = unsafe { SetEvent(self.handle()) };
    }

    /// Whether the event was set within `limit`.
    pub(super) fn wait(&self, limit: Duration) -> bool {
        let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the handle is an event that lives as long as `self`.
        unsafe { WaitForSingleObject(self.handle(), millis) == WAIT_OBJECT_0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_signal_ends_one_wait() {
        let done = Done::new().unwrap();
        assert!(!done.wait(Duration::ZERO));
        done.set();
        assert!(done.wait(Duration::ZERO));
        assert!(!done.wait(Duration::ZERO));
    }
}
