//! Twitch asks each app to check the sign-ins it holds when it starts and
//! every hour (<https://dev.twitch.tv/docs/authentication/validate-tokens/>,
//! ADR-0370): the user may have removed the app's access on Twitch.
//!
//! Only the Twitch channels whose account is connected are checked, with
//! Twitch itself. A sign-in Twitch refuses is renewed; when it cannot be,
//! it is forgotten and Settings > Accounts asks to connect again.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::destinations::{DestinationRepository, Secret};
use openrecord_application::services::oauth::accounts::AccountLinks;
use openrecord_domain::platform::PlatformId;
use openrecord_ui::UiServices;
use openrecord_updates::platform_api::PlatformApiClient;
use tracing::{info, warn};

/// Where Twitch says whether a sign-in still holds.
const VALIDATE: &str = "https://id.twitch.tv/oauth2/validate";

/// How often Twitch asks for it.
const EVERY: Duration = Duration::from_secs(3600);

/// The first check, once the app has finished starting.
const FIRST: Duration = Duration::from_secs(20);

const THREAD: &str = "openrecord-twitch-check";

/// Check the Twitch accounts of `services` from now on, when this build
/// signs in to Twitch at all.
pub(crate) fn start(services: &UiServices) {
    let Some(links) = services.accounts.clone() else {
        return;
    };
    if !links.offers(&PlatformId::new("twitch")) {
        return;
    }
    let destinations = Arc::clone(&services.destinations);
    let spawned = thread::Builder::new().name(THREAD.into()).spawn(move || {
        let mut client = None;
        thread::sleep(FIRST);
        loop {
            check(&links, destinations.as_ref(), |token| {
                let client = client.get_or_insert_with(PlatformApiClient::new);
                let answer = client.send("GET", VALIDATE, &[], None, token);
                answer.ok().map(|(status, _)| status)
            });
            thread::sleep(EVERY);
        }
    });
    if let Err(error) = spawned {
        warn!(%error, "the Twitch sign-ins are not checked in this session");
    }
}

/// Check each Twitch account of `destinations` with `ask`, which gives the
/// status Twitch answered to a token, or `None` without an answer.
fn check(
    links: &AccountLinks,
    destinations: &dyn DestinationRepository,
    mut ask: impl FnMut(&Secret) -> Option<u16>,
) {
    let twitch = PlatformId::new("twitch");
    let Ok(listed) = destinations.list() else {
        return;
    };
    for destination in listed.iter().filter(|listed| listed.platform == twitch) {
        let Ok(session) = links.session(destination.id, &twitch) else {
            continue;
        };
        if ask(&session.access_token) != Some(401) {
            continue;
        }
        links.forget(destination.id);
        match links.session(destination.id, &twitch) {
            Ok(_) => info!(destination = destination.id.get(), "Twitch sign-in renewed"),
            Err(error) => {
                warn!(destination = destination.id.get(), %error, "Twitch sign-in ended");
            }
        }
    }
}

#[cfg(test)]
#[path = "twitch_checks_tests.rs"]
mod tests;
