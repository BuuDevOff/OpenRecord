//! YouTube: the Data API's `videos.list` and `videos.update` on the
//! broadcast's video (read on 2026-12-22,
//! <https://developers.google.com/youtube/data/reference/rest/v3/videos/update>
//! and <https://developers.google.com/youtube/data/reference/rest/v3/videos>).
//!
//! An update of the `snippet` part replaces every writable field of the
//! snippet, and needs `title` and `categoryId` (a number, as a string).
//! So the snippet is read first, `GET
//! {base}/youtube/v3/videos?part=snippet&id={id}`, and its description,
//! tags and languages are sent back with the new title and category,
//! `PUT {base}/youtube/v3/videos?part=snippet` with `{"id": ..,
//! "snippet": {..}}`. Both carry `Authorization: Bearer {token}`; the
//! token needs the `youtube` or `youtube.force-ssl` scope; success is
//! `200 OK`. Left out, YouTube clears the description and the tags, sets
//! the audio language back to `en-US` and keeps the default language. A
//! title holds at most 100 characters, none of them `<` or `>`.
//!
//! The video is the broadcast the stream goes to, whose ID is its
//! video's: `GET {base}/youtube/v3/liveBroadcasts?part=id,contentDetails
//! &broadcastType=all&maxResults=50&broadcastStatus=active`, then `upcoming`, answers `{"items": [{"id":
//! ".."}]}`
//! (<https://developers.google.com/youtube/data/reference/rest/v3/liveBroadcasts/list>).
//! The title goes to the one that is live, or else to the only one waiting
//! to start. With several alike, nothing is changed, as on X: the list is
//! in no order YouTube states, and another broadcast's title and category
//! would be replaced.
//!
//! # The broadcast of a stream
//!
//! What a stream key receives is shown in the broadcast bound to it
//! (read on 2026-12-27,
//! <https://developers.google.com/youtube/v3/live/docs/liveStreams>,
//! <https://developers.google.com/youtube/v3/live/docs/liveBroadcasts/insert>
//! and <https://developers.google.com/youtube/v3/live/docs/liveBroadcasts/bind>).
//! `liveStreams?part=id,snippet,cdn&mine=true` gives the account's keys
//! (`cdn.ingestionInfo.streamName`); a broadcast names its stream in
//! `contentDetails.boundStreamId`. Without one, `POST
//! liveBroadcasts?part=snippet,status,contentDetails` creates it with
//! `enableAutoStart` and `enableAutoStop`, so it is live while the stream
//! runs, and `POST liveBroadcasts/bind` ties it to the stream.

use std::time::{SystemTime, UNIX_EPOCH};

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::stream::metadata::StreamMetadata;

use super::json::{self, Value};
use super::{is_number, json_content, HttpMethod, MetadataRequest, ProviderSession};

/// The catalog identifier.
pub(super) const PLATFORM: &str = "youtube";

/// The broadcasts looked at, in order: one already live, then one waiting
/// for the stream that is starting.
pub(super) const BROADCASTS: [&str; 2] = ["active", "upcoming"];

/// The request that lists the signed-in user's broadcasts of `status`.
pub(super) fn broadcasts(base: &str, status: &str) -> MetadataRequest {
    MetadataRequest {
        method: HttpMethod::Get,
        url: format!(
            "{base}/youtube/v3/liveBroadcasts?part=id,contentDetails&broadcastType=all&maxResults=50&broadcastStatus={status}"
        ),
        headers: Vec::new(),
        body: None,
    }
}

/// The only broadcast in the reply to [`broadcasts`], if any.
///
/// # Errors
///
/// [`MetadataError::NoBroadcast`] with several, and
/// [`MetadataError::Unreachable`] when the reply cannot be read.
pub(super) fn only_broadcast(body: &[u8]) -> Result<Option<String>, MetadataError> {
    let reply = json::parse(body).ok_or(MetadataError::Unreachable)?;
    let items = reply
        .get("items")
        .and_then(Value::as_array)
        .ok_or(MetadataError::Unreachable)?;
    let only = match items {
        [] => return Ok(None),
        [only] => only,
        _ => return Err(MetadataError::NoBroadcast),
    };
    only.get("id")
        .and_then(Value::as_str)
        .map(|id| Some(id.to_owned()))
        .ok_or(MetadataError::Unreachable)
}

/// What a stream created here is called on YouTube, and the title of a
/// broadcast the user gave none.
pub(super) const NAME: &str = "Open Record";

/// The request that lists the account's streams with their keys.
pub(super) fn streams(base: &str) -> MetadataRequest {
    MetadataRequest {
        method: HttpMethod::Get,
        url: format!("{base}/youtube/v3/liveStreams?part=id,snippet,cdn&mine=true&maxResults=50"),
        headers: Vec::new(),
        body: None,
    }
}

