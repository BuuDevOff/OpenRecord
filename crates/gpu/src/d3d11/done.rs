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

/// Longest sleep of a reader before it looks at the device again: a device
/// that is lost may never say that a frame is finished.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Sleep between two looks when the event cannot be relied on, or came
/// before the frame can be mapped. `sleep` is precise on Windows, where a
/// wait with a limit may end 15.6 ms late.
const SHORTLY: Duration = Duration::from_micros(200);

/// How a reader sleeps until the GPU has finished: on the event, or, once
/// that has failed it, between short looks. With one driver the event often
/// comes late or not at all, and a picture ready in under a millisecond
/// then took the whole of [`LOOK_AGAIN`] (ADR-0372).
#[derive(Debug, Default)]
pub(super) struct Patience {
    /// The last wait ended without its event.
    timed_out: bool,
    /// A frame was ready and its event had not said so: events are not
    /// waited for any more.
    failed: bool,
}

impl Patience {
    /// Sleep before the next look at the device.
    pub(super) fn sleep(&mut self, done: &Done) {
        if self.failed {
            std::thread::sleep(SHORTLY);
            return;
        }
        self.timed_out = !done.wait(LOOK_AGAIN);
        if !self.timed_out {
            std::thread::sleep(SHORTLY);
        }
    }

    /// The frame was still being drawn at the last look: a wait that ended
    /// without its event was right to.
    pub(super) fn still_drawing(&mut self) {
        self.timed_out = false;
    }

    /// The frame could be mapped.
    pub(super) fn mapped(&mut self) {
        self.failed |= std::mem::take(&mut self.timed_out);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn an_event_that_does_not_come_costs_one_long_wait_only() {
        let (done, mut patience) = (Done::new().unwrap(), Patience::default());
        patience.sleep(&done);
        patience.mapped();
        assert!(patience.failed);
        let started = Instant::now();
        for _ in 0..5 {
            patience.sleep(&done);
            patience.mapped();
        }
        // Five long waits are 250 ms.
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn a_gpu_that_is_only_slow_keeps_the_event() {
        let (done, mut patience) = (Done::new().unwrap(), Patience::default());
        patience.sleep(&done);
        patience.still_drawing();
        done.set();
        patience.sleep(&done);
        patience.mapped();
        assert!(!patience.failed);
    }

    #[test]
    fn one_signal_ends_one_wait() {
        let done = Done::new().unwrap();
        assert!(!done.wait(Duration::ZERO));
        done.set();
        assert!(done.wait(Duration::ZERO));
        assert!(!done.wait(Duration::ZERO));
    }
}
