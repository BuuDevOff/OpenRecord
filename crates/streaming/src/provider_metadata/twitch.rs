//! Twitch: Modify Channel Information (to be checked by the owner against
//! <https://dev.twitch.tv/docs/api/reference/#modify-channel-information>).
//!
//! `PATCH {base}/helix/channels?broadcaster_id={id}` with the headers
//! `Authorization: Bearer {token}`, `Client-Id: {client id}` and
//! `Content-Type: application/json`, and a body holding only the fields
//! to change: `title` (Twitch refuses an empty one, so an empty title is
//! left out) and `game_id`, the category's ID as a string. The token
//! needs the `channel:manage:broadcast` scope; success is `204 No
//! Content`.

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_domain::stream::metadata::StreamMetadata;

use super::{is_number, json, json_content, HttpMethod, MetadataRequest, ProviderSession};

/// The catalog identifier.
pub(super) const PLATFORM: &str = "twitch";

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
    let client_id = session
        .client_id
        .as_deref()
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or(MetadataError::NotSignedIn)?;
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
        headers: vec![("Client-Id", client_id.to_owned()), json_content()],
        body: Some(format!("{{{}}}", fields.join(","))),
    })
}
