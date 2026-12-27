//! The platforms this build can sign in to without a file from the user
//! (ADR-0370): Open Record's registration with each, given to the compiler
//! by the release workflow, never written in the source.
//!
//! A client identifier is public: it is in the address of every sign-in
//! page. Google and Kick also ask for a secret: it stays on the relay of
//! openrecord.studio, which adds it to the request and keeps nothing. The
//! same server says which identifiers a new sign-in uses, so that the
//! owner can change them without a new version (ADR-0379); those of the
//! build say which platforms are offered, and serve Twitch without it.
//!
//! A build without an identifier offers no sign-in on that platform, and
//! says so; `oauth-providers.json` still adds or replaces one.

use std::collections::BTreeMap;

use openrecord_application::ports::oauth::{OAuthProviderConfig, RedirectConfig, RedirectHost};
use openrecord_application::services::oauth::accounts::Route;
use openrecord_domain::platform::PlatformId;

/// The port of the redirect address registered with the platforms that
/// compare it whole.
const REDIRECT_PORT: u16 = 47_813;

/// The relay that adds Kick's client secret.
const KICK_RELAY: &str = "https://api.openrecord.studio/oauth/kick";

/// The relay that adds Google's. Signing out goes to Google directly,
/// which asks for no secret there.
const YOUTUBE_RELAY: &str = "https://api.openrecord.studio/oauth/youtube";

/// Where the client identifiers of today are read.
pub(crate) const REGISTERED_CLIENTS: &str = "https://api.openrecord.studio/oauth/apps";

/// How `platform` is reached.
pub(crate) fn route(platform: &PlatformId) -> Route {
    match platform.as_str() {
        "youtube" | "kick" => Route::Relayed,
        _ => Route::Direct,
    }
}

/// What this build knows of Open Record's registrations.
#[derive(Clone, Copy, Default)]
pub(crate) struct Registrations {
    /// Twitch's client identifier.
    pub twitch: Option<&'static str>,
    /// Google's client identifier.
    pub youtube: Option<&'static str>,
    /// Kick's client identifier.
    pub kick: Option<&'static str>,
}

impl Registrations {
    /// Those the compiler was given.
    pub(crate) const BUILT_IN: Self = Self {
        twitch: option_env!("OPENRECORD_TWITCH_CLIENT_ID"),
        youtube: option_env!("OPENRECORD_YOUTUBE_CLIENT_ID"),
        kick: option_env!("OPENRECORD_KICK_CLIENT_ID"),
    };

    /// The sign-in of each platform with a registration.
    pub(crate) fn providers(self) -> BTreeMap<PlatformId, OAuthProviderConfig> {
        // A workflow passes a variable nobody set as an empty text.
        let given = |value: Option<&'static str>| value.map(str::trim).filter(|v| !v.is_empty());
        let mut providers = BTreeMap::new();
        if let Some(client) = given(self.twitch) {
            providers.insert(PlatformId::new("twitch"), twitch(client));
        }
        if let Some(client) = given(self.youtube) {
            providers.insert(PlatformId::new("youtube"), youtube(client));
        }
        if let Some(client) = given(self.kick) {
            providers.insert(PlatformId::new("kick"), kick(client));
        }
        providers
    }
}

/// `http://localhost:47813/oauth/callback`, as Twitch and Kick know it.
fn fixed_redirect() -> RedirectConfig {
    RedirectConfig {
        host: RedirectHost::Localhost,
        port: Some(REDIRECT_PORT),
        ..RedirectConfig::default()
    }
}

fn owned(scopes: &[&str]) -> Vec<String> {
    scopes.iter().map(|scope| (*scope).to_owned()).collect()
}

/// A public client, so with PKCE alone
/// (<https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/>).
fn twitch(client: &str) -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.twitch.tv/oauth2/authorize".into(),
        token_endpoint: "https://id.twitch.tv/oauth2/token".into(),
        revocation_endpoint: Some("https://id.twitch.tv/oauth2/revoke".into()),
        client_id: client.into(),
        client_secret: None,
        scopes: owned(&[
            "channel:read:stream_key",
            "channel:manage:broadcast",
            "chat:read",
            "chat:edit",
        ]),
        extra_authorization_parameters: Vec::new(),
        redirect: fixed_redirect(),
    }
}

/// A desktop client, on any loopback port
/// (<https://developers.google.com/identity/protocols/oauth2/native-app>).
/// Without `prompt=consent`, a second sign-in gives nothing to renew it
/// with. The code and the tokens go through the relay.
fn youtube(client: &str) -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".into(),
        token_endpoint: format!("{YOUTUBE_RELAY}/token"),
        revocation_endpoint: Some("https://oauth2.googleapis.com/revoke".into()),
        client_id: client.into(),
        client_secret: None,
        scopes: owned(&["https://www.googleapis.com/auth/youtube.force-ssl"]),
        extra_authorization_parameters: vec![
            ("access_type".into(), "offline".into()),
            ("prompt".into(), "consent".into()),
        ],
        redirect: RedirectConfig::default(),
    }
}

/// The browser goes to Kick; the code and the tokens go through the relay
/// (<https://docs.kick.com/getting-started/generating-tokens-oauth2-flow>).
fn kick(client: &str) -> OAuthProviderConfig {
    OAuthProviderConfig {
        authorization_endpoint: "https://id.kick.com/oauth/authorize".into(),
        token_endpoint: format!("{KICK_RELAY}/token"),
        revocation_endpoint: Some(format!("{KICK_RELAY}/revoke")),
        client_id: client.into(),
        client_secret: None,
        scopes: owned(&[
            "channel:read",
            "channel:write",
            "streamkey:read",
            "chat:write",
        ]),
        extra_authorization_parameters: Vec::new(),
        redirect: fixed_redirect(),
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::services::destinations::metadata_api;
    use openrecord_updates::{KICK_CHAT_SCOPES, YOUTUBE_CHAT_SCOPES};

    use super::*;

    #[test]
    fn a_build_offers_the_platforms_it_is_registered_with_only() {
        assert!(Registrations::default().providers().is_empty());
        let unset = Registrations {
            twitch: Some(""),
            youtube: Some("  "),
            ..Registrations::default()
        };
        assert!(unset.providers().is_empty());
    }

    #[test]
    fn every_sign_in_is_usable_and_asks_for_what_the_app_does_with_it() {
        let providers = Registrations {
            twitch: Some("twitch1"),
            youtube: Some("google1"),
            kick: Some("kick1"),
        }
        .providers();
        assert_eq!(providers.len(), 3);
        for (platform, provider) in &providers {
            provider.validate().unwrap();
            let title = metadata_api(platform).unwrap().scope;
            assert!(provider.scopes.iter().any(|s| s == title), "{platform}");
            // No secret is ever in the program: the relay adds it.
            assert!(provider.client_secret.is_none());
            let relayed = provider.token_endpoint.contains("api.openrecord.studio");
            assert_eq!(relayed, route(platform) == Route::Relayed, "{platform}");
        }
        let asks = |platform: &str, scopes: &[&str]| {
            let asked = &providers[&PlatformId::new(platform)].scopes;
            scopes.iter().all(|s| asked.iter().any(|a| a == s))
        };
        assert!(asks("kick", &KICK_CHAT_SCOPES));
        assert!(YOUTUBE_CHAT_SCOPES
            .iter()
            .any(|scope| asks("youtube", &[*scope])));
        assert!(asks("twitch", &["channel:read:stream_key"]));
    }
}
