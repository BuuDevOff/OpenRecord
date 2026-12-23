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
//! - [`kept_lane`]: the same in front of a streaming lane, as a delayed Go
//!   Live plays it.
//! - [`tap_feed`]: the live part, read by capture time from the engine's
//!   tap of the mix that
//!   [`live_split`](crate::services::audio_plan::live_split) makes for it.
//!
//! `openrecord-audio-codecs` implements the codecs of the port
//! ([`crate::ports::live_audio`]) with Media Foundation's AAC on Windows.

pub mod kept_lane;
pub mod mix_lane;
pub mod plan;
pub mod tap_feed;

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
