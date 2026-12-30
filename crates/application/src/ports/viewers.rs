//! How many people watch the user's streams (ADR-0450).

use std::fmt;

use openrecord_domain::platform::PlatformId;

/// How many people watch on one platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Viewers {
    /// The stream is on air, with this many viewers.
    Live(u64),
    /// Nothing is on air there.
    Offline,
    /// Not known: no account is linked, the platform gives no number, hides
    /// it, or did not answer.
    Unknown,
}

/// The viewers of one platform the user streams to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformViewers {
    /// The platform.
    pub platform: PlatformId,
    /// How many people watch there.
    pub viewers: Viewers,
}

/// Asks the platforms.
pub trait ViewerCounts: Send + Sync + fmt::Debug {
    /// Whether `platform` tells a linked account how many people watch.
    fn tells(&self, platform: &PlatformId) -> bool;

    /// How many people watch `channel` on `platform` now. Blocks on the
    /// network: on a thread of its own only.
    fn count(&self, platform: &PlatformId, channel: &str) -> Viewers;
}
