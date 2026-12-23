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
//! video's: `GET {base}/youtube/v3/liveBroadcasts?part=id&broadcastType=all
//! &broadcastStatus=active`, then `upcoming`, answers `{"items": [{"id":
//! ".."}]}`
//! (<https://developers.google.com/youtube/data/reference/rest/v3/liveBroadcasts/list>).
//! The title goes to the one that is live, or else to the only one waiting
//! to start. With several alike, nothing is changed, as on X: the list is
//! in no order YouTube states, and another broadcast's title and category
//! would be replaced.

use openrecord_application::ports::destinations::metadata::MetadataError;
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
            "{base}/youtube/v3/liveBroadcasts?part=id&broadcastType=all&broadcastStatus={status}"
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

/// The broadcast's video ID: YouTube's IDs are letters, digits, `-` and
/// `_`.
fn video_id(session: &ProviderSession) -> Result<&str, MetadataError> {
    session
        .target
        .as_deref()
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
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

/// Whether `metadata` is in the form an update needs: a title YouTube
/// takes and a numeric category, both.
///
/// # Errors
///
/// [`MetadataError::Invalid`] otherwise.
pub(super) fn check(metadata: &StreamMetadata) -> Result<(), MetadataError> {
    let title = metadata.title();
    let taken = !title.is_empty()
        && title.chars().count() <= TITLE_MAX_CHARS
        && !title.contains(['<', '>']);
    if !taken || !is_number(metadata.category()) {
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
