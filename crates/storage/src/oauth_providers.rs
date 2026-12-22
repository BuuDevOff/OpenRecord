//! The platforms' OAuth registrations the owner fills in, read from a
//! JSON file, normally [`OAUTH_PROVIDERS_FILE`] in [`crate::config_dir`]
//! (ADR-0189).
//!
//! The program ships with no client identifier or secret: the owner
//! registers the app with each platform and writes this file (see
//! `docs/accounts/oauth.md`). The file is only read, never written; a
//! missing file means no platform offers a sign-in.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.oauth-providers",
//!   "version": 1,
//!   "providers": {
//!     "twitch": {
//!       "authorization_endpoint": "https://…",
//!       "token_endpoint": "https://…",
//!       "revocation_endpoint": "https://…",
//!       "client_id": "…",
//!       "client_secret": null,
//!       "scopes": ["…"],
//!       "extra_authorization_parameters": { "name": "value" },
//!       "redirect": { "host": "127.0.0.1", "port": null, "path": "/oauth/callback" }
//!     }
//!   }
//! }
//! ```
//!
//! Each key is a platform identifier of the catalog whose platform
//! accepts an OAuth sign-in. `revocation_endpoint`, `client_secret`,
//! `scopes`, `extra_authorization_parameters` and `redirect` (and each of
//! its fields) may be left out. Unknown fields are refused, so a typo is
//! not silently ignored. Errors name the platform and the rule, never a
//! value: a client secret may be in the file.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::oauth::{
    OAuthError, OAuthProviderConfig, RedirectConfig, RedirectHost,
};
use openrecord_domain::platform::{self, PlatformId, PlatformInfo};
use serde::Deserialize;
use thiserror::Error;

/// The file's name in the per-user config directory.
pub const OAUTH_PROVIDERS_FILE: &str = "oauth-providers.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.oauth-providers";
/// The only version this build reads.
const VERSION: u64 = 1;
/// The largest file read.
const MAX_FILE_BYTES: u64 = 256 * 1024;

/// Why the file could not be used. No variant holds a value from it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum OAuthProvidersFileError {
    /// The file could not be read.
    #[error("the OAuth provider file could not be read")]
    Unreadable,
    /// The file is larger than this build reads.
    #[error("the OAuth provider file is too large")]
    TooLarge,
    /// The file is not valid JSON of the expected shape.
    #[error("the OAuth provider file is not in the expected format")]
    Malformed,
    /// The `format` or `version` is not one this build reads.
    #[error("the OAuth provider file has a format or version this build does not read")]
    UnsupportedVersion,
    /// A key is not a platform of the catalog that accepts OAuth.
    #[error("the OAuth provider file names a platform that has no OAuth sign-in")]
    UnknownPlatform,
    /// A platform's entry does not validate.
    #[error("the OAuth configuration of {platform} is invalid: {error}")]
    Invalid {
        /// The platform identifier.
        platform: String,
        /// What is wrong, as a fixed sentence.
        error: OAuthError,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    version: u64,
    #[serde(default)]
    providers: BTreeMap<String, Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    authorization_endpoint: String,
    token_endpoint: String,
    #[serde(default)]
    revocation_endpoint: Option<String>,
    client_id: String,
    #[serde(default)]
    client_secret: Option<String>,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    extra_authorization_parameters: BTreeMap<String, String>,
    #[serde(default)]
    redirect: Option<Redirect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redirect {
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    path: Option<String>,
}

/// Read the file at `path`; a missing file gives no provider.
pub fn load_oauth_providers(
    path: &Path,
) -> Result<BTreeMap<PlatformId, OAuthProviderConfig>, OAuthProvidersFileError> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(_) => return Err(OAuthProvidersFileError::Unreadable),
    };
    if metadata.len() > MAX_FILE_BYTES {
        return Err(OAuthProvidersFileError::TooLarge);
    }
    let text =
        Secret::new(fs::read_to_string(path).map_err(|_| OAuthProvidersFileError::Unreadable)?);
    parse_oauth_providers(text.expose())
}

