//! The end of a video file or of a playlist that does not loop, agreed
//! between the helper thread that reads ahead and the input that shows
//! the pictures (ADR-0295).
//!
//! Looping can be switched while the video plays: the helper asks at the
//! end of the file, and the input learns whether the helper had already
//! left, and at which playing time, in the same step, so neither waits for
//! the other. Switched off while the helper already reads the pass after
//! the one shown, the end is that pass's start: what was read of it is
//! never shown nor heard, and the helper leaves.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
struct State {
    looping: bool,
    /// The playing time at which the last picture ends, once the helper
    /// left or was told to.
    ended_ns: Option<u64>,
    /// The playing times at which the last passes started again.
    starts: VecDeque<u64>,
}

/// Starts kept: more than the pictures read ahead can hold.
const KEPT: usize = 8;

/// Shared by one helper and its input.
#[derive(Debug, Clone)]
pub(super) struct Ending(Arc<Mutex<State>>);

impl Ending {
    pub(super) fn new(looping: bool) -> Self {
        Self(Arc::new(Mutex::new(State {
            looping,
            ..State::default()
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The helper read the last picture, which ends at playing time
    /// `played_ns`: whether it starts again rather than leave.
    pub(super) fn reached(&self, played_ns: u64) -> bool {
        let mut state = self.state();
        if state.ended_ns.is_some() {
            return false;
        }
        if !state.looping {
            state.ended_ns = Some(played_ns);
            return false;
        }
        if state.starts.len() == KEPT {
            state.starts.pop_front();
        }
        state.starts.push_back(played_ns);
        true
    }

    /// Switch looping at playing time `played_ns`. Returns the playing time
    /// at which the pictures end when the helper left already or leaves
    /// now, and so will not start again.
    pub(super) fn set_looping(&self, looping: bool, played_ns: u64) -> Option<u64> {
        let mut state = self.state();
        state.looping = looping;
        if !looping && state.ended_ns.is_none() {
            // The pass under way is the last one, whatever was read ahead.
            state.ended_ns = state
                .starts
                .iter()
                .copied()
                .find(|&start| start > played_ns);
        }
        state.ended_ns
    }

    /// Whether the pass that starts at playing time `start_ns` is after the
    /// end.
    pub(super) fn is_past(&self, start_ns: u64) -> bool {
        self.ended_ns().is_some_and(|end| start_ns >= end)
    }

    /// The playing time at which the pictures end, once the helper left.
    pub(super) fn ended_ns(&self) -> Option<u64> {
        self.state().ended_ns
    }
}
