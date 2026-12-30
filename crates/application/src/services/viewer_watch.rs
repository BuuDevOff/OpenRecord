//! How many people watch the user's streams, platform by platform
//! (ADR-0450).
//!
//! A platform is asked only while Open Record streams, every
//! [`PERIOD`], and YouTube every [`SLOW_PERIOD`]: each question takes some
//! of the app's daily allowance there. The channels of one platform are
//! added up. A platform that does not answer for a moment keeps its last
//! number for [`KEPT`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Destination;

use crate::ports::viewers::{PlatformViewers, ViewerCounts, Viewers};

/// How often a channel is asked for.
pub const PERIOD: Duration = Duration::from_secs(30);

/// How often a channel of YouTube is.
pub const SLOW_PERIOD: Duration = Duration::from_secs(60);

/// How long a number is kept while its platform does not answer.
pub const KEPT: Duration = Duration::from_secs(180);

#[derive(Debug)]
struct Channel {
    asked: Instant,
    /// The last number, and when it came.
    live: Option<(Instant, u64)>,
    now: Viewers,
}

/// The viewers of the channels the user streams to.
#[derive(Debug)]
pub struct ViewerWatch {
    counts: Arc<dyn ViewerCounts>,
    channels: HashMap<(PlatformId, String), Channel>,
}

impl ViewerWatch {
    /// Asks nothing yet.
    #[must_use]
    pub fn new(counts: Arc<dyn ViewerCounts>) -> Self {
        Self {
            counts,
            channels: HashMap::new(),
        }
    }

    /// The viewers on each platform of the enabled `destinations`, in their
    /// order, at `now`: asked for when it is time, so this may block on the
    /// network. Nothing is asked unless Open Record is `on_air`.
    pub fn look(
        &mut self,
        now: Instant,
        on_air: bool,
        destinations: &[Destination],
    ) -> Vec<PlatformViewers> {
        if !on_air {
            self.channels.clear();
        }
        let mut platforms: Vec<PlatformViewers> = Vec::new();
        let mut seen: Vec<(&PlatformId, &str)> = Vec::new();
        for destination in destinations.iter().filter(|one| one.enabled) {
            let channel = (&destination.platform, destination.channel.trim());
            let own = ["custom", "plugin"].contains(&destination.platform.as_str());
            if own || seen.contains(&channel) {
                continue;
            }
            seen.push(channel);
            let viewers = if on_air {
                self.channel(now, channel.0, channel.1)
            } else {
                Viewers::Offline
            };
            let known = platforms.iter_mut();
            match known.into_iter().find(|one| one.platform == *channel.0) {
                Some(one) => one.viewers = together(one.viewers, viewers),
                None => platforms.push(PlatformViewers {
                    platform: channel.0.clone(),
                    viewers,
                }),
            }
        }
        platforms
    }

    fn channel(&mut self, now: Instant, platform: &PlatformId, channel: &str) -> Viewers {
        if !self.counts.tells(platform) {
            return Viewers::Unknown;
        }
        let period = if platform.as_str() == "youtube" {
            SLOW_PERIOD
        } else {
            PERIOD
        };
        let key = (platform.clone(), channel.to_owned());
        let before = self.channels.get(&key);
        if let Some(before) = before.filter(|before| now.duration_since(before.asked) < period) {
            return before.now;
        }
        let mut live = before.and_then(|before| before.live);
        let answer = self.counts.count(platform, channel);
        let viewers = match (answer, live) {
            (Viewers::Live(count), _) => {
                live = Some((now, count));
                answer
            }
            (Viewers::Unknown, Some((at, count))) if now.duration_since(at) < KEPT => {
                Viewers::Live(count)
            }
            _ => answer,
        };
        let asked = Channel {
            asked: now,
            live,
            now: viewers,
        };
        self.channels.insert(key, asked);
        viewers
    }
}

/// The viewers of two channels of one platform.
const fn together(one: Viewers, other: Viewers) -> Viewers {
    match (one, other) {
        (Viewers::Live(one), Viewers::Live(other)) => Viewers::Live(one.saturating_add(other)),
        (Viewers::Live(count), _) | (_, Viewers::Live(count)) => Viewers::Live(count),
        (Viewers::Unknown, _) | (_, Viewers::Unknown) => Viewers::Unknown,
        (Viewers::Offline, Viewers::Offline) => Viewers::Offline,
    }
}

#[cfg(test)]
#[path = "viewer_watch_tests.rs"]
mod tests;