/// The items of a list in the reply `body`.
pub(super) fn items(body: &[u8]) -> Option<Vec<Value>> {
    let reply = json::parse(body)?;
    Some(reply.get("items")?.as_array()?.to_vec())
}

/// The key of a stream of the account.
pub(super) fn key_of(stream: &Value) -> Option<&str> {
    let info = stream.get("cdn")?.get("ingestionInfo")?;
    info.get("streamName")?.as_str()
}

/// The ID of the stream of `key` in the reply to [`streams`], if it is one
/// of the account's.
///
/// # Errors
///
/// [`MetadataError::Unreachable`] when the reply cannot be read.
pub(super) fn stream_of_key(body: &[u8], key: &Secret) -> Result<Option<String>, MetadataError> {
    let items = items(body).ok_or(MetadataError::Unreachable)?;
    Ok(items
        .iter()
        .find(|stream| key_of(stream) == Some(key.expose()))
        .and_then(|stream| stream.get("id")?.as_str())
        .map(str::to_owned))
}

/// The broadcast bound to `stream` in the reply to [`broadcasts`], if any.
///
/// # Errors
///
/// [`MetadataError::Unreachable`] when the reply cannot be read.
pub(super) fn broadcast_of_stream(
    body: &[u8],
    stream: &str,
) -> Result<Option<String>, MetadataError> {
    let items = items(body).ok_or(MetadataError::Unreachable)?;
    let bound = |broadcast: &&Value| {
        let details = broadcast.get("contentDetails");
        details
            .and_then(|details| details.get("boundStreamId")?.as_str())
            .is_some_and(|id| id == stream)
    };
    Ok(items
        .iter()
        .find(bound)
        .and_then(|broadcast| broadcast.get("id")?.as_str())
        .map(str::to_owned))
}

/// The request that creates a public broadcast starting now, titled as
/// `metadata` says when YouTube takes that title.
pub(super) fn open_broadcast(
    base: &str,
    metadata: &StreamMetadata,
    now: SystemTime,
) -> MetadataRequest {
    let title = metadata.title();
    let title = if takes_title(title) { title } else { NAME };
    MetadataRequest {
        method: HttpMethod::Post,
        url: format!("{base}/youtube/v3/liveBroadcasts?part=id,snippet,status,contentDetails"),
        headers: vec![json_content()],
        body: Some(format!(
            "{{\"snippet\":{{\"title\":{},\"scheduledStartTime\":\"{}\"}},\
             \"status\":{{\"privacyStatus\":\"public\"}},\
             \"contentDetails\":{{\"enableAutoStart\":true,\"enableAutoStop\":true,\
             \"monitorStream\":{{\"enableMonitorStream\":false}}}}}}",
            json::string(title),
            timestamp(now)
        )),
    }
}

/// The ID in the reply to a creation.
///
/// # Errors
///
/// [`MetadataError::Unreachable`] when the reply names none.
pub(super) fn created(body: &[u8]) -> Result<String, MetadataError> {
    json::parse(body)
        .as_ref()
        .and_then(|reply| reply.get("id")?.as_str())
        .filter(|id| is_id(id))
        .map(str::to_owned)
        .ok_or(MetadataError::Unreachable)
}

/// The request that binds `broadcast` to `stream`.
///
/// # Errors
///
/// [`MetadataError::Unreachable`] for an ID YouTube would not give.
pub(super) fn tie(
    base: &str,
    broadcast: &str,
    stream: &str,
) -> Result<MetadataRequest, MetadataError> {
    if !is_id(broadcast) || !is_id(stream) {
        return Err(MetadataError::Unreachable);
    }
    Ok(MetadataRequest {
        method: HttpMethod::Post,
        url: format!(
            "{base}/youtube/v3/liveBroadcasts/bind?part=id&id={broadcast}&streamId={stream}"
        ),
        headers: Vec::new(),
        // Empty, not absent: Google refuses a POST without a length.
        body: Some(String::new()),
    })
}

/// `now` as `YYYY-MM-DDThh:mm:ssZ`, from the days of Howard Hinnant's
/// `civil_from_days`.
fn timestamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let days = days + 719_468;
    let (era, of_era) = (days / 146_097, days % 146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_start_time_is_written_as_youtube_reads_it() {
        for (seconds, written) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_798_761_599, "2026-12-31T23:59:59Z"),
        ] {
            assert_eq!(
                timestamp(UNIX_EPOCH + Duration::from_secs(seconds)),
                written
            );
        }
    }
}

