//! How far the opening of an encoder came, for the trial to say where it
//! stopped (ADR-0436).
//!
//! An [`EncoderError`](openrecord_application::ports::encoding::EncoderError)
//! carries the driver's words, for the log. A report takes a word of ours
//! only. A session is opened from start to end on one thread, which keeps
//! the step it is at.

use std::cell::Cell;

use openrecord_application::services::encoder_settings::encoder_choice::CardRefusal;

thread_local! {
    static AT: Cell<CardRefusal> = const { Cell::new(CardRefusal::NotListed) };
}

/// This thread now does what `step` would fail at.
pub fn at(step: CardRefusal) {
    AT.set(step);
}

/// The step this thread is at.
pub fn reached() -> CardRefusal {
    AT.get()
}
