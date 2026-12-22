//! Sources kept live past Instant Delay (`TASK.md` 17.9b, ADR-0243,
//! `docs/architecture/instant-delay.md` § 10).
//!
//! By default every source is delayed with the video (17.9a). A user may
//! keep some sources live (a microphone, music, alerts), per input or per
//! bus, for every delayed destination or for some, after a privacy
//! warning, and never in the Competitive profile. Such a destination
//! carries one audio track made of a delayed part (its mix without the
//! kept sources, stored with the video) and a live part (the kept sources
//! only, not delayed), decoded, added and encoded again.
//!
//! - [`plan`]: who keeps what live, the warning and the permit. Pure.
//! - [`mix_lane`]: the lane behind the leak guard that decodes the
//!   delayed part, adds the live part and encodes the sum.
//!
//! Not wired: the audio engine makes neither part yet (per-destination
//! mixes in the stream are 9.4b), no destination is fed by a cursor in
//! the app, and no adapter implements the codecs of the port
//! ([`crate::ports::live_audio`]) outside tests.

pub mod mix_lane;
pub mod plan;

#[cfg(test)]
mod fakes;
#[cfg(test)]
mod mix_lane_tests;
#[cfg(test)]
mod plan_tests;

pub use mix_lane::{LiveMixCounts, LiveMixError, LiveMixLane, MixFormat};
pub use plan::{
    Acknowledged, DelayProfile, DestinationAudio, KeptLive, LiveChoice, LivePermit, LivePlan,
    LiveRefusal, LiveScope, LiveSplit, PrivacyWarning,
};