/// The writable snippet fields an update sends back as they were read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct KeptSnippet {
    /// `snippet.description`.
    pub(super) description: Option<String>,
    /// `snippet.tags`.
    pub(super) tags: Vec<String>,
    /// `snippet.defaultLanguage`.
    pub(super) default_language: Option<String>,
    /// `snippet.defaultAudioLanguage`.
    pub(super) default_audio_language: Option<String>,
}

/// Whether `id` looks like YouTube's: letters, digits, `-` and `_`.
fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The broadcast's video ID.
fn video_id(session: &ProviderSession) -> Result<&str, MetadataError> {
    session
        .target
        .as_deref()
        .filter(|id| is_id(id))
        .ok_or(MetadataError::NotSignedIn)
}

/// The request that reads the video's snippet.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a video ID.
pub(super) fn read(
    base: &str,
    session: &ProviderSession,
) -> Result<MetadataRequest, MetadataError> {
    let id = video_id(session)?;
    Ok(MetadataRequest {
        method: HttpMethod::Get,
        url: format!("{base}/youtube/v3/videos?part=snippet&id={id}"),
        headers: Vec::new(),
        body: None,
    })
}

/// The fields to keep, from the reply to [`read`].
///
/// # Errors
///
/// [`MetadataError::Refused`] when the reply lists no video (it does not
/// exist or the sign-in cannot see it), [`MetadataError::Unreachable`]
/// when the reply cannot be read.
pub(super) fn kept_snippet(body: &[u8]) -> Result<KeptSnippet, MetadataError> {
    let reply = json::parse(body).ok_or(MetadataError::Unreachable)?;
    let items = reply
        .get("items")
        .and_then(Value::as_array)
        .ok_or(MetadataError::Unreachable)?;
    let snippet = items
        .first()
        .ok_or(MetadataError::Refused)?
        .get("snippet")
        .ok_or(MetadataError::Unreachable)?;
    let text = |key: &str| snippet.get(key).and_then(Value::as_str).map(str::to_owned);
    let tags = match snippet.get("tags") {
        None => Vec::new(),
        Some(tags) => tags
            .as_array()
            .ok_or(MetadataError::Unreachable)?
            .iter()
            .map(|tag| tag.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or(MetadataError::Unreachable)?,
    };
    Ok(KeptSnippet {
        description: text("description"),
        tags,
        default_language: text("defaultLanguage"),
        default_audio_language: text("defaultAudioLanguage"),
    })
}

/// The longest title YouTube takes, in characters.
const TITLE_MAX_CHARS: usize = 100;

/// Whether YouTube takes `title`.
fn takes_title(title: &str) -> bool {
    !title.is_empty() && title.chars().count() <= TITLE_MAX_CHARS && !title.contains(['<', '>'])
}

/// Whether `metadata` is in the form an update needs: a title YouTube
/// takes and a numeric category, both.
///
/// # Errors
///
/// [`MetadataError::Invalid`] otherwise.
pub(super) fn check(metadata: &StreamMetadata) -> Result<(), MetadataError> {
    if !takes_title(metadata.title()) || !is_number(metadata.category()) {
        return Err(MetadataError::Invalid);
    }
    Ok(())
}

/// The request that sets `metadata` on the video, with `kept` sent back.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a video ID,
/// [`MetadataError::Invalid`] without both a title and a numeric
/// category.
pub(super) fn update(
    base: &str,
    session: &ProviderSession,
    metadata: &StreamMetadata,
    kept: &KeptSnippet,
) -> Result<MetadataRequest, MetadataError> {
    let id = video_id(session)?;
    check(metadata)?;
    let mut snippet = vec![
        format!("\"title\":{}", json::string(metadata.title())),
        format!("\"categoryId\":{}", json::string(metadata.category())),
    ];
    if let Some(description) = &kept.description {
        snippet.push(format!("\"description\":{}", json::string(description)));
    }
    if !kept.tags.is_empty() {
        let tags: Vec<String> = kept.tags.iter().map(|tag| json::string(tag)).collect();
        snippet.push(format!("\"tags\":[{}]", tags.join(",")));
    }
    if let Some(language) = &kept.default_language {
        snippet.push(format!("\"defaultLanguage\":{}", json::string(language)));
    }
    if let Some(language) = &kept.default_audio_language {
        snippet.push(format!(
            "\"defaultAudioLanguage\":{}",
            json::string(language)
        ));
    }
    Ok(MetadataRequest {
        method: HttpMethod::Put,
        url: format!("{base}/youtube/v3/videos?part=snippet"),
        headers: vec![json_content()],
        body: Some(format!(
            "{{\"id\":{},\"snippet\":{{{}}}}}",
            json::string(id),
            snippet.join(",")
        )),
    })
}
