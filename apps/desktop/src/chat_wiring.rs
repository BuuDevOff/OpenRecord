//! Chat in the app (ADR-0232, ADR-0255): the composition root hands the
//! chat panel the Twitch adapter it joins the enabled Twitch
//! destinations' chats through, and draws the chat's timestamps in the
//! system time zone. Chat Global itself is the services' one, shared by
//! everything that reads the chat.
//!
//! Nothing here contacts a chat server: the panel joins the chats only
//! when the user opens it. Twitch is read anonymously, so the app cannot
//! write to it: its destinations are listed as read-only targets.

use std::sync::Arc;

use openrecord_application::ports::chat::{ChatProvider, LocalClock};
use openrecord_domain::chat::UnixMillis;
use openrecord_streaming::chat::TwitchChat;
use openrecord_ui::UiServices;

/// `services` with the Twitch adapter (read anonymously, over TLS to
/// Twitch's chat server) and the system time zone.
pub(crate) fn with_chat(services: UiServices) -> UiServices {
    with_chat_providers(services, vec![Arc::new(TwitchChat::default())])
}

/// `services` with `providers` for the panel to join through, and the
/// system time zone.
fn with_chat_providers(services: UiServices, providers: Vec<Arc<dyn ChatProvider>>) -> UiServices {
    UiServices {
        chat_providers: providers,
        local_clock: Arc::new(SystemLocalClock),
        ..services
    }
}

/// The system time zone, read for each timestamp so that a change of
/// zone or of daylight saving time shows at once.
struct SystemLocalClock;

impl LocalClock for SystemLocalClock {
    fn utc_offset_minutes(&self, at: UnixMillis) -> Option<i32> {
        openrecord_platform::clock::utc_offset_minutes(at.as_millis())
    }
}

#[cfg(test)]
#[path = "chat_wiring_tests.rs"]
mod tests;
