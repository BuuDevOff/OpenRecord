//! Kick: the public API's channel update (to be checked by the owner
//! against <https://docs.kick.com/apis/channels>).
//!
//! `PATCH {base}/public/v1/channels` with `Authorization: Bearer {token}`
//! and `Content-Type: application/json`, and a body holding only the
//! fields to change: `stream_title` and `category_id`, the category's ID
//! as a number. It changes the channel of the signed-in user; the token
//! needs the `channel:write` scope; success is `204 No Content`.

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_domain::stream::metadata::StreamMetadata;

use super::{is_number, json, json_content, HttpMethod, MetadataRequest};

/// The catalog identifier.
pub(super) const PLATFORM: &str = "kick";

/// The request that sets `metadata` on the signed-in user's channel.
///
/// # Errors
///
/// [`MetadataError::Invalid`] for a category that is not a number that
/// fits 64 bits.
pub(super) fn update(
    base: &str,
    metadata: &StreamMetadata,
) -> Result<MetadataRequest, MetadataError> {
    let mut fields = Vec::new();
    if !metadata.title().is_empty() {
        fields.push(format!(
            "\"stream_title\":{}",
            json::string(metadata.title())
        ));
    }
    let category = metadata.category();
    if !category.is_empty() {
        let number: u64 = category
            .parse()
            .ok()
            .filter(|_| is_number(category))
            .ok_or(MetadataError::Invalid)?;
        fields.push(format!("\"category_id\":{number}"));
    }
    Ok(MetadataRequest {
        method: HttpMethod::Patch,
        url: format!("{base}/public/v1/channels"),
        headers: vec![json_content()],
        body: Some(format!("{{{}}}", fields.join(","))),
    })
}
