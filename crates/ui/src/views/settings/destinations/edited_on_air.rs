//! What a running stream makes of a destination edited in Settings: its
//! title goes to the platform at once, and its key and server are read
//! again only when the channel connects again, which the page says. A
//! platform that gave a new key closes the connection of the old one
//! later, in the middle of the stream, and the user is told before.

use openrecord_application::ports::live::{GoLive, LiveStatus};
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::Destination;

use crate::locale::Key;

/// What an edit changed, beside the channel's name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Edited {
    /// The key, the server or the stream settings.
    pub connection: bool,
    /// The title or the category.
    pub title: bool,
}

/// Whether `before` and `after`, one destination, connect elsewhere.
pub(super) fn connects_elsewhere(
    before: Option<&Destination>,
    after: Option<&Destination>,
) -> bool {
    let server = |destination: &Destination| {
        (
            destination.platform.clone(),
            destination.protocol,
            destination.ingest_url.clone(),
        )
    };
    before.map(server) != after.map(server)
}

/// Let the stream `live` runs follow what `edited` changed of `id`, whose
/// link `statuses` give. What is returned is said above the list: the
/// channel goes on with what it connected with.
pub(super) fn follow(
    live: &dyn GoLive,
    statuses: &[DestinationStatus],
    id: DestinationId,
    edited: Edited,
) -> Option<Key> {
    if !matches!(live.status(), LiveStatus::Live { .. }) {
        return None;
    }
    if edited.title {
        // A channel that is not in the stream gets its title with the
        // next one; what the platform refuses is told as at Go Live.
        if let Err(error) = live.set_title(id) {
            tracing::info!(%error, destination = id.get(), "go live: a channel's title");
        }
    }
    let publishes = statuses.iter().any(|channel| {
        channel.destination == id
            && !matches!(
                channel.status,
                // Retry, or its switch, connects it with what was saved.
                LinkStatus::Idle | LinkStatus::Stopped | LinkStatus::Failed { .. }
            )
    });
    (edited.connection && publishes).then_some(Key::DestEditedOnAir)
}
