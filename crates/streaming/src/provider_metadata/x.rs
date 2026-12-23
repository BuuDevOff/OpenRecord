//! X: the Livestream API's Update Broadcast by ID (read on 2026-12-22,
//! <https://docs.x.com/livestream-api/broadcasts/update-broadcast-by-id>).
//!
//! `PUT {base}/2/broadcasts/{id}` with `Authorization: Bearer {token}` and
//! a JSON body holding only the fields to change: `title`, which may not
//! be empty, and `live_category_id`, a word of X's list such as `gaming`.
//! A broadcast can be changed before it starts, while it is live and after
//! it ended. The token needs the `broadcast.read` and `broadcast.write`
//! scopes; success is `200 OK`.
//!
//! On X a title belongs to one broadcast, not to the channel, and a stream
//! key says nothing of the broadcast it feeds. So the user's broadcasts
//! are listed, `GET {base}/2/broadcasts?broadcast.fields=id,state`
//! (<https://docs.x.com/livestream-api/broadcasts/get-broadcasts>), and the
//! title goes to the one that is `RUNNING`, or else to the one not started
//! yet. With none, or several alike, nothing is changed: Open Record does
//! not guess which one the stream goes to.

use openrecord_application::ports::destinations::metadata::MetadataError;
use openrecord_domain::stream::metadata::StreamMetadata;

use super::json::{self, Value};
use super::{json_content, HttpMethod, MetadataRequest, ProviderSession};

/// The catalog identifier.
pub(super) const PLATFORM: &str = "x";

/// The states of a broadcast the stream may go to, in order: live, then
/// created and not live yet.
const OPEN_STATES: [&[&str]; 2] = [&["RUNNING"], &["PRE_PUBLISHED", "NOT_STARTED"]];

/// The request that lists the signed-in user's broadcasts, as many as one
/// reply holds.
pub(super) fn broadcasts(base: &str) -> MetadataRequest {
    MetadataRequest {
        method: HttpMethod::Get,
        url: format!("{base}/2/broadcasts?broadcast.fields=id,state&max_results=100"),
        headers: Vec::new(),
        body: None,
    }
}

/// Whether `id` has the form of a broadcast ID: up to 24 letters and
/// digits.
fn is_broadcast_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 24 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The broadcast the stream goes to, in the reply to [`broadcasts`].
///
/// # Errors
///
/// [`MetadataError::NoBroadcast`] with none open or several alike,
/// [`MetadataError::Unreachable`] when the reply cannot be read.
pub(super) fn open_broadcast(body: &[u8]) -> Result<String, MetadataError> {
    let reply = json::parse(body).ok_or(MetadataError::Unreachable)?;
    // A list without any broadcast has no `data`.
    let listed = match reply.get("data") {
        Some(data) => data.as_array().ok_or(MetadataError::Unreachable)?,
        None if reply.get("meta").is_some() => return Err(MetadataError::NoBroadcast),
        None => return Err(MetadataError::Unreachable),
    };
    let text = |broadcast: &Value, key: &str| {
        broadcast
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    for states in OPEN_STATES {
        let mut open = listed
            .iter()
            .filter(|broadcast| text(broadcast, "state").is_some_and(|s| states.contains(&&*s)));
        match (open.next(), open.next()) {
            (None, _) => {}
            (Some(only), None) => {
                return text(only, "id")
                    .filter(|id| is_broadcast_id(id))
                    .ok_or(MetadataError::Unreachable)
            }
            (Some(_), Some(_)) => return Err(MetadataError::NoBroadcast),
        }
    }
    Err(MetadataError::NoBroadcast)
}

/// The request that sets `metadata` on the broadcast of `session`.
///
/// # Errors
///
/// [`MetadataError::NotSignedIn`] without a broadcast ID.
pub(super) fn update(
    base: &str,
    session: &ProviderSession,
    metadata: &StreamMetadata,
) -> Result<MetadataRequest, MetadataError> {
    let id = session
        .target
        .as_deref()
        .filter(|id| is_broadcast_id(id))
        .ok_or(MetadataError::NotSignedIn)?;
    let mut fields = Vec::new();
    // An empty category would remove the broadcast's: it is left out.
    for (key, value) in [
        ("title", metadata.title()),
        ("live_category_id", metadata.category()),
    ] {
        if !value.is_empty() {
            fields.push(format!("\"{key}\":{}", json::string(value)));
        }
    }
    Ok(MetadataRequest {
        method: HttpMethod::Put,
        url: format!("{base}/2/broadcasts/{id}"),
        headers: vec![json_content()],
        body: Some(format!("{{{}}}", fields.join(","))),
    })
}
