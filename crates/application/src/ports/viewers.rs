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

impl Viewers {
    /// The viewers of two streams of one platform.
    #[must_use]
    pub const fn together(self, other: Self) -> Self {
        match (self, other) {
            (Self::Live(one), Self::Live(other)) => Self::Live(one.saturating_add(other)),
            (Self::Live(count), _) | (_, Self::Live(count)) => Self::Live(count),
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::Offline, Self::Offline) => Self::Offline,
        }
    }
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