/// Parse and check the file's `text`.
pub fn parse_oauth_providers(
    text: &str,
) -> Result<BTreeMap<PlatformId, OAuthProviderConfig>, OAuthProvidersFileError> {
    let file: File = serde_json::from_str(text).map_err(|_| OAuthProvidersFileError::Malformed)?;
    if file.format != FORMAT || file.version != VERSION {
        return Err(OAuthProvidersFileError::UnsupportedVersion);
    }
    let mut providers = BTreeMap::new();
    for (key, entry) in file.providers {
        let id = PlatformId::new(key);
        let accepts_oauth = platform::find(&id).is_some_and(PlatformInfo::offers_sign_in);
        if !accepts_oauth {
            return Err(OAuthProvidersFileError::UnknownPlatform);
        }
        let redirect = match entry.redirect {
            None => RedirectConfig::default(),
            Some(redirect) => {
                let defaults = RedirectConfig::default();
                let host = match redirect.host.as_deref() {
                    None | Some("127.0.0.1") => RedirectHost::Ipv4Loopback,
                    Some("localhost") => RedirectHost::Localhost,
                    Some(_) => {
                        return Err(OAuthProvidersFileError::Invalid {
                            platform: id.to_string(),
                            error: OAuthError::InvalidConfiguration(
                                "the redirect host must be 127.0.0.1 or localhost",
                            ),
                        })
                    }
                };
                RedirectConfig {
                    host,
                    port: redirect.port,
                    path: redirect.path.unwrap_or(defaults.path),
                }
            }
        };
        let config = OAuthProviderConfig {
            authorization_endpoint: entry.authorization_endpoint,
            token_endpoint: entry.token_endpoint,
            revocation_endpoint: entry.revocation_endpoint,
            client_id: entry.client_id,
            client_secret: entry.client_secret.map(Secret::new),
            scopes: entry.scopes,
            extra_authorization_parameters: entry
                .extra_authorization_parameters
                .into_iter()
                .collect(),
            redirect,
        };
        config
            .validate()
            .map_err(|error| OAuthProvidersFileError::Invalid {
                platform: id.to_string(),
                error,
            })?;
        providers.insert(id, config);
    }
    Ok(providers)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "format": "openrecord.oauth-providers",
      "version": 1,
      "providers": {
        "twitch": {
          "authorization_endpoint": "https://id.example.test/authorize",
          "token_endpoint": "https://id.example.test/token",
          "revocation_endpoint": "https://id.example.test/revoke",
          "client_id": "client-1",
          "client_secret": "file-secret-value",
          "scopes": ["a:b"],
          "redirect": { "host": "localhost", "port": 3000, "path": "/cb" }
        },
        "youtube": {
          "authorization_endpoint": "https://id.example.test/auth",
          "token_endpoint": "https://id.example.test/token",
          "client_id": "client-2",
          "extra_authorization_parameters": { "access_type": "offline" }
        }
      }
    }"#;

    #[test]
    fn a_filled_in_file_gives_one_configuration_per_platform() {
        let providers = parse_oauth_providers(SAMPLE).unwrap();
        let twitch = &providers[&PlatformId::new("twitch")];
        assert_eq!(twitch.client_id, "client-1");
        assert_eq!(
            twitch.client_secret.as_ref().unwrap().expose(),
            "file-secret-value"
        );
        assert_eq!(
            twitch.redirect,
            RedirectConfig {
                host: RedirectHost::Localhost,
                port: Some(3000),
                path: "/cb".into()
            }
        );
        let youtube = &providers[&PlatformId::new("youtube")];
        assert_eq!(youtube.revocation_endpoint, None);
        assert_eq!(youtube.redirect, RedirectConfig::default());
        assert_eq!(
            youtube.extra_authorization_parameters,
            vec![("access_type".to_owned(), "offline".to_owned())]
        );
        assert!(!format!("{providers:?}").contains("file-secret-value"));
    }

    /// Kick streams with a key, but its chat is written to with a sign-in.
    #[test]
    fn kick_may_be_set_up_for_its_chat() {
        let kick = SAMPLE.replace("\"youtube\"", "\"kick\"");
        let providers = parse_oauth_providers(&kick).unwrap();
        assert!(providers.contains_key(&PlatformId::new("kick")));
    }

    #[test]
    fn a_missing_file_gives_no_provider() {
        let path = std::env::temp_dir().join("openrecord-oauth-providers-missing-test.json");
        let _ = fs::remove_file(&path);
        assert!(load_oauth_providers(&path).unwrap().is_empty());
    }

    #[test]
    fn a_file_on_disk_is_read() {
        let dir = std::env::temp_dir().join(format!("openrecord-oauth-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(OAUTH_PROVIDERS_FILE);
        fs::write(&path, SAMPLE).unwrap();
        assert_eq!(load_oauth_providers(&path).unwrap().len(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn errors_name_the_rule_and_never_a_value() {
        let cases = [
            ("not json", OAuthProvidersFileError::Malformed),
            (
                r#"{"format":"openrecord.oauth-providers","version":2,"providers":{}}"#,
                OAuthProvidersFileError::UnsupportedVersion,
            ),
            (
                r#"{"format":"other","version":1,"providers":{}}"#,
                OAuthProvidersFileError::UnsupportedVersion,
            ),
            (
                r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"vimeo":
                {"authorization_endpoint":"https://a.test/a","token_endpoint":"https://a.test/t","client_id":"c"}}}"#,
                OAuthProvidersFileError::UnknownPlatform,
            ),
            (
                r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"nowhere":
                {"authorization_endpoint":"https://a.test/a","token_endpoint":"https://a.test/t","client_id":"c"}}}"#,
                OAuthProvidersFileError::UnknownPlatform,
            ),
            (
                r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"twitch":
                {"authorization_endpoint":"https://a.test/a","token_endpoint":"https://a.test/t","client_id":"c","client_secret":"leaky-secret","typo":1}}}"#,
                OAuthProvidersFileError::Malformed,
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_oauth_providers(text).unwrap_err(), expected, "{text}");
        }
        let plain = r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"twitch":
            {"authorization_endpoint":"https://a.test/a","token_endpoint":"http://a.test/t","client_id":"c","client_secret":"leaky-secret"}}}"#;
        let error = parse_oauth_providers(plain).unwrap_err();
        assert!(matches!(error, OAuthProvidersFileError::Invalid { .. }));
        let printed = format!("{error} {error:?}");
        assert!(printed.contains("twitch"));
        assert!(!printed.contains("leaky-secret"));
        assert!(!printed.contains("a.test"));
        let host = r#"{"format":"openrecord.oauth-providers","version":1,"providers":{"twitch":
            {"authorization_endpoint":"https://a.test/a","token_endpoint":"https://a.test/t","client_id":"c","redirect":{"host":"0.0.0.0"}}}}"#;
        assert!(matches!(
            parse_oauth_providers(host).unwrap_err(),
            OAuthProvidersFileError::Invalid { .. }
        ));
    }
}
