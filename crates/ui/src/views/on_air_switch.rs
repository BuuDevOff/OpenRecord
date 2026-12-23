//! One channel of the running stream stopped or started alone when its
//! switch moves (ADR-0234), from the Channels panel and from Settings >
//! Destinations: a channel switched off or removed on either leaves the
//! air, and one the stream cannot take says why.

use openrecord_application::ports::live::{GoLive, LiveError};
use openrecord_domain::ids::DestinationId;

use crate::locale::{Key, Reason, Sentence};

/// Stop channel `id` alone in the running stream, or start it again when
/// `on`: the other channels, and a recording, go on untouched. A channel
/// the stream was not started for joins at the next Go Live. Nothing
/// happens while no stream runs.
///
/// Blocks while the channel drains or its key is read, so run it on the
/// background executor. What it came to shows in the channel's status;
/// what is returned is said beside the channels: the switch is saved, and
/// the stream did not follow it.
pub(crate) fn switch_alone(live: &dyn GoLive, id: DestinationId, on: bool) -> Option<Sentence> {
    follow(live, id, on, Key::PanelSwitchNotFollowed)
}

/// Stop channel `id`, whose destination was just removed, as
/// [`switch_alone`] does. What is returned says that the stream still goes
/// to it, and how to end that: it has no row left.
pub(crate) fn removed_alone(live: &dyn GoLive, id: DestinationId) -> Option<Sentence> {
    follow(live, id, false, Key::DestRemovedNotFollowed)
}

/// Move channel `id` of the running stream; `not_followed` when it refused.
fn follow(live: &dyn GoLive, id: DestinationId, on: bool, not_followed: Key) -> Option<Sentence> {
    let error = if on {
        live.start_destination(id)
    } else {
        live.stop_destination(id)
    }
    .err()?;
    tracing::info!(%error, destination = id.get(), on, "go live: a channel's switch");
    let heard = match &error {
        LiveError::NotLive => false,
        _ if on => true,
        // Off, and not in the stream: it is where the user wants it.
        LiveError::Failed(why) => why != openrecord_application::services::live::NOT_IN_STREAM,
        _ => true,
    };
    heard.then(|| Sentence::new(not_followed).with_reason("error", Reason::of(&error)))
}
