//! Twitch: Modify Channel Information (read on 2026-12-22,
//! <https://dev.twitch.tv/docs/api/reference/channels#modify-channel-information>).
//!
//! `PATCH {base}/helix/channels?broadcaster_id={id}` with the headers
//! `Authorization: Bearer {token}`, `Client-Id: {client id}` and
//! `Content-Type: application/json`, and a body holding only the fields
//! to change: `title` (up to 140 characters; Twitch refuses an empty one,
//! so an empty title is left out) and `game_id`, the category's ID as a
//! string (Twitch leaves the category alone for an unknown one). The token
//! needs the `channel:manage:broadcast` scope; success is `204 No
//! Content`.
//!
//! The broadcaster is the signed-in user: `GET {base}/helix/users`
//! without a parameter answers `{"data": [{"id": "..", ..}]}` for the
//! user of the token (Get Users,
//! <https://dev.twitch.tv/docs/api/reference/users#get-users>).

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_domain::stream::metadata::StreamMetadata;

use super::{is_number, json, json_content, HttpMethod, MetadataRequest, ProviderSession};

/// The catalog identifier.
pub(super) const PLATFORM: &str = "twitch";

/// The `Client-Id` header of `session`.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a client ID.
fn client_id(session: &ProviderSession) -> Result<(&'static str, String), MetadataError> {
    client_id_header(session.client_id.as_deref())
}

/// The `Client-Id` header of the app registered as `id`.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without an ID Twitch would give.
pub(super) fn client_id_header(id: Option<&str>) -> Result<(&'static str, String), MetadataError> {
    id.filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|id| ("Client-Id", id.to_owned()))
        .ok_or(MetadataError::NotSignedIn)
}

/// The request that asks who `session` is signed in as.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a client ID.
pub(super) fn signed_in_user(
    base: &str,
    session: &ProviderSession,
) -> Result<MetadataRequest, MetadataError> {
    Ok(MetadataRequest {
        method: HttpMethod::Get,
        url: format!("{base}/helix/users"),
        headers: vec![client_id(session)?],
        body: None,
    })
}

/// The user ID in the reply to [`signed_in_user`].
///
/// # Errors
///
/// [`MetadataError::Unreachable`] when the reply names no user.
pub(super) fn user_id(body: &[u8]) -> Result<String, MetadataError> {
    json::parse(body)
        .as_ref()
        .and_then(|reply| reply.get("data")?.as_array()?.first()?.get("id")?.as_str())
        .filter(|id| is_number(id))
        .map(str::to_owned)
        .ok_or(MetadataError::Unreachable)
}

/// The request that sets `metadata` on the broadcaster of `session`.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a client ID or a numeric
/// broadcaster ID, [`MetadataError::Invalid`] for a category that is not
/// a number.
pub(super) fn update(
    base: &str,
    session: &ProviderSession,
    metadata: &StreamMetadata,
) -> Result<MetadataRequest, MetadataError> {
    let client_id = client_id(session)?;
    let broadcaster = session
        .target
        .as_deref()
        .filter(|id| is_number(id))
        .ok_or(MetadataError::NotSignedIn)?;
    let mut fields = Vec::new();
    if !metadata.title().is_empty() {
        fields.push(format!("\"title\":{}", json::string(metadata.title())));
    }
    let category = metadata.category();
    if !category.is_empty() {
        if !is_number(category) {
            return Err(MetadataError::Invalid);
        }
        fields.push(format!("\"game_id\":{}", json::string(category)));
    }
    Ok(MetadataRequest {
        method: HttpMethod::Patch,
        url: format!("{base}/helix/channels?broadcaster_id={broadcaster}"),
        headers: vec![client_id, json_content()],
        body: Some(format!("{{{}}}", fields.join(","))),
    })
}
