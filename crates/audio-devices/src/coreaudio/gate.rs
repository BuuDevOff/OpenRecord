//! What a real-time callback and the threads that end its stream share.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A value one thread uses at a time. The real-time callback only tries
/// ([`try_with`](Self::try_with)) and never waits; the others, which take
/// it when a stream starts or ends, wait for the callback to return.
#[derive(Debug)]
pub struct Gate<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: `busy` lets one thread at a time reach the value, which moves
// between threads with it, so `T: Send` is enough, as for a mutex.
unsafe impl<T: Send> Sync for Gate<T> {}

/// Opens the gate again, also when the user of the value panics.
struct Opened<'a>(&'a AtomicBool);

impl Drop for Opened<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<T> Gate<T> {
    pub const fn new(value: T) -> Self {
        Self {
            busy: AtomicBool::new(false),
            value: UnsafeCell::new(value),
        }
    }

    /// Use the value unless another thread does.
    pub fn try_with<R>(&self, body: impl FnOnce(&mut T) -> R) -> Option<R> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        let _opened = Opened(&self.busy);
        // SAFETY: `busy` was free and is now ours until `_opened` drops,
        // after the borrow ends.
        Some(body(unsafe { &mut *self.value.get() }))
    }

    /// Use the value, waiting for the thread that does. Not for a
    /// real-time thread.
    pub fn with<R>(&self, body: impl FnOnce(&mut T) -> R) -> R {
        let mut body = Some(body);
        loop {
            let done = self.try_with(|value| body.take().map(|body| body(value)));
            if let Some(Some(result)) = done {
                return result;
            }
            std::thread::sleep(Duration::from_micros(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn one_thread_at_a_time_uses_the_value() {
        let gate = Arc::new(Gate::new(0_u64));
        let waiting: Vec<_> = (0..4)
            .map(|_| {
                let gate = Arc::clone(&gate);
                std::thread::spawn(move || {
                    for _ in 0..2_000 {
                        gate.with(|count| *count += 1);
                    }
                })
            })
            .collect();
        for thread in waiting {
            thread.join().unwrap();
        }
        assert_eq!(gate.with(|count| *count), 8_000);
        gate.with(|_| assert!(gate.try_with(|_| ()).is_none(), "taken"));
        assert!(gate.try_with(|_| ()).is_some());
    }
}
