//! How many people watch a channel, asked of the platforms that tell the
//! account linked to it (ADR-0450; the documentation was read on
//! 2026-12-30):
//!
//! - **Twitch**: `GET /helix/streams?user_login={channel}` gives
//!   `data[0].viewer_count` while the channel is on air, and no item
//!   otherwise. No scope is needed
//!   (<https://dev.twitch.tv/docs/api/reference#get-streams>).
//! - **YouTube**: `GET /youtube/v3/liveBroadcasts?broadcastStatus=active`
//!   names the stream on air, and `GET /youtube/v3/videos` with
//!   `part=liveStreamingDetails` gives its `concurrentViewers`, a number
//!   written as text, absent when the channel hides it
//!   (<https://developers.google.com/youtube/v3/docs/videos>).
//! - **Kick**: `GET /public/v1/channels` without a channel gives the one of
//!   the account, whose `stream` holds `is_live` and `viewer_count`; it
//!   needs `channel:read` (<https://docs.kick.com/apis/channels>).
//!
//! No other platform is asked. No token, channel or number is logged.

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::chat::ChatSignIns;
use openrecord_application::ports::viewers::{ViewerCounts, Viewers};
use openrecord_domain::platform::PlatformId;
use serde_json::Value;

use crate::chat_api::{ask, encoded, Api, Trouble};

const TWITCH: &str = "twitch";
const YOUTUBE: &str = "youtube";
const KICK: &str = "kick";

/// The platforms' numbers, with the accounts linked to the channels.
pub struct PlatformViewerCounts {
    twitch: Api,
    youtube: Api,
    kick: Api,
    sign_ins: Arc<dyn ChatSignIns>,
}

impl fmt::Debug for PlatformViewerCounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlatformViewerCounts")
    }
}

impl PlatformViewerCounts {
    /// Asks as the accounts of `sign_ins`. Asks nothing yet.
    #[must_use]
    pub fn new(sign_ins: Arc<dyn ChatSignIns>) -> Self {
        Self {
            twitch: Api::https("https://api.twitch.tv"),
            youtube: Api::https("https://www.googleapis.com"),
            kick: Api::https("https://api.kick.com"),
            sign_ins,
        }
    }

    #[cfg(test)]
    fn for_tests(base: &str, sign_ins: Arc<dyn ChatSignIns>) -> Self {
        let api = || Api::plain_http_for_tests(base.to_owned());
        Self {
            twitch: api(),
            youtube: api(),
            kick: api(),
            sign_ins,
        }
    }

    fn get(&self, platform: &PlatformId, channel: &str, path: &str) -> Result<Value, Trouble> {
        let api = match platform.as_str() {
            TWITCH => &self.twitch,
            YOUTUBE => &self.youtube,
            _ => &self.kick,
        };
        ask(api, self.sign_ins.as_ref(), platform, channel, path)
    }

    fn read(&self, platform: &PlatformId, channel: &str) -> Result<Viewers, Trouble> {
        let get = |path: &str| self.get(platform, channel, path);
        match platform.as_str() {
            TWITCH => {
                let login = encoded(&channel.to_lowercase());
                let answer = get(&format!("/helix/streams?user_login={login}"))?;
                let streams = answer["data"].as_array().ok_or(Trouble::Protocol)?;
                Ok(streams
                    .first()
                    .map_or(Viewers::Offline, |stream| number(&stream["viewer_count"])))
            }
            YOUTUBE => {
                let path =
                    "/youtube/v3/liveBroadcasts?part=id&broadcastStatus=active&broadcastType=all";
                let answer = get(path)?;
                let broadcasts = answer["items"].as_array().ok_or(Trouble::Protocol)?;
                let Some(video) = broadcasts.iter().find_map(|one| one["id"].as_str()) else {
                    return Ok(Viewers::Offline);
                };
                let video = encoded(video);
                let answer = get(&format!(
                    "/youtube/v3/videos?part=liveStreamingDetails&id={video}"
                ))?;
                let details = &answer["items"][0]["liveStreamingDetails"];
                Ok(number(&details["concurrentViewers"]))
            }
            KICK => {
                let answer = get("/public/v1/channels")?;
                let stream = &answer["data"][0]["stream"];
                Ok(match stream["is_live"].as_bool() {
                    Some(true) => number(&stream["viewer_count"]),
                    Some(false) => Viewers::Offline,
                    None => Viewers::Unknown,
                })
            }
            _ => Ok(Viewers::Unknown),
        }
    }
}

/// A count, written as a number or as text.
fn number(value: &Value) -> Viewers {
    let count = value.as_u64();
    let count = count.or_else(|| value.as_str().and_then(|text| text.parse().ok()));
    count.map_or(Viewers::Unknown, Viewers::Live)
}

impl ViewerCounts for PlatformViewerCounts {
    fn tells(&self, platform: &PlatformId) -> bool {
        matches!(platform.as_str(), TWITCH | YOUTUBE | KICK)
    }

    fn count(&self, platform: &PlatformId, channel: &str) -> Viewers {
        if !self.tells(platform) || !self.sign_ins.linked(platform, channel, &[]) {
            return Viewers::Unknown;
        }
        self.read(platform, channel).unwrap_or(Viewers::Unknown)
    }
}

#[cfg(test)]
#[path = "viewer_counts_tests.rs"]
mod tests;
