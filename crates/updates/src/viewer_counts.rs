//! How many people watch a channel, asked of the platforms that tell the
//! account linked to it (ADR-0450; the documentation was read on
//! 2026-12-30):
//!
//! - **Twitch**: `GET /helix/streams?user_login={channel}` gives
//!   `data[0].viewer_count` while the channel is on air, and no item
//!   otherwise. No scope is needed
//!   (<https://dev.twitch.tv/docs/api/reference#get-streams>).
//! - **YouTube**: `GET /youtube/v3/liveBroadcasts?broadcastStatus=active`
//!   names the streams on air, and `GET /youtube/v3/videos` with
//!   `part=liveStreamingDetails` gives the `concurrentViewers` of all of
//!   them, a number written as text, absent when the channel hides it, and
//!   their `actualEndTime` once they are over
//!   (<https://developers.google.com/youtube/v3/docs/videos>). Every user
//!   shares one daily allowance: once two answers named the same streams,
//!   they are named again only when one of them is over.
//! - **Kick**: `GET /public/v1/channels` without a channel gives the one of
//!   the account, whose `stream` holds `is_live` and `viewer_count`; it
//!   needs `channel:read` (<https://docs.kick.com/apis/channels>).
//!
//! No other platform is asked. Why a platform tells nothing is logged once,
//! until it changes. No token, channel or number is.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use openrecord_application::ports::chat::ChatSignIns;
use openrecord_application::ports::viewers::{ViewerCounts, Viewers};
use openrecord_domain::platform::PlatformId;
use serde_json::Value;

use crate::chat_api::{ask, encoded, Api, Trouble};

const TWITCH: &str = "twitch";
const YOUTUBE: &str = "youtube";
const KICK: &str = "kick";

/// Most streams of one YouTube channel counted at once: what one question
/// takes.
const MAX_VIDEOS: usize = 50;

/// The streams of a YouTube channel on air, as last named.
#[derive(Clone, Default)]
struct OnAir {
    videos: Vec<String>,
    /// Two answers in a row named them: one started a moment after another
    /// is not left out.
    settled: bool,
}

/// The platforms' numbers, with the accounts linked to the channels.
pub struct PlatformViewerCounts {
    twitch: Api,
    youtube: Api,
    kick: Api,
    sign_ins: Arc<dyn ChatSignIns>,
    /// By channel, in lower case.
    youtube_on_air: Mutex<HashMap<String, OnAir>>,
    /// Why each platform told nothing last.
    silent: Mutex<HashMap<PlatformId, String>>,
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
            youtube_on_air: Mutex::default(),
            silent: Mutex::default(),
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
            youtube_on_air: Mutex::default(),
            silent: Mutex::default(),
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

    /// Log why `platform` told nothing, when that changed.
    fn explain(&self, platform: &PlatformId, trouble: Option<&Trouble>) {
        let mut silent = self.silent.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(trouble) = trouble else {
            silent.remove(platform);
            return;
        };
        let why = format!("{trouble:?}");
        if silent.get(platform) != Some(&why) {
            tracing::warn!(platform = platform.as_str(), %why, "the viewers are not known");
            silent.insert(platform.clone(), why);
        }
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
            YOUTUBE => self.youtube(channel, &get),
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

    fn youtube(
        &self,
        channel: &str,
        get: &dyn Fn(&str) -> Result<Value, Trouble>,
    ) -> Result<Viewers, Trouble> {
        let key = channel.trim().to_lowercase();
        let on_air = || {
            let on_air = self.youtube_on_air.lock();
            on_air.unwrap_or_else(PoisonError::into_inner)
        };
        let known = on_air().get(&key).cloned().unwrap_or_default();
        if known.settled {
            let (viewers, all_live) = watched(&known.videos, get)?;
            if all_live {
                return Ok(viewers);
            }
            on_air().remove(&key);
        }
        let path = "/youtube/v3/liveBroadcasts?part=id&broadcastStatus=active&broadcastType=all";
        let answer = get(path)?;
        let broadcasts = answer["items"].as_array().ok_or(Trouble::Protocol)?;
        let ids = broadcasts.iter().filter_map(|one| one["id"].as_str());
        let mut videos: Vec<String> = ids.take(MAX_VIDEOS).map(str::to_owned).collect();
        videos.sort();
        if videos.is_empty() {
            on_air().remove(&key);
            return Ok(Viewers::Offline);
        }
        let (viewers, all_live) = watched(&videos, get)?;
        let settled = all_live && videos == known.videos;
        on_air().insert(key, OnAir { videos, settled });
        Ok(viewers)
    }
}

/// The viewers of the YouTube streams `videos`, added up, and whether all
/// of them are still on air.
fn watched(
    videos: &[String],
    get: &dyn Fn(&str) -> Result<Value, Trouble>,
) -> Result<(Viewers, bool), Trouble> {
    let ids: Vec<String> = videos.iter().map(|video| encoded(video)).collect();
    let ids = ids.join(",");
    let answer = get(&format!(
        "/youtube/v3/videos?part=liveStreamingDetails&id={ids}"
    ))?;
    let items = answer["items"].as_array().ok_or(Trouble::Protocol)?;
    let details = items.iter().map(|item| &item["liveStreamingDetails"]);
    let live: Vec<Viewers> = details
        .filter(|details| details["actualEndTime"].is_null())
        .map(|details| number(&details["concurrentViewers"]))
        .collect();
    let all_live = live.len() == videos.len();
    let viewers = live.into_iter().reduce(Viewers::together);
    Ok((viewers.unwrap_or(Viewers::Offline), all_live))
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
        if !self.tells(platform) {
            return Viewers::Unknown;
        }
        let answer = if self.sign_ins.linked(platform, channel, &[]) {
            self.read(platform, channel)
        } else {
            // None is linked, or this build has no registration there.
            Err(Trouble::NotSignedIn)
        };
        self.explain(platform, answer.as_ref().err());
        answer.unwrap_or(Viewers::Unknown)
    }
}

#[cfg(test)]
#[path = "viewer_counts_tests.rs"]
mod tests;
