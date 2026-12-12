//! Time and waiting for the frame pacing thread.
//!
//! The ring's heartbeats use the same clock as Open Record: the
//! performance counter in 100 ns units (`shared::ring::counter_to_100ns`).
//! Sample times use `MFGetSystemTime`, which the Frame Server
//! documentation recommends and which is also QPC-based. The pacing thread
//! sleeps on a high-resolution waitable timer (Windows 10 1803+), falling
//! back to a normal one, together with a stop event.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    CreateEventW, CreateWaitableTimerExW, SetEvent, SetWaitableTimer, WaitForMultipleObjects,
    WaitForSingleObject, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows_core::PCWSTR;

use crate::shared::ring::counter_to_100ns;

/// Now, in 100 ns units of the performance counter (the ring's clock).
pub(crate) fn now_100ns() -> u64 {
    let (mut counter, mut frequency) = (0i64, 0i64);
    // SAFETY: both are valid out-parameters; these calls cannot fail on
    // Windows XP and later.
    let ok = unsafe {
        QueryPerformanceCounter(&raw mut counter).is_ok()
            && QueryPerformanceFrequency(&raw mut frequency).is_ok()
    };
    if ok {
        counter_to_100ns(counter, frequency)
    } else {
        0
    }
}

/// An owned kernel handle, closed on drop.
#[derive(Debug)]
struct OwnedHandle(HANDLE);

// SAFETY: kernel handles may be used and closed from any thread; this one
// is closed once, in Drop.
unsafe impl Send for OwnedHandle {}
// SAFETY: waiting on, setting and arming a handle are thread-safe.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A manual-reset event that tells the pacing thread to stop.
#[derive(Debug)]
pub(crate) struct StopSignal(OwnedHandle);

impl StopSignal {
    pub(crate) fn new() -> windows_core::Result<Self> {
        // SAFETY: an unnamed manual-reset event with default security.
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }?;
        Ok(Self(OwnedHandle(handle)))
    }

    /// Ask the thread to stop.
    pub(crate) fn raise(&self) {
        // SAFETY: the event handle is alive while `self` is.
        let _ = unsafe { SetEvent(self.0 .0) };
    }

    /// Whether the signal was raised (or cannot be read).
    pub(crate) fn is_raised(&self) -> bool {
        // SAFETY: the event handle is alive while `self` is; a zero
        // timeout only polls it.
        let result = unsafe { WaitForSingleObject(self.0 .0, 0) };
        result != WAIT_TIMEOUT
    }
}

/// What ended a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wake {
    /// The delay elapsed.
    Elapsed,
    /// The stop signal was raised, or waiting failed.
    Stop,
}

/// A one-shot waitable timer.
#[derive(Debug)]
pub(crate) struct Sleeper(OwnedHandle);

impl Sleeper {
    pub(crate) fn new() -> windows_core::Result<Self> {
        // SAFETY: unnamed timers with default security; the
        // high-resolution flag is refused before Windows 10 1803, in which
        // case a normal timer is created.
        let handle = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        }
        .or_else(|_| {
            // SAFETY: as above, without the flag.
            unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), 0, TIMER_ALL_ACCESS.0) }
        })?;
        Ok(Self(OwnedHandle(handle)))
    }

    /// Wait `delay` (100 ns units) or until `stop` is raised.
    pub(crate) fn sleep(&self, delay: u64, stop: &StopSignal) -> Wake {
        // A negative due time is relative; at least one unit.
        let due = -i64::try_from(delay.max(1)).unwrap_or(i64::MAX);
        // SAFETY: the timer handle is alive; no completion routine.
        if unsafe { SetWaitableTimer(self.0 .0, &raw const due, 0, None, None, false) }.is_err() {
            return Wake::Stop;
        }
        let handles = [stop.0 .0, self.0 .0];
        // SAFETY: both handles are alive for the call.
        let result = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        if result.0 == WAIT_OBJECT_0.0.wrapping_add(1) {
            Wake::Elapsed
        } else {
            Wake::Stop
        }
    }
}
