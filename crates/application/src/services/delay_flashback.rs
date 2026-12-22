//! Flashbacks and transitions of Instant Delay (ADR-0244, ADR-0089 § 6,
//! `docs/architecture/instant-delay.md` § 6 and § 11, `TASK.md` 17.7a
//! and 17.7c).
//!
//! - [`select`]: Smart Flashback (17.7a), the stored content that plays
//!   as filler: compatible GOPs of the connection's epoch, never newer
//!   than the protection allows, never a span the user excluded, only
//!   content the destination already broadcast if the user asks, each
//!   GOP replayed a limited number of times, and the REPLAY marker drawn
//!   only where the profile allows composition.
//! - [`skip`]: Smart Skip (17.7c), catching up by jumping over the spans
//!   the user marked (menu, matchmaking, loading, "be right back"),
//!   never below the target and never over unmarked content.
//! - [`spans`]: the user's exclusions and skip marks; [`ledger`]: what a
//!   destination broadcast.
//!
//! Pure application code over the packet store's keyframe index
//! ([`keyframes_of`]) and the splice rules of the delay timeline: no
//! clock, no thread, no I/O. Not wired yet: the controller (17.5) still
//! plays its own Replay Loop and Instant Skip, and no UI places marks.
//! Later versions: Custom Media and a BRB scene as filler (17.7b),
//! spans detected rather than marked, slow motion and time-stretched
//! catch-up (17.7d).

pub mod director;
pub mod ledger;
pub mod select;
pub mod skip;
pub mod spans;

#[cfg(test)]
mod rng;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod skip_tests;
#[cfg(test)]
mod spans_tests;

pub use ledger::BroadcastLedger;
pub use select::{
    choose, Flashback, FlashbackQuery, FlashbackRules, Horizon, ReplayHistory, ReplayMarker,
};
pub use skip::{next_jump, plan, SkipJump, SkipKinds, SkipPlan, SkipQuery};
pub use spans::{CaptureSpan, Exclusions, MarkKind, MarkedSpan, SkipMarks, SpanError};

use crate::services::delay_controller::Keyframe;
use crate::services::packet_store::{Epoch, KeyframeEntry, PacketStore};

/// The keyframe index `store` holds now, oldest first, into `out`
/// (cleared first). `scratch` is the store's own entries, kept between
/// calls so a warm caller allocates nothing. A keyframe whose capture
/// time does not fit nanoseconds is left out.
pub fn keyframes_of(
    store: &PacketStore,
    scratch: &mut Vec<KeyframeEntry>,
    out: &mut Vec<Keyframe<Epoch>>,
) {
    store.held_keyframes(scratch);
    out.clear();
    out.extend(scratch.iter().filter_map(|entry| {
        Some(Keyframe {
            position: entry.position,
            epoch: entry.epoch,
            capture_ns: entry.capture.as_nanos().ok()?,
        })
    }));
}
