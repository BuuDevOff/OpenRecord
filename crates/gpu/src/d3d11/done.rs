//! An event Windows sets when the GPU has finished what was flushed with
//! it, so a thread that needs a picture sleeps until it is there instead
//! of asking again and again (ADR-0358).

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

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

/// Longest first sleep of a reader that goes by what the last frames took:
/// a frame that is ready sooner is read that much later.
const AT_MOST: Duration = Duration::from_millis(1);

/// How many frames back a reader remembers what they took.
const REMEMBERED: usize = 4;

/// How a reader sleeps until the GPU has finished: on the event, or, once
/// that has failed it, between short looks. With one driver the event often
/// comes late or not at all, and a picture ready in under a millisecond
/// then took the whole of [`LOOK_AGAIN`] (ADR-0372).
///
/// Between looks, the first sleep is as long as the last frames took, so a
/// frame is most often there at the second look: each look more is a
/// thread woken for nothing. It is a little shorter each time it was long
/// enough, so it follows a GPU that got faster.
#[derive(Debug, Default)]
pub(super) struct Patience {
    /// The last wait ended without its event.
    timed_out: bool,
    /// A frame was ready and its event had not said so: events are not
    /// waited for any more.
    failed: bool,
    /// When this frame was first found still drawn, and how many sleeps
    /// it has had since.
    waiting: Option<(Instant, u32)>,
    /// What the last frames took, the newest at `next - 1`.
    took: [Duration; REMEMBERED],
    next: usize,
}

impl Patience {
    /// Sleep before the next look at the device.
    pub(super) fn sleep(&mut self, done: &Done) {
        if self.failed {
            let first = self.waiting.is_none();
            let (_, sleeps) = self.waiting.get_or_insert_with(|| (Instant::now(), 0));
            *sleeps += 1;
            std::thread::sleep(if first { self.expected() } else { SHORTLY });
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
        if let Some((since, sleeps)) = self.waiting.take() {
            self.learn(since.elapsed(), sleeps);
        }
    }

    /// A frame was there after `sleeps` sleeps, `waited` after the first
    /// look.
    fn learn(&mut self, waited: Duration, sleeps: u32) {
        // After one sleep, it may have been there for a while: try less.
        let took = if sleeps == 1 {
            self.expected().saturating_sub(SHORTLY / 2)
        } else {
            waited
        };
        self.took[self.next] = took;
        self.next = (self.next + 1) % REMEMBERED;
    }

    /// The first sleep of a frame: the longest the last ones took.
    fn expected(&self) -> Duration {
        let longest = self.took.iter().copied().max().unwrap_or_default();
        longest.clamp(SHORTLY, AT_MOST)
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
    fn the_first_sleep_follows_what_the_last_frames_took() {
        let mut patience = Patience::default();
        assert_eq!(patience.expected(), SHORTLY);
        // Three looks were needed: the next frame sleeps that long at once.
        patience.learn(Duration::from_micros(600), 3);
        assert_eq!(patience.expected(), Duration::from_micros(600));
        // Long enough each time: a little shorter, once the slow frame is
        // forgotten.
        for _ in 0..REMEMBERED {
            patience.learn(Duration::from_micros(650), 1);
        }
        assert_eq!(patience.expected(), Duration::from_micros(500));
        // Never longer than a frame can bear, never shorter than a look.
        patience.learn(Duration::from_millis(30), 9);
        assert_eq!(patience.expected(), AT_MOST);
        for _ in 0..40 {
            patience.learn(Duration::ZERO, 1);
        }
        assert_eq!(patience.expected(), SHORTLY);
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
