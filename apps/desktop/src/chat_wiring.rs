//! Chat in the app (ADR-0232, ADR-0255, ADR-0305): the composition root
//! hands the chat panel the adapters it joins the enabled destinations'
//! chats through, and draws the chat's timestamps in the system time zone.
//! Chat Global itself is the services' one, shared by everything that
//! reads the chat.
//!
//! Nothing here contacts a chat server: the panel joins the chats only
//! when the user opens it. Twitch is joined with the account linked to the
//! channel in Settings > Accounts, whose token is sent then, and can be
//! written to; without one it is read anonymously. YouTube and
//! Kick need such an account for anything, so their adapters are there
//! only when their sign-in is set up.
//!
//! What the adapters report as alerts goes to the alert widgets. The keys
//! and passphrases of the destinations, which no alert may show, are read
//! from the credential store as the chats are joined, never at launch.
//!
//! The chat's emote pictures and avatars are read over HTTPS from
//! Twitch's emote server and YouTube's picture server only, and only once
//! the user turns them on in the panel (ADR-0280); both are off at start.

use std::sync::Arc;

use openrecord_application::ports::chat::{
    ChatProvider, ChatSignIns, LocalClock, NoSignIns, PictureFetcher,
};
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository,
};
use openrecord_application::services::chat::DestinationSignIns;
use openrecord_domain::chat::UnixMillis;
use openrecord_streaming::chat::{TwitchChat, TWITCH_PICTURE_HOST};
use openrecord_ui::UiServices;
use openrecord_updates::{HttpsPictureFetcher, KickChat, YouTubeChat, YOUTUBE_PICTURE_HOST};

/// `services` with the chat adapters, the system time zone, the chat's
/// pictures read from the platforms' picture servers, and the chat's
/// alerts handed to the alert widgets.
pub(crate) fn with_chat(services: UiServices) -> UiServices {
    let providers = providers(&services);
    with_chat_providers(
        services,
        providers,
        Arc::new(HttpsPictureFetcher::new([
            TWITCH_PICTURE_HOST,
            YOUTUBE_PICTURE_HOST,
        ])),
    )
}

/// The chat adapters: Twitch always, and the platforms whose chat needs an
/// account when their sign-in is set up.
fn providers(services: &UiServices) -> Vec<Arc<dyn ChatProvider>> {
    let sign_ins: Arc<dyn ChatSignIns> = match &services.accounts {
        Some(accounts) => Arc::new(DestinationSignIns::new(
            Arc::clone(&services.destinations),
            Arc::clone(accounts),
        )),
        None => Arc::new(NoSignIns),
    };
    let mut providers: Vec<Arc<dyn ChatProvider>> = vec![Arc::new(
        TwitchChat::default().with_sign_ins(Arc::clone(&sign_ins)),
    )];
    let signed_in: [Arc<dyn ChatProvider>; 2] = [
        Arc::new(YouTubeChat::new(Arc::clone(&sign_ins))),
        Arc::new(KickChat::new(sign_ins)),
    ];
    providers.extend(signed_in.into_iter().filter(|provider| {
        services
            .accounts
            .as_ref()
            .is_some_and(|accounts| accounts.offers(&provider.platform()))
    }));
    providers
}

/// `services` with `providers` for the panel to join through, the system
/// time zone, the chat's pictures read through `pictures`, and its alerts.
fn with_chat_providers(
    services: UiServices,
    providers: Vec<Arc<dyn ChatProvider>>,
    pictures: Arc<dyn PictureFetcher>,
) -> UiServices {
    services.chat.read_pictures_through(pictures);
    services.chat.send_alerts_to(Arc::clone(&services.alerts));
    let destinations = Arc::clone(&services.destinations);
    let credentials = Arc::clone(&services.credentials);
    services
        .alerts
        .read_secrets_with(move || stream_secrets(&*destinations, &*credentials));
    UiServices {
        chat_providers: providers,
        local_clock: Arc::new(SystemLocalClock),
        ..services
    }
}

/// The stream keys and passphrases of the destinations. One that cannot be
/// read is left out: an alert that shows it is still masked by its shape.
fn stream_secrets(
    destinations: &dyn DestinationRepository,
    credentials: &dyn CredentialStore,
) -> Vec<String> {
    let destinations = destinations.list().unwrap_or_default();
    destinations
        .iter()
        .flat_map(|destination| {
            [CredentialKind::StreamKey, CredentialKind::SrtPassphrase].map(|kind| CredentialKey {
                destination: destination.id,
                kind,
            })
        })
        .filter_map(|key| credentials.load(key).ok().flatten())
        .map(|secret| secret.expose().to_owned())
        .collect()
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
