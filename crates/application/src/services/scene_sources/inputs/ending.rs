//! The end of a video file or of a playlist that does not loop, agreed
//! between the helper thread that reads ahead and the input that shows
//! the pictures (ADR-0295).
//!
//! Looping can be switched while the video plays: the helper asks at the
//! end of the file, and the input learns whether the helper had already
//! left, and at which playing time, in the same step, so neither waits for
//! the other.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
struct State {
    looping: bool,
    /// The playing time at which the last picture ended, once the helper
    /// left.
    ended_ns: Option<u64>,
}

/// Shared by one helper and its input.
#[derive(Debug, Clone)]
pub(super) struct Ending(Arc<Mutex<State>>);

impl Ending {
    pub(super) fn new(looping: bool) -> Self {
        Self(Arc::new(Mutex::new(State {
            looping,
            ended_ns: None,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The helper read the last picture, which ends at playing time
    /// `played_ns`: whether it starts again rather than leave.
    pub(super) fn reached(&self, played_ns: u64) -> bool {
        let mut state = self.state();
        if !state.looping {
            state.ended_ns = Some(played_ns);
        }
        state.looping
    }

    /// Switch looping. Returns the playing time at which the pictures end
    /// when the helper left already, and so will not start again.
    pub(super) fn set_looping(&self, looping: bool) -> Option<u64> {
        let mut state = self.state();
        state.looping = looping;
        state.ended_ns
    }

    /// The playing time at which the pictures end, once the helper left.
    pub(super) fn ended_ns(&self) -> Option<u64> {
        self.state().ended_ns
    }
}
