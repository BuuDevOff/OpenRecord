//! Instant Delay across several destinations, and the audio delayed with
//! the video (`TASK.md` 17.8a, 17.8b, 17.8c and 17.9a; ADR-0089 § 8,
//! ADR-0235; `docs/architecture/instant-delay.md` § 9 and § 10).
//!
//! - [`plan`]: what each destination plays: one delay for all (the
//!   synchronized mode) or one each, and Competitive Protection, a
//!   minimum for public destinations with a warning for each one left
//!   below it. Pure.
//! - [`post`]: a plan's changes posted to every destination's controller
//!   at once, or to none when a large drop needs the user's confirmation.
//! - [`outputs`]: one packet store per compatible profile, one cursor and
//!   one delay per destination, each destination isolated from the
//!   others, the store, the encoder and the audio.
//! - [`audio`]: every audio track a delayed destination carries is a
//!   track stored with the video, so every routed source is delayed with
//!   it.

pub mod audio;
pub mod outputs;
pub mod plan;
pub mod post;

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod outputs_tests;
#[cfg(test)]
mod plan_tests;
#[cfg(test)]
pub(crate) mod test_support;

pub use audio::{check_stored_audio, StoredAudioError};
pub use outputs::{DelayedDestinations, DestinationReport, DestinationsError};
pub use plan::{
    DelayMode, DelayPlan, DestinationDelay, Exposure, MinimumNote, ResolvedDelay, ResolvedPlan,
    TargetChange,
};
pub use post::{post_changes, PostChangesError};
