//! Destination management (TASK.md section 9, ADR-0014).
//!
//! [`DestinationService`] is the one place that adds, edits and removes the
//! user's streaming destinations. It checks every destination against the
//! platform catalog ([`openrecord_domain::platform`]), keeps the stream key
//! in the [`CredentialStore`] and never in the [`DestinationRepository`],
//! and orders the two writes so that our own failures never leave a secret
//! behind without its destination.
//!
//! # Threading
//!
//! Every method calls the ports synchronously, and the ports may block: a
//! settings file is synced to disk, and the operating system's credential
//! store may show an unlock prompt. Call the service from a background
//! executor, never from the UI thread (`docs/architecture/threading.md`).
//!
//! # Secrets
//!
//! Stream keys and SRT passphrases enter as [`Secret`] and leave only in
//! a [`PublishTarget`], resolved when a stream starts. Error messages never repeat a channel
//! name, a URL or a key, so they can be logged and shown as they are.
//!
//! # Identifiers
//!
//! A new destination gets the largest identifier in use plus one. Removing
//! the destination with the largest identifier and adding another one
//! therefore reuses that identifier: state keyed by [`DestinationId`]
//! elsewhere must be dropped when its destination is removed.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, AuthMethod, PlatformId, PlatformInfo};
use openrecord_domain::stream::{addressed_plugin, Destination, Protocol, ServerOrigin};
use openrecord_domain::DomainError;
use thiserror::Error;
use tracing::warn;

use openrecord_domain::stream::profile::ProfileError;

use crate::errors::ApplicationError;
use crate::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository, Secret,
};
use crate::ports::encoding::BackendDescriptor;
use crate::ports::preferences::PreferencesStore;

mod metadata;
mod profiles;

pub use metadata::{
    metadata_api, unused_metadata_api, CategoryForm, EnabledMetadata, MetadataApi,
    MetadataFormProblem, MetadataOutcome, MetadataPublisher, TitleFailedHook, UnsetTitle,
    UnusedMetadataApi, APIS_READ_ON, METADATA_APIS, UNUSED_METADATA_APIS,
};
pub use profiles::{
    check_encoders, stream_codec, video_codec, EnabledProfile, EncoderProblem, ResolvedProfiles,
    StreamProfiles,
};

/// Longest accepted channel name, in characters.
pub const MAX_CHANNEL_CHARS: usize = 100;

/// Longest accepted server URL, in bytes.
pub const MAX_INGEST_URL_BYTES: usize = 2048;

/// Longest accepted stream key, in bytes. Windows Credential Manager stores
/// a secret as UTF-16 in at most 2560 bytes (`CRED_MAX_CREDENTIAL_BLOB_SIZE`),
/// and 1024 UTF-8 bytes never take more than 2048 bytes as UTF-16.
pub const MAX_STREAM_KEY_BYTES: usize = 1024;

/// Shortest accepted SRT passphrase, in bytes (libsrt's `SRTO_PASSPHRASE`).
pub const MIN_SRT_PASSPHRASE_BYTES: usize = 10;

/// Longest accepted SRT passphrase, in bytes: 79, the most FFmpeg, OBS
/// and the SRT library of this build take (`SRTO_PASSPHRASE`).
pub const MAX_SRT_PASSPHRASE_BYTES: usize = 79;

/// What the user entered for a destination, before it is checked. `Debug`
/// shows only the origin of the server URL, which may hold a pasted key.
#[derive(Clone, PartialEq, Eq)]
pub struct DestinationDraft {
    /// Catalog entry of the platform.
    pub platform: PlatformId,
    /// Channel name or handle, shown in Production.
    pub channel: String,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Server URL without the stream key. `None`, or only whitespace, uses
    /// the platform's documented server for `protocol`.
    pub ingest_url: Option<String>,
    /// Whether the destination goes live with the next stream.
    pub enabled: bool,
}

impl fmt::Debug for DestinationDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DestinationDraft")
            .field("platform", &self.platform)
            .field("channel", &self.channel)
            .field("protocol", &self.protocol)
            .field("ingest_url", &self.ingest_url.as_deref().map(ServerOrigin))
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// What [`DestinationService::update`] does with the stored stream key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamKeyChange {
    /// Leave the stored key as it is.
    Keep,
    /// Store this key instead.
    Replace(Secret),
    /// Delete the stored key.
    Remove,
}

/// What [`DestinationService::update_with_srt_passphrase`] does with the
/// stored SRT passphrase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SrtPassphraseChange {
    /// Leave the stored passphrase as it is. When the destination no longer
    /// uses SRT, the passphrase is deleted instead.
    Keep,
    /// Store this passphrase instead. Only an SRT destination accepts one.
    Replace(Secret),
    /// Delete the stored passphrase.
    Remove,
}

/// Everything a streaming adapter needs to publish to one destination.
///
/// The server URL and the stream key stay separate: the adapter composes
/// them as its protocol requires (an RTMP path segment, an SRT `streamid`,
/// a WHIP bearer token). An SRT destination may also carry the passphrase
/// its ingest encrypts with. The URL was checked to carry no user name,
/// password, SRT passphrase or SRT stream ID, but a key the user pasted
/// into the URL path cannot be told apart from the path (ADR-0014), so do
/// not log the URL either. The `Debug` output redacts the key, and shows
/// only the scheme and the host of the URL.
pub struct PublishTarget {
    /// The destination.
    pub destination: DestinationId,
    /// Its platform.
    pub platform: PlatformId,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Server URL, without the stream key.
    pub server_url: String,
    /// The stream key. `None` only for a custom server that needs none, and
    /// always for a plugin.
    pub stream_key: Option<Secret>,
    /// The SRT passphrase, if one is stored. Always `None` for a protocol
    /// other than SRT.
    pub srt_passphrase: Option<Secret>,
}

impl fmt::Debug for PublishTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublishTarget")
            .field("destination", &self.destination)
            .field("platform", &self.platform)
            .field("protocol", &self.protocol)
            .field("server_url", &ServerOrigin(&self.server_url))
            .field("stream_key", &self.stream_key)
            .field("srt_passphrase", &self.srt_passphrase)
            .finish()
    }
}

/// One destination resolved by [`DestinationService::resolve_enabled`].
pub type ResolvedTarget = (DestinationId, Result<PublishTarget, DestinationError>);

/// Why a channel name was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelProblem {
    /// Empty, or only whitespace.
    Empty,
    /// Longer than [`MAX_CHANNEL_CHARS`].
    TooLong,
    /// Contains a control character.
    ControlCharacter,
}

impl fmt::Display for ChannelProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the channel name is empty",
            Self::TooLong => "the channel name is longer than 100 characters",
            Self::ControlCharacter => "the channel name contains a control character",
        })
    }
}

/// Why a server URL was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlProblem {
    /// Longer than [`MAX_INGEST_URL_BYTES`].
    TooLong,
    /// Contains a character outside ASCII.
    NotAscii,
    /// Contains whitespace.
    Whitespace,
    /// Contains a control character.
    ControlCharacter,
    /// Does not start with `scheme://`.
    MissingScheme,
    /// The scheme does not match the protocol.
    WrongScheme {
        /// The scheme the protocol uses.
        expected: &'static str,
    },
    /// A WHIP URL uses `http` to a host other than this computer.
    InsecureWhip,
    /// No host after the scheme.
    MissingHost,
    /// The host contains characters a host name or IP address cannot.
    InvalidHost,
    /// The port is not a number from 1 to 65535.
    InvalidPort,
    /// An RTMP or RTMPS URL has no path, which names the application.
    MissingPath,
    /// The URL carries a user name or password (`user:password@host`).
    UserInfo,
    /// The URL has a `#` fragment.
    Fragment,
    /// An SRT URL carries a `passphrase` or `streamid` parameter.
    SrtSecretInQuery,
    /// The address does not name a plugin and nothing else.
    NoPlugin,
}

impl fmt::Display for UrlProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => f.write_str("the URL is longer than 2048 bytes"),
            Self::NotAscii => f.write_str("the URL contains non-ASCII characters"),
            Self::Whitespace => f.write_str("the URL contains whitespace"),
            Self::ControlCharacter => f.write_str("the URL contains a control character"),
            Self::MissingScheme => {
                f.write_str("the URL does not start with a scheme such as rtmps://")
            }
            Self::WrongScheme { expected } => {
                write!(f, "the URL must start with {expected}:// for this protocol")
            }
            Self::InsecureWhip => {
                f.write_str("a WHIP URL must use https, or http only to this computer")
            }
            Self::MissingHost => f.write_str("the URL has no host"),
            Self::InvalidHost => f.write_str("the URL host is not a valid name or address"),
            Self::InvalidPort => f.write_str("the URL port is not a number from 1 to 65535"),
            Self::MissingPath => f.write_str("the URL has no path after the host, such as /live"),
            Self::UserInfo => f.write_str(
                "the URL contains a user name or password; put credentials in the stream key field",
            ),
            Self::Fragment => f.write_str("the URL contains a # fragment"),
            Self::NoPlugin => f.write_str("the address does not name a plugin"),
            Self::SrtSecretInQuery => f.write_str(
                "the SRT URL contains a passphrase or streamid; put the passphrase in its field and the stream ID in the stream key field",
            ),
        }
    }
}

/// Why a stream key was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyProblem {
    /// Empty, or only whitespace.
    Empty,
    /// Longer than [`MAX_STREAM_KEY_BYTES`].
    TooLong,
    /// Contains whitespace between other characters.
    Whitespace,
    /// Contains a control character.
    ControlCharacter,
}

impl fmt::Display for KeyProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the stream key is empty",
            Self::TooLong => "the stream key is longer than 1024 bytes",
            Self::Whitespace => "the stream key contains whitespace",
            Self::ControlCharacter => "the stream key contains a control character",
        })
    }
}

/// Why an SRT passphrase was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseProblem {
    /// Empty, or only whitespace.
    Empty,
    /// Shorter than [`MIN_SRT_PASSPHRASE_BYTES`].
    TooShort,
    /// Longer than [`MAX_SRT_PASSPHRASE_BYTES`].
    TooLong,
    /// Contains a control character.
    ControlCharacter,
}

impl fmt::Display for PassphraseProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the SRT passphrase is empty",
            Self::TooShort => "the SRT passphrase is shorter than 10 bytes",
            Self::TooLong => "the SRT passphrase is longer than 79 bytes",
            Self::ControlCharacter => "the SRT passphrase contains a control character",
        })
    }
}

/// Errors of [`DestinationService`]. No message contains a channel name, a
/// URL, a stream key or a passphrase.
#[derive(Debug, Error)]
pub enum DestinationError {
    /// No destination has this identifier.
    #[error("destination {} does not exist", .0.get())]
    NotFound(DestinationId),
    /// The platform is not in the catalog.
    #[error("the platform is not in the catalog")]
    UnknownPlatform(PlatformId),
    /// The channel name was rejected.
    #[error("invalid channel name: {0}")]
    InvalidChannel(ChannelProblem),
    /// The platform documents no ingest over this protocol.
    #[error("{platform} does not document ingest over {}", protocol_name(*.protocol))]
    UnsupportedProtocol {
        /// The platform.
        platform: PlatformId,
        /// The rejected protocol.
        protocol: Protocol,
    },
    /// The server URL was rejected.
    #[error("invalid server URL: {0}")]
    InvalidIngestUrl(UrlProblem),
    /// The platform documents no fixed server for the protocol, so the user
    /// must paste the one it issued.
    #[error("this platform issues the server URL per account, stream or event: paste it from the platform")]
    IngestUrlRequired,
    /// The stream key was rejected.
    #[error("invalid stream key: {0}")]
    InvalidStreamKey(KeyProblem),
    /// The SRT passphrase was rejected.
    #[error("invalid SRT passphrase: {0}")]
    InvalidSrtPassphrase(PassphraseProblem),
    /// A passphrase was given for a destination that does not use SRT.
    #[error("only an SRT destination takes a passphrase")]
    SrtPassphraseNeedsSrt,
    /// The platform only accepts an OAuth sign-in, which is not available
    /// yet.
    #[error("this platform needs an account sign-in, which is not available yet")]
    OAuthRequired,
    /// The destination needs a stream key and none is stored.
    #[error("no stream key is stored for destination {}", .0.get())]
    MissingStreamKey(DestinationId),
    /// The destination's stream profile was refused (ADR-0178).
    #[error("{0}")]
    InvalidProfile(ProfileError),
    /// No encoder of this computer can make what the stream profile asks
    /// for (ADR-0178).
    #[error("{0}")]
    EncoderRefused(EncoderProblem),
    /// The repository or the credential store failed.
    #[error("storage failed: {0}")]
    Storage(#[source] ApplicationError),
}

impl From<DestinationError> for ApplicationError {
    fn from(error: DestinationError) -> Self {
        match error {
            DestinationError::NotFound(id) => {
                Self::Domain(DomainError::NotFound(format!("destination {}", id.get())))
            }
            DestinationError::Storage(error) => error,
            other => Self::Domain(DomainError::InvariantViolated(other.to_string())),
        }
    }
}

/// Display name of a protocol.
fn protocol_name(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "RTMP",
        Protocol::Rtmps => "RTMPS",
        Protocol::Srt => "SRT",
        Protocol::Whip => "WHIP",
        Protocol::Plugin => "a plugin",
    }
}

/// The fields of a destination after they passed validation. `Debug`
/// shows only the origin of the server URL, which may hold a pasted key.
#[derive(Clone, PartialEq, Eq)]
pub struct CheckedDestination {
    /// Catalog entry of the platform.
    pub platform: PlatformId,
    /// Channel name, trimmed.
    pub channel: String,
    /// Transport protocol.
    pub protocol: Protocol,
    /// Server URL, trimmed; `None` when the platform's documented server
    /// for the protocol is used.
    pub ingest_url: Option<String>,
    /// Whether the destination goes live with the next stream.
    pub enabled: bool,
}

impl fmt::Debug for CheckedDestination {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CheckedDestination")
            .field("platform", &self.platform)
            .field("channel", &self.channel)
            .field("protocol", &self.protocol)
            .field("ingest_url", &self.ingest_url.as_deref().map(ServerOrigin))
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl CheckedDestination {
    fn into_destination(self, id: DestinationId) -> Destination {
        Destination {
            id,
            platform: self.platform,
            channel: self.channel,
            protocol: self.protocol,
            ingest_url: self.ingest_url,
            enabled: self.enabled,
        }
    }
}

/// Check `draft` against the catalog entry of its platform.
pub fn validate_draft(draft: &DestinationDraft) -> Result<CheckedDestination, DestinationError> {
    let info = platform::find(&draft.platform)
        .ok_or_else(|| DestinationError::UnknownPlatform(draft.platform.clone()))?;
    validate_draft_for(info, draft)
}

/// Check `draft` against `info`, which must be the catalog entry of
/// `draft.platform`.
///
/// The rules, in order:
///
/// - a platform that only accepts an OAuth sign-in is refused;
/// - the channel name is trimmed, and must be 1 to 100 characters without
///   control characters;
/// - a platform that documents endpoints accepts only their protocols; the
///   custom server and platforms that document none accept any network
///   protocol, and [`Protocol::Plugin`] goes with [`platform::PLUGIN`] alone;
/// - without a URL, the platform must document a fixed server for the
///   protocol; a URL must pass [`validate_ingest_url`].
pub fn validate_draft_for(
    info: &PlatformInfo,
    draft: &DestinationDraft,
) -> Result<CheckedDestination, DestinationError> {
    if info.auth == AuthMethod::OAuth {
        return Err(DestinationError::OAuthRequired);
    }
    let channel = validate_channel(&draft.channel).map_err(DestinationError::InvalidChannel)?;
    let unsupported =
        !info.is_custom() && !info.ingest.is_empty() && !info.supports(draft.protocol);
    if unsupported || (draft.protocol == Protocol::Plugin) != info.is_plugin() {
        return Err(DestinationError::UnsupportedProtocol {
            platform: info.platform_id(),
            protocol: draft.protocol,
        });
    }
    let ingest_url = match draft.ingest_url.as_deref().map(str::trim) {
        Some(url) if !url.is_empty() => {
            validate_ingest_url(url, draft.protocol).map_err(DestinationError::InvalidIngestUrl)?;
            Some(url.to_owned())
        }
        _ => {
            if info.default_url(draft.protocol).is_none() {
                return Err(DestinationError::IngestUrlRequired);
            }
            None
        }
    };
    Ok(CheckedDestination {
        platform: info.platform_id(),
        channel,
        protocol: draft.protocol,
        ingest_url,
        enabled: draft.enabled,
    })
}

/// Check a channel name and return it trimmed.
pub fn validate_channel(channel: &str) -> Result<String, ChannelProblem> {
    let channel = channel.trim();
    if channel.is_empty() {
        return Err(ChannelProblem::Empty);
    }
    if channel.chars().count() > MAX_CHANNEL_CHARS {
        return Err(ChannelProblem::TooLong);
    }
    if channel.chars().any(char::is_control) {
        return Err(ChannelProblem::ControlCharacter);
    }
    Ok(channel.to_owned())
}

/// Check a stream key and return it with surrounding whitespace removed.
///
/// The key must be 1 to [`MAX_STREAM_KEY_BYTES`] bytes, without whitespace
/// or control characters. Query-like keys (`abc?s_bl=1&x=2`) are accepted.
pub fn validate_stream_key(key: Secret) -> Result<Secret, KeyProblem> {
    let trimmed = key.expose().trim();
    if trimmed.is_empty() {
        return Err(KeyProblem::Empty);
    }
    if trimmed.len() > MAX_STREAM_KEY_BYTES {
        return Err(KeyProblem::TooLong);
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(KeyProblem::Whitespace);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(KeyProblem::ControlCharacter);
    }
    if trimmed.len() == key.expose().len() {
        Ok(key)
    } else {
        Ok(Secret::new(trimmed))
    }
}

/// Check an SRT passphrase and return it with surrounding whitespace
/// removed.
///
/// The passphrase must be [`MIN_SRT_PASSPHRASE_BYTES`] to
/// [`MAX_SRT_PASSPHRASE_BYTES`] bytes, the range libsrt accepts, without
/// control characters. Spaces between other characters are kept: libsrt
/// takes any string, and a passphrase is chosen on the receiving side.
pub fn validate_srt_passphrase(passphrase: Secret) -> Result<Secret, PassphraseProblem> {
    let trimmed = passphrase.expose().trim();
    if trimmed.is_empty() {
        return Err(PassphraseProblem::Empty);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(PassphraseProblem::ControlCharacter);
    }
    if trimmed.len() < MIN_SRT_PASSPHRASE_BYTES {
        return Err(PassphraseProblem::TooShort);
    }
    if trimmed.len() > MAX_SRT_PASSPHRASE_BYTES {
        return Err(PassphraseProblem::TooLong);
    }
    if trimmed.len() == passphrase.expose().len() {
        Ok(passphrase)
    } else {
        Ok(Secret::new(trimmed))
    }
}

/// Check a server URL for `protocol`.
///
/// The URL must be ASCII, at most [`MAX_INGEST_URL_BYTES`] bytes, without
/// whitespace or control characters, and start with the protocol's scheme
/// ([`Protocol::scheme`]); WHIP also accepts `http` to this computer
/// (`localhost`, `127.0.0.0/8`, `[::1]`). It needs a host, an optional port
/// from 1 to 65535, no `user:password@` part and no `#` fragment. An RTMP
/// or RTMPS URL needs a path, which names the application (ADR-0023). An
/// SRT URL must not carry `passphrase` or `streamid`: those are secrets and
/// belong in the credential store. The address of a plugin holds its
/// identifier and nothing else.
pub fn validate_ingest_url(url: &str, protocol: Protocol) -> Result<(), UrlProblem> {
    if protocol == Protocol::Plugin {
        return addressed_plugin(url)
            .map(|_| ())
            .ok_or(UrlProblem::NoPlugin);
    }
    if url.len() > MAX_INGEST_URL_BYTES {
        return Err(UrlProblem::TooLong);
    }
    if !url.is_ascii() {
        return Err(UrlProblem::NotAscii);
    }
    if url.chars().any(|c| c.is_ascii_whitespace()) {
        return Err(UrlProblem::Whitespace);
    }
    if url.chars().any(|c| c.is_ascii_control()) {
        return Err(UrlProblem::ControlCharacter);
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(UrlProblem::MissingScheme);
    };
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err(UrlProblem::MissingScheme);
    }
    if rest.contains('#') {
        return Err(UrlProblem::Fragment);
    }
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, path_and_query) = rest.split_at(authority_end);
    if authority.contains('@') {
        return Err(UrlProblem::UserInfo);
    }
    let host = parse_authority(authority)?;

    let scheme = scheme.to_ascii_lowercase();
    match protocol {
        Protocol::Whip if scheme == "http" => {
            if !is_loopback(host) {
                return Err(UrlProblem::InsecureWhip);
            }
        }
        _ if scheme == protocol.scheme() => {}
        _ => {
            return Err(UrlProblem::WrongScheme {
                expected: protocol.scheme(),
            })
        }
    }

    if matches!(protocol, Protocol::Rtmp | Protocol::Rtmps) {
        let path = path_and_query.split('?').next().unwrap_or_default();
        if path.trim_matches('/').is_empty() {
            return Err(UrlProblem::MissingPath);
        }
    }
    if protocol == Protocol::Srt {
        if let Some((_, query)) = path_and_query.split_once('?') {
            let carries_secret = query.split('&').any(|pair| {
                let name = pair.split_once('=').map_or(pair, |(name, _)| name);
                name.eq_ignore_ascii_case("passphrase") || name.eq_ignore_ascii_case("streamid")
            });
            if carries_secret {
                return Err(UrlProblem::SrtSecretInQuery);
            }
        }
    }
    Ok(())
}

/// Split `host[:port]` or `[v6]:port`, check both, and return the host
/// (brackets included for IPv6).
fn parse_authority(authority: &str) -> Result<&str, UrlProblem> {
    let (host, port) = if authority.starts_with('[') {
        let Some(close) = authority.find(']') else {
            return Err(UrlProblem::InvalidHost);
        };
        let (host, after) = authority.split_at(close + 1);
        let inner = &host[1..host.len() - 1];
        if inner.is_empty()
            || !inner
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err(UrlProblem::InvalidHost);
        }
        let port = match after.strip_prefix(':') {
            Some(port) => Some(port),
            None if after.is_empty() => None,
            None => return Err(UrlProblem::InvalidHost),
        };
        (host, port)
    } else {
        match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() {
        return Err(UrlProblem::MissingHost);
    }
    if !host.starts_with('[')
        && !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err(UrlProblem::InvalidHost);
    }
    if let Some(port) = port {
        let valid = !port.is_empty()
            && port.chars().all(|c| c.is_ascii_digit())
            && port.parse::<u32>().is_ok_and(|p| (1..=65_535).contains(&p));
        if !valid {
            return Err(UrlProblem::InvalidPort);
        }
    }
    Ok(host)
}

/// Whether `host` names this computer: `localhost`, an address in
/// `127.0.0.0/8`, or `[::1]`.
fn is_loopback(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host == "[::1]" {
        return true;
    }
    let octets: Vec<&str> = host.split('.').collect();
    octets.len() == 4
        && octets[0] == "127"
        && octets.iter().all(|octet| octet.parse::<u8>().is_ok())
}

fn credential(destination: DestinationId, kind: CredentialKind) -> CredentialKey {
    CredentialKey { destination, kind }
}

/// Every kind of secret a destination can own.
const SECRET_KINDS: [CredentialKind; 4] = CredentialKind::ALL;

/// Adds, edits, removes and resolves the user's streaming destinations.
pub struct DestinationService {
    repository: Arc<dyn DestinationRepository>,
    credentials: Arc<dyn CredentialStore>,
    /// Serialises every read-modify-write of the two ports, and every
    /// read that pairs a destination with its key.
    write: Mutex<()>,
    /// The video encoders of this computer, once the caller has probed
    /// them; stream profiles are checked against them (ADR-0178).
    encoders: Mutex<Option<Vec<BackendDescriptor>>>,
    /// Where the delay of each destination is kept, once the caller gave
    /// it ([`Self::keep_delays_in`]).
    delays: Mutex<Option<Arc<dyn PreferencesStore>>>,
}

impl fmt::Debug for DestinationService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DestinationService").finish_non_exhaustive()
    }
}

impl DestinationService {
    /// A service over `repository` and `credentials`. Pair a persistent
    /// repository with a persistent credential store, never with an
    /// in-memory one (ADR-0014).
    #[must_use]
    pub fn new(
        repository: Arc<dyn DestinationRepository>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Self {
        Self {
            repository,
            credentials,
            write: Mutex::new(()),
            encoders: Mutex::new(None),
            delays: Mutex::new(None),
        }
    }

    /// The delay of each destination is kept in `preferences`: a new
    /// destination never starts with what the user set for a removed one
    /// that had its identifier (ADR-0314).
    pub fn keep_delays_in(&self, preferences: Arc<dyn PreferencesStore>) {
        *self.delays.lock().unwrap_or_else(PoisonError::into_inner) = Some(preferences);
    }

    /// Drop the delay settings a removed destination left under `id`: its
    /// delay, and whether Competitive Protection covers it.
    fn forget_delay(&self, id: DestinationId) -> Result<(), DestinationError> {
        let delays = self
            .delays
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(preferences) = delays else {
            return Ok(());
        };
        let plan = preferences
            .delay_plan()
            .map_err(DestinationError::Storage)?;
        let Some(mut plan) = plan else {
            return Ok(());
        };
        if plan.forget(id) {
            preferences
                .save_delay_plan(&plan)
                .map_err(DestinationError::Storage)?;
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        // The guarded value is `()`: a panic while it was held broke no
        // invariant of the lock itself.
        self.write.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every destination, in the user's order.
    pub fn list(&self) -> Result<Vec<Destination>, DestinationError> {
        self.repository.list().map_err(DestinationError::Storage)
    }

    /// Save the list as it is, before a secret that belongs to none of its
    /// destinations is stored ([`DestinationRepository::keep`]).
    ///
    /// # Errors
    ///
    /// A storage failure.
    pub fn keep(&self) -> Result<(), DestinationError> {
        let _guard = self.lock();
        self.repository.keep().map_err(DestinationError::Storage)
    }

    fn find(&self, id: DestinationId) -> Result<Destination, DestinationError> {
        self.list()?
            .into_iter()
            .find(|destination| destination.id == id)
            .ok_or(DestinationError::NotFound(id))
    }

    /// Delete every secret `id` may own. Stops at the first failure.
    fn delete_secrets(&self, id: DestinationId) -> Result<(), DestinationError> {
        for kind in SECRET_KINDS {
            self.credentials
                .delete(credential(id, kind))
                .map_err(DestinationError::Storage)?;
        }
        Ok(())
    }

    /// Add a destination and, if given, its stream key.
    ///
    /// Secrets left under the new identifier by an earlier crash are
    /// deleted first, so the new destination never inherits one; when the
    /// credential store is unavailable the destination is therefore not
    /// added. The delay settings a removed destination left under it are
    /// dropped too ([`Self::keep_delays_in`]). The key is stored before the
    /// destination; if the destination then fails to save, the key is
    /// deleted again.
    pub fn add(
        &self,
        draft: &DestinationDraft,
        stream_key: Option<Secret>,
    ) -> Result<DestinationId, DestinationError> {
        self.add_with_srt_passphrase(draft, stream_key, None)
    }

    /// [`Self::add`], with the passphrase of an SRT destination.
    ///
    /// A passphrase is refused unless `draft` uses SRT. The secrets are
    /// stored before the destination, the stream key first; if one of them
    /// or the destination then fails to save, the secrets already stored
    /// are deleted again.
    pub fn add_with_srt_passphrase(
        &self,
        draft: &DestinationDraft,
        stream_key: Option<Secret>,
        srt_passphrase: Option<Secret>,
    ) -> Result<DestinationId, DestinationError> {
        let checked = validate_draft(draft)?;
        let stream_key = stream_key
            .map(validate_stream_key)
            .transpose()
            .map_err(DestinationError::InvalidStreamKey)?;
        let srt_passphrase = srt_passphrase
            .map(|passphrase| checked_srt_passphrase(checked.protocol, passphrase))
            .transpose()?;

        let _guard = self.lock();
        let id = next_id(&self.list()?)?;
        self.delete_secrets(id)?;
        self.forget_delay(id)?;
        let secrets = [
            (CredentialKind::StreamKey, stream_key.as_ref()),
            (CredentialKind::SrtPassphrase, srt_passphrase.as_ref()),
        ];
        let mut stored = Vec::with_capacity(secrets.len());
        for (kind, secret) in secrets {
            let Some(secret) = secret else { continue };
            if let Err(error) = self.credentials.store(credential(id, kind), secret) {
                self.forget(id, &stored);
                return Err(DestinationError::Storage(error));
            }
            stored.push(kind);
        }
        if let Err(error) = self.repository.upsert(checked.into_destination(id)) {
            self.forget(id, &stored);
            return Err(DestinationError::Storage(error));
        }
        Ok(id)
    }

    /// Delete the secrets of `kinds` that [`Self::add_with_srt_passphrase`]
    /// just stored under `id`, after the destination failed to save.
    fn forget(&self, id: DestinationId, kinds: &[CredentialKind]) {
        for &kind in kinds {
            if self.credentials.delete(credential(id, kind)).is_err() {
                warn!(
                    destination = id.get(),
                    secret = ?kind,
                    "a destination failed to save and one of its secrets could not be deleted"
                );
            }
        }
    }

    /// Replace destination `id` with `draft` and apply `stream_key`.
    ///
    /// The key change is applied first. If saving the destination then
    /// fails, the new key stays stored under the unchanged destination.
    pub fn update(
        &self,
        id: DestinationId,
        draft: &DestinationDraft,
        stream_key: StreamKeyChange,
    ) -> Result<(), DestinationError> {
        self.replace(id, draft, stream_key, SrtPassphraseChange::Keep, false)
    }

    /// [`Self::update`], with a change of the SRT passphrase.
    ///
    /// A new passphrase is refused unless `draft` uses SRT. When the
    /// destination stops using SRT, its stored passphrase is deleted even
    /// with [`SrtPassphraseChange::Keep`]. The stream key change is applied
    /// first, then the passphrase change, then the destination is saved; if
    /// a later step fails, the earlier changes stay.
    pub fn update_with_srt_passphrase(
        &self,
        id: DestinationId,
        draft: &DestinationDraft,
        stream_key: StreamKeyChange,
        srt_passphrase: SrtPassphraseChange,
    ) -> Result<(), DestinationError> {
        self.replace(id, draft, stream_key, srt_passphrase, false)
    }

    /// [`Self::update`], except that destination `id` stays enabled or
    /// disabled as it is stored when the edit is made: `draft.enabled` is
    /// not used. A switch flipped elsewhere while the user edited the other
    /// fields is kept, since the read and the write happen under the
    /// service lock.
    pub fn edit(
        &self,
        id: DestinationId,
        draft: &DestinationDraft,
        stream_key: StreamKeyChange,
    ) -> Result<(), DestinationError> {
        self.replace(id, draft, stream_key, SrtPassphraseChange::Keep, true)
    }

    /// [`Self::edit`], with a change of the SRT passphrase as
    /// [`Self::update_with_srt_passphrase`] applies it.
    pub fn edit_with_srt_passphrase(
        &self,
        id: DestinationId,
        draft: &DestinationDraft,
        stream_key: StreamKeyChange,
        srt_passphrase: SrtPassphraseChange,
    ) -> Result<(), DestinationError> {
        self.replace(id, draft, stream_key, srt_passphrase, true)
    }

    fn replace(
        &self,
        id: DestinationId,
        draft: &DestinationDraft,
        stream_key: StreamKeyChange,
        srt_passphrase: SrtPassphraseChange,
        keep_enabled: bool,
    ) -> Result<(), DestinationError> {
        let mut checked = validate_draft(draft)?;
        let stream_key = match stream_key {
            StreamKeyChange::Replace(key) => StreamKeyChange::Replace(
                validate_stream_key(key).map_err(DestinationError::InvalidStreamKey)?,
            ),
            other => other,
        };
        let srt_passphrase = match srt_passphrase {
            SrtPassphraseChange::Replace(passphrase) => {
                SrtPassphraseChange::Replace(checked_srt_passphrase(checked.protocol, passphrase)?)
            }
            other => other,
        };

        let _guard = self.lock();
        let current = self.find(id)?;
        if keep_enabled {
            checked.enabled = current.enabled;
        }
        // A destination that leaves SRT drops its passphrase. One that never
        // used SRT does not touch the store, so editing it works without one.
        let srt_passphrase = match srt_passphrase {
            SrtPassphraseChange::Keep
                if current.protocol == Protocol::Srt && checked.protocol != Protocol::Srt =>
            {
                SrtPassphraseChange::Remove
            }
            other => other,
        };
        let key = credential(id, CredentialKind::StreamKey);
        match &stream_key {
            StreamKeyChange::Keep => Ok(()),
            StreamKeyChange::Replace(secret) => self.credentials.store(key, secret),
            StreamKeyChange::Remove => self.credentials.delete(key),
        }
        .map_err(DestinationError::Storage)?;
        let passphrase = credential(id, CredentialKind::SrtPassphrase);
        match &srt_passphrase {
            SrtPassphraseChange::Keep => Ok(()),
            SrtPassphraseChange::Replace(secret) => self.credentials.store(passphrase, secret),
            SrtPassphraseChange::Remove => self.credentials.delete(passphrase),
        }
        .map_err(DestinationError::Storage)?;
        self.repository
            .upsert(checked.into_destination(id))
            .map_err(DestinationError::Storage)
    }

    /// Remove destination `id` and its secrets.
    ///
    /// The secrets are deleted first: if that fails, the destination stays
    /// and the error is returned, so no secret is left without its
    /// destination.
    pub fn remove(&self, id: DestinationId) -> Result<(), DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        self.delete_secrets(id)?;
        self.repository
            .remove(id)
            .map_err(DestinationError::Storage)
    }

    /// Turn destination `id` on or off for the next stream.
    pub fn set_enabled(&self, id: DestinationId, enabled: bool) -> Result<(), DestinationError> {
        let _guard = self.lock();
        let mut destination = self.find(id)?;
        if destination.enabled == enabled {
            return Ok(());
        }
        destination.enabled = enabled;
        self.repository
            .upsert(destination)
            .map_err(DestinationError::Storage)
    }

    /// Whether a stream key is stored for destination `id`. Reads the
    /// credential store, which may prompt the user on some systems.
    ///
    /// Like the resolving methods, it holds the service lock from the
    /// lookup to the key read: otherwise a concurrent `remove` and `add`
    /// could reuse `id` in between and pair one destination with another
    /// destination's key.
    pub fn has_stream_key(&self, id: DestinationId) -> Result<bool, DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        Ok(self
            .credentials
            .load(credential(id, CredentialKind::StreamKey))
            .map_err(DestinationError::Storage)?
            .is_some())
    }

    /// Whether an SRT passphrase is stored for destination `id`. Reads the
    /// credential store, which may prompt the user on some systems, under
    /// the service lock as [`Self::has_stream_key`] does.
    pub fn has_srt_passphrase(&self, id: DestinationId) -> Result<bool, DestinationError> {
        let _guard = self.lock();
        self.find(id)?;
        Ok(self
            .credentials
            .load(credential(id, CredentialKind::SrtPassphrase))
            .map_err(DestinationError::Storage)?
            .is_some())
    }

    /// Server URL, stream key and, for SRT, passphrase of destination `id`,
    /// for a stream that is starting. The stored destination is checked again first, so a hand
    /// edited settings file cannot slip an unchecked URL through.
    ///
    /// The service lock is held from the lookup to the key read, so the
    /// URL and the key always belong to the same destination even when
    /// another thread removes it and adds one that reuses its identifier.
    pub fn resolve_publish_target(
        &self,
        id: DestinationId,
    ) -> Result<PublishTarget, DestinationError> {
        let _guard = self.lock();
        let destination = self.find(id)?;
        self.resolve(&destination)
    }

    /// [`Self::resolve_publish_target`] for every enabled destination, in
    /// the user's order. One destination failing does not stop the others.
    /// The service lock is held for the whole call, for the same reason.
    pub fn resolve_enabled(&self) -> Result<Vec<ResolvedTarget>, DestinationError> {
        let _guard = self.lock();
        Ok(self
            .list()?
            .iter()
            .filter(|destination| destination.enabled)
            .map(|destination| (destination.id, self.resolve(destination)))
            .collect())
    }

    fn resolve(&self, destination: &Destination) -> Result<PublishTarget, DestinationError> {
        let info = platform::find(&destination.platform)
            .ok_or_else(|| DestinationError::UnknownPlatform(destination.platform.clone()))?;
        let checked = validate_draft_for(
            info,
            &DestinationDraft {
                platform: destination.platform.clone(),
                channel: destination.channel.clone(),
                protocol: destination.protocol,
                ingest_url: destination.ingest_url.clone(),
                enabled: destination.enabled,
            },
        )?;
        let server_url = match checked.ingest_url {
            Some(url) => url,
            None => info
                .default_url(destination.protocol)
                .ok_or(DestinationError::IngestUrlRequired)?
                .to_owned(),
        };
        // A plugin never gets one, not even one left there by hand.
        let stream_key = if info.is_plugin() {
            None
        } else {
            self.credentials
                .load(credential(destination.id, CredentialKind::StreamKey))
                .map_err(DestinationError::Storage)?
        };
        if stream_key.is_none() && !info.is_custom() && !info.is_plugin() {
            return Err(DestinationError::MissingStreamKey(destination.id));
        }
        // Only SRT reads the passphrase, so other protocols cost no extra
        // store read (each one can prompt on macOS and Linux).
        let srt_passphrase = if destination.protocol == Protocol::Srt {
            self.credentials
                .load(credential(destination.id, CredentialKind::SrtPassphrase))
                .map_err(DestinationError::Storage)?
        } else {
            None
        };
        Ok(PublishTarget {
            destination: destination.id,
            platform: checked.platform,
            protocol: destination.protocol,
            server_url,
            stream_key,
            srt_passphrase,
        })
    }
}

/// Check `passphrase` for a destination over `protocol`: only SRT takes one.
fn checked_srt_passphrase(
    protocol: Protocol,
    passphrase: Secret,
) -> Result<Secret, DestinationError> {
    if protocol != Protocol::Srt {
        return Err(DestinationError::SrtPassphraseNeedsSrt);
    }
    validate_srt_passphrase(passphrase).map_err(DestinationError::InvalidSrtPassphrase)
}

/// The identifier after the largest one in use, or 1.
fn next_id(destinations: &[Destination]) -> Result<DestinationId, DestinationError> {
    let next = match destinations.iter().map(|d| d.id.get()).max() {
        None => Some(1),
        Some(largest) => largest.checked_add(1),
    };
    next.map(DestinationId::from_raw).ok_or_else(|| {
        DestinationError::Storage(ApplicationError::Domain(DomainError::InvariantViolated(
            "destination identifiers are exhausted".into(),
        )))
    })
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::{
        IngestEndpoint, Orientation, PlatformCategory, UNBRANDED_RGB,
    };

    use super::*;
    use crate::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};

    const KEY: &str = "live_123456_secretvalue";

    struct Fixture {
        service: DestinationService,
        repository: Arc<InMemoryDestinationRepository>,
        credentials: Arc<InMemoryCredentialStore>,
    }

    fn fixture_with(destinations: Vec<Destination>) -> Fixture {
        let repository = Arc::new(InMemoryDestinationRepository::with(destinations));
        let credentials = Arc::new(InMemoryCredentialStore::default());
        Fixture {
            service: DestinationService::new(repository.clone(), credentials.clone()),
            repository,
            credentials,
        }
    }

    fn fixture() -> Fixture {
        fixture_with(Vec::new())
    }

    fn draft(platform: &str, protocol: Protocol, url: Option<&str>) -> DestinationDraft {
        DestinationDraft {
            platform: PlatformId::new(platform),
            channel: "nova_plays".into(),
            protocol,
            ingest_url: url.map(str::to_owned),
            enabled: true,
        }
    }

    fn twitch() -> DestinationDraft {
        draft("twitch", Protocol::Rtmps, None)
    }

    fn stored(id: u64, platform: &str, url: Option<&str>) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::new(platform),
            channel: "stored".into(),
            protocol: Protocol::Rtmps,
            ingest_url: url.map(str::to_owned),
            enabled: true,
        }
    }

    fn stream_key(id: DestinationId) -> CredentialKey {
        credential(id, CredentialKind::StreamKey)
    }

    fn token(id: DestinationId) -> CredentialKey {
        credential(id, CredentialKind::OAuthRefreshToken)
    }

    const SYNTHETIC: PlatformInfo = PlatformInfo {
        id: "synthetic",
        name: "Synthetic",
        brand_rgb: UNBRANDED_RGB,
        category: PlatformCategory::Video,
        auth: AuthMethod::StreamKey,
        ingest: &[IngestEndpoint {
            protocol: Protocol::Rtmp,
            url: "rtmp://ingest.example.com/live",
            region: "Default",
        }],
        limits: None,
        orientation: Orientation::Landscape,
        restrictions: "",
        rtmp_audio_tracks: 1,
        docs_url: "https://example.com/docs",
    };

    fn synthetic_draft(protocol: Protocol, url: Option<&str>) -> DestinationDraft {
        draft("synthetic", protocol, url)
    }

    // ----- add and list ---------------------------------------------------

    #[test]
    fn add_assigns_the_largest_id_plus_one_and_lists_in_order() {
        let f = fixture();
        let first = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        assert_eq!(first, DestinationId::from_raw(1));

        let f = fixture_with(vec![stored(7, "twitch", None), stored(3, "twitch", None)]);
        let id = f.service.add(&twitch(), None).unwrap();
        assert_eq!(id, DestinationId::from_raw(8));
        let ids: Vec<u64> = f
            .service
            .list()
            .unwrap()
            .iter()
            .map(|d| d.id.get())
            .collect();
        assert_eq!(ids, [7, 3, 8]);
    }

    #[test]
    fn add_trims_the_channel_and_the_key_and_keeps_the_key_out_of_the_destination() {
        let f = fixture();
        let mut input = twitch();
        input.channel = "  nova_plays  ".into();
        let id = f
            .service
            .add(&input, Some(Secret::new(format!("  {KEY}\n"))))
            .unwrap();
        let destination = &f.service.list().unwrap()[0];
        assert_eq!(destination.channel, "nova_plays");
        assert!(!format!("{destination:?}").contains(KEY));
        let key = f.credentials.load(stream_key(id)).unwrap().unwrap();
        assert_eq!(key.expose(), KEY);
    }

    #[test]
    fn a_new_destination_never_inherits_a_stale_secret() {
        let f = fixture();
        let stale = DestinationId::from_raw(1);
        f.credentials
            .store(stream_key(stale), &Secret::new("stale-key"))
            .unwrap();
        f.credentials
            .store(token(stale), &Secret::new("stale-token"))
            .unwrap();

        let id = f.service.add(&twitch(), None).unwrap();
        assert_eq!(id, stale);
        assert!(!f.service.has_stream_key(id).unwrap());
        assert!(f.credentials.load(token(id)).unwrap().is_none());
    }

    #[test]
    fn a_new_destination_never_inherits_the_delay_settings_of_a_removed_one() {
        use crate::in_memory::InMemoryPreferencesStore;
        use crate::ports::preferences::{DelayPlanPreferences, DestinationDelaySetting};

        let f = fixture();
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        f.service.keep_delays_in(preferences.clone());
        let kept = f.service.add(&twitch(), None).unwrap();
        assert_eq!(preferences.delay_plan().unwrap(), None, "nothing to drop");
        let removed = f.service.add(&twitch(), None).unwrap();
        // Both left out of Competitive Protection by the user.
        let mut plan = DelayPlanPreferences::DEFAULT;
        for id in [kept, removed] {
            assert!(plan.set(DestinationDelaySetting {
                protected: Some(false),
                ..DestinationDelaySetting::unset(id)
            }));
        }
        preferences.save_delay_plan(&plan).unwrap();
        f.service.remove(removed).unwrap();

        let added = f.service.add(&twitch(), None).unwrap();
        assert_eq!(added, removed, "the identifier is used again");
        let plan = preferences.delay_plan().unwrap().unwrap();
        assert_eq!(plan.protected(added), None, "covered, as its platform says");
        assert_eq!(plan.protected(kept), Some(false));
    }

    #[test]
    fn removing_the_largest_id_lets_the_next_add_reuse_it() {
        let f = fixture();
        let first = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        let second = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        f.service.remove(second).unwrap();
        let third = f.service.add(&twitch(), None).unwrap();
        assert_eq!(third, second);
        assert_ne!(third, first);
        assert!(!f.service.has_stream_key(third).unwrap());
    }

    // ----- validation -----------------------------------------------------

    fn rejected(f: &Fixture, input: &DestinationDraft, key: Option<&str>) -> DestinationError {
        let error = f
            .service
            .add(input, key.map(Secret::new))
            .expect_err("the draft must be rejected");
        assert!(f.repository.list().unwrap().is_empty(), "nothing is saved");
        error
    }

    #[test]
    fn channel_names_are_checked_without_echoing_them() {
        let f = fixture();
        for (channel, problem) in [
            ("   ", ChannelProblem::Empty),
            (&"c".repeat(101) as &str, ChannelProblem::TooLong),
            ("nova\u{7}plays", ChannelProblem::ControlCharacter),
        ] {
            let mut input = twitch();
            input.channel = channel.into();
            let error = rejected(&f, &input, None);
            assert!(
                matches!(error, DestinationError::InvalidChannel(p) if p == problem),
                "{error:?}"
            );
            if !channel.trim().is_empty() {
                assert!(!error.to_string().contains(channel.trim()));
            }
        }
        let mut input = twitch();
        input.channel = "é".repeat(100);
        assert!(f.service.add(&input, None).is_ok(), "100 characters fit");
    }

    #[test]
    fn unknown_platforms_are_refused_without_echoing_the_id() {
        let f = fixture();
        let error = rejected(
            &f,
            &draft("not-a-real-platform", Protocol::Rtmps, None),
            None,
        );
        assert!(matches!(error, DestinationError::UnknownPlatform(_)));
        assert!(!error.to_string().contains("not-a-real-platform"));
    }

    #[test]
    fn protocols_must_be_documented_by_the_platform() {
        let f = fixture();
        let error = rejected(&f, &draft("twitch", Protocol::Srt, Some("srt://h:1")), None);
        assert!(matches!(
            error,
            DestinationError::UnsupportedProtocol {
                protocol: Protocol::Srt,
                ..
            }
        ));
        assert_eq!(
            error.to_string(),
            "twitch does not document ingest over SRT"
        );

        // A platform with endpoints accepts only their protocols.
        assert!(validate_draft_for(&SYNTHETIC, &synthetic_draft(Protocol::Rtmp, None)).is_ok());
        assert!(matches!(
            validate_draft_for(
                &SYNTHETIC,
                &synthetic_draft(Protocol::Whip, Some("https://h/whip"))
            ),
            Err(DestinationError::UnsupportedProtocol { .. })
        ));
    }

    #[test]
    fn platforms_without_endpoints_and_custom_servers_accept_any_protocol_with_a_url() {
        let f = fixture();
        for platform in ["tiktok", "custom"] {
            let network = Protocol::ALL.into_iter();
            for protocol in network.filter(|protocol| *protocol != Protocol::Plugin) {
                let url = format!("{}://ingest.example.com:4000/app", protocol.scheme());
                assert!(
                    f.service
                        .add(
                            &draft(platform, protocol, Some(&url)),
                            Some(Secret::new(KEY))
                        )
                        .is_ok(),
                    "{platform} over {protocol:?}"
                );
                let error = rejected_without_saving(&f, &draft(platform, protocol, None));
                assert!(matches!(error, DestinationError::IngestUrlRequired));
            }
        }
    }

    fn rejected_without_saving(f: &Fixture, input: &DestinationDraft) -> DestinationError {
        let before = f.repository.list().unwrap().len();
        let error = f.service.add(input, None).unwrap_err();
        assert_eq!(f.repository.list().unwrap().len(), before);
        error
    }

    #[test]
    fn issued_servers_need_a_url_and_fixed_servers_do_not() {
        let f = fixture();
        let error = rejected(&f, &draft("youtube", Protocol::Rtmps, None), None);
        assert!(matches!(error, DestinationError::IngestUrlRequired));
        let error = rejected(&f, &draft("youtube", Protocol::Rtmps, Some("  ")), None);
        assert!(matches!(error, DestinationError::IngestUrlRequired));
        assert!(f
            .service
            .add(
                &draft(
                    "youtube",
                    Protocol::Rtmps,
                    Some("rtmps://a.rtmps.example:443/live2")
                ),
                None
            )
            .is_ok());
        assert!(f.service.add(&twitch(), None).is_ok());
    }

    #[test]
    fn oauth_only_platforms_are_refused() {
        let oauth_only = PlatformInfo {
            auth: AuthMethod::OAuth,
            ..SYNTHETIC
        };
        assert!(matches!(
            validate_draft_for(&oauth_only, &synthetic_draft(Protocol::Rtmp, None)),
            Err(DestinationError::OAuthRequired)
        ));
    }

    #[test]
    fn server_urls_are_checked_without_echoing_them() {
        use UrlProblem as U;
        let long = format!("rtmp://h/{}", "a".repeat(MAX_INGEST_URL_BYTES));
        let cases: &[(&str, Protocol, UrlProblem)] = &[
            (&long, Protocol::Rtmp, U::TooLong),
            ("rtmp://hôst/app", Protocol::Rtmp, U::NotAscii),
            ("rtmp://xq7node/my app", Protocol::Rtmp, U::Whitespace),
            (
                "rtmp://xq7node/app\u{1}",
                Protocol::Rtmp,
                U::ControlCharacter,
            ),
            ("host.example.com/app", Protocol::Rtmp, U::MissingScheme),
            ("://xq7node/app", Protocol::Rtmp, U::MissingScheme),
            (
                "rtmp://xq7node/app",
                Protocol::Rtmps,
                U::WrongScheme { expected: "rtmps" },
            ),
            (
                "rtmps://xq7node/app",
                Protocol::Srt,
                U::WrongScheme { expected: "srt" },
            ),
            (
                "rtmp://xq7node/whip",
                Protocol::Whip,
                U::WrongScheme { expected: "https" },
            ),
            (
                "http://whip.example.com/whip",
                Protocol::Whip,
                U::InsecureWhip,
            ),
            (
                "http://127.0.0.1.example.com/w",
                Protocol::Whip,
                U::InsecureWhip,
            ),
            ("rtmp:///app", Protocol::Rtmp, U::MissingHost),
            ("rtmp://:1935/app", Protocol::Rtmp, U::MissingHost),
            ("rtmp://xq7%node/app", Protocol::Rtmp, U::InvalidHost),
            ("rtmp://[::1/app", Protocol::Rtmp, U::InvalidHost),
            ("rtmp://[zz::1]/app", Protocol::Rtmp, U::InvalidHost),
            ("rtmp://[::1]x/app", Protocol::Rtmp, U::InvalidHost),
            ("rtmp://a:b:c/app", Protocol::Rtmp, U::InvalidPort),
            ("rtmp://xq7node:0/app", Protocol::Rtmp, U::InvalidPort),
            ("rtmp://xq7node:65536/app", Protocol::Rtmp, U::InvalidPort),
            ("rtmp://xq7node:/app", Protocol::Rtmp, U::InvalidPort),
            ("rtmp://xq7node:+80/app", Protocol::Rtmp, U::InvalidPort),
            ("rtmp://xq7node", Protocol::Rtmp, U::MissingPath),
            ("rtmp://xq7node/", Protocol::Rtmp, U::MissingPath),
            ("rtmp://xq7node//", Protocol::Rtmp, U::MissingPath),
            ("rtmps://xq7node?x=1", Protocol::Rtmps, U::MissingPath),
            ("rtmp://user:hunter2@host/app", Protocol::Rtmp, U::UserInfo),
            ("rtmp://xq7node/app#frag", Protocol::Rtmp, U::Fragment),
            (
                "srt://xq7node:9000?passphrase=hunter2hunter2",
                Protocol::Srt,
                U::SrtSecretInQuery,
            ),
            (
                "srt://xq7node:9000?latency=200&StreamID=hunter2",
                Protocol::Srt,
                U::SrtSecretInQuery,
            ),
        ];
        let f = fixture();
        for (url, protocol, problem) in cases {
            assert_eq!(
                validate_ingest_url(url, *protocol),
                Err(*problem),
                "{url} over {protocol:?}"
            );
            let error = rejected(&f, &draft("custom", *protocol, Some(url)), None);
            assert!(
                matches!(error, DestinationError::InvalidIngestUrl(p) if p == *problem),
                "{error:?}"
            );
            let message = error.to_string();
            assert!(!message.contains("hunter2"), "{message}");
            assert!(!message.contains("xq7"), "{message}");
        }
    }

    #[test]
    fn valid_server_urls_pass() {
        for (url, protocol) in [
            ("rtmp://live.restream.io/live", Protocol::Rtmp),
            ("RTMPS://Ingest.Example.com:443/app/", Protocol::Rtmps),
            ("rtmps://[2001:db8::1]:443/app", Protocol::Rtmps),
            ("srt://live.restream.io:2010", Protocol::Srt),
            ("srt://host:9000?latency=200&mode=caller", Protocol::Srt),
            ("https://global.whip.live-video.net", Protocol::Whip),
            ("https://[::1]:8443/whip", Protocol::Whip),
            ("http://[::1]:8080/whip", Protocol::Whip),
            ("http://localhost:8080/whip", Protocol::Whip),
            ("http://127.0.0.1:8080/whip?room=1", Protocol::Whip),
            ("rtmp://host/app/user@example", Protocol::Rtmp),
            ("rtmp://host//app/", Protocol::Rtmp),
        ] {
            assert_eq!(validate_ingest_url(url, protocol), Ok(()), "{url}");
        }
    }

    #[test]
    fn a_plugin_is_a_destination_of_its_own_and_gets_no_key() {
        let address = "plugin://org.example.relay";
        let f = fixture();
        let to_plugin = draft("plugin", Protocol::Plugin, Some(address));
        let id = f.service.add(&to_plugin, Some(Secret::new(KEY))).unwrap();
        let target = f.service.resolve_publish_target(id).unwrap();
        assert_eq!(target.protocol, Protocol::Plugin);
        assert_eq!(target.server_url, address);
        assert_eq!(target.stream_key, None);

        // Neither goes with anything else.
        for (platform, protocol, url) in [
            ("custom", Protocol::Plugin, address),
            ("tiktok", Protocol::Plugin, address),
            ("twitch", Protocol::Plugin, address),
            ("plugin", Protocol::Rtmp, "rtmp://host/app"),
        ] {
            assert!(
                matches!(
                    validate_draft(&draft(platform, protocol, Some(url))),
                    Err(DestinationError::UnsupportedProtocol { .. })
                ),
                "{platform} over {protocol:?}"
            );
        }
        assert!(matches!(
            validate_draft(&draft("plugin", Protocol::Plugin, None)),
            Err(DestinationError::IngestUrlRequired)
        ));
        for wrong in ["plugin://relay", "plugin://org.example.relay/key", "relay"] {
            assert!(matches!(
                validate_draft(&draft("plugin", Protocol::Plugin, Some(wrong))),
                Err(DestinationError::InvalidIngestUrl(UrlProblem::NoPlugin))
            ));
        }
    }

    #[test]
    fn stream_keys_are_checked_without_echoing_them() {
        let f = fixture();
        for (key, problem) in [
            ("   ", KeyProblem::Empty),
            (
                &"k".repeat(MAX_STREAM_KEY_BYTES + 1) as &str,
                KeyProblem::TooLong,
            ),
            ("live_1234 5678", KeyProblem::Whitespace),
            ("live_1234\u{7f}5678", KeyProblem::ControlCharacter),
        ] {
            let error = rejected(&f, &twitch(), Some(key));
            assert!(
                matches!(error, DestinationError::InvalidStreamKey(p) if p == problem),
                "{error:?}"
            );
            for text in [error.to_string(), format!("{error:?}")] {
                assert!(!text.contains("live_1234"), "{text}");
                assert!(!text.contains("kkkk"), "{text}");
            }
        }
        assert!(validate_stream_key(Secret::new("k".repeat(MAX_STREAM_KEY_BYTES))).is_ok());
        let facebook_style = "FB-123456789?s_bl=1&s_ps=1&a=Abc";
        assert_eq!(
            validate_stream_key(Secret::new(facebook_style))
                .unwrap()
                .expose(),
            facebook_style
        );
    }

    // ----- update, remove, enable -----------------------------------------

    #[test]
    fn update_keeps_replaces_or_removes_the_key() {
        let f = fixture();
        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();

        let mut renamed = twitch();
        renamed.channel = "renamed".into();
        f.service
            .update(id, &renamed, StreamKeyChange::Keep)
            .unwrap();
        assert_eq!(f.service.list().unwrap()[0].channel, "renamed");
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            KEY
        );

        f.service
            .update(
                id,
                &renamed,
                StreamKeyChange::Replace(Secret::new(" new-key ")),
            )
            .unwrap();
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            "new-key"
        );

        f.service
            .update(id, &renamed, StreamKeyChange::Remove)
            .unwrap();
        assert!(!f.service.has_stream_key(id).unwrap());

        let error = f
            .service
            .update(id, &renamed, StreamKeyChange::Replace(Secret::new("")))
            .unwrap_err();
        assert!(matches!(
            error,
            DestinationError::InvalidStreamKey(KeyProblem::Empty)
        ));
        assert!(matches!(
            f.service
                .update(DestinationId::from_raw(99), &renamed, StreamKeyChange::Keep),
            Err(DestinationError::NotFound(_))
        ));
    }

    #[test]
    fn edit_keeps_whether_the_destination_is_enabled_as_stored() {
        let f = fixture();
        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        // Switched off elsewhere while the form, which saw it on, was open.
        f.service.set_enabled(id, false).unwrap();

        let mut renamed = twitch();
        renamed.channel = "renamed".into();
        assert!(renamed.enabled);
        f.service.edit(id, &renamed, StreamKeyChange::Keep).unwrap();
        let saved = &f.service.list().unwrap()[0];
        assert_eq!(saved.channel, "renamed");
        assert!(!saved.enabled);
        assert!(f.service.has_stream_key(id).unwrap());

        // And the other way round.
        f.service.set_enabled(id, true).unwrap();
        renamed.enabled = false;
        f.service
            .edit(id, &renamed, StreamKeyChange::Replace(Secret::new("other")))
            .unwrap();
        assert!(f.service.list().unwrap()[0].enabled);
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            "other"
        );

        // A draft or a key that fails the checks changes nothing.
        let mut nameless = renamed.clone();
        nameless.channel = " ".into();
        assert!(matches!(
            f.service.edit(id, &nameless, StreamKeyChange::Remove),
            Err(DestinationError::InvalidChannel(_))
        ));
        assert!(f.service.has_stream_key(id).unwrap());
        assert!(matches!(
            f.service
                .edit(DestinationId::from_raw(99), &renamed, StreamKeyChange::Keep),
            Err(DestinationError::NotFound(_))
        ));
    }

    #[test]
    fn remove_deletes_both_secrets_then_the_destination() {
        let f = fixture();
        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        f.credentials
            .store(token(id), &Secret::new("refresh"))
            .unwrap();
        f.service.remove(id).unwrap();
        assert_eq!(f.service.list().unwrap(), Vec::<Destination>::new());
        assert!(f.credentials.load(stream_key(id)).unwrap().is_none());
        assert!(f.credentials.load(token(id)).unwrap().is_none());
        assert!(matches!(
            f.service.remove(id),
            Err(DestinationError::NotFound(_))
        ));
    }

    #[test]
    fn set_enabled_toggles_one_destination() {
        let f = fixture();
        let a = f.service.add(&twitch(), None).unwrap();
        let b = f.service.add(&twitch(), None).unwrap();
        f.service.set_enabled(a, false).unwrap();
        f.service.set_enabled(a, false).unwrap();
        let enabled: Vec<bool> = f
            .service
            .list()
            .unwrap()
            .iter()
            .map(|d| d.enabled)
            .collect();
        assert_eq!(enabled, [false, true]);
        assert!(f.service.set_enabled(b, true).is_ok());
        assert!(matches!(
            f.service.set_enabled(DestinationId::from_raw(42), true),
            Err(DestinationError::NotFound(_))
        ));
    }

    // ----- resolve ----------------------------------------------------------

    #[test]
    fn resolve_uses_the_catalog_server_or_the_user_url_and_loads_the_key() {
        let f = fixture();
        let catalog = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        let target = f.service.resolve_publish_target(catalog).unwrap();
        assert_eq!(
            target.server_url,
            "rtmps://ingest.global-contribute.live-video.net/app/"
        );
        assert_eq!(target.stream_key.as_ref().unwrap().expose(), KEY);
        assert_eq!(target.platform.as_str(), "twitch");
        assert_eq!(target.protocol, Protocol::Rtmps);

        let regional = f
            .service
            .add(
                &draft("twitch", Protocol::Rtmp, Some("rtmp://fra.example.net/app")),
                Some(Secret::new(KEY)),
            )
            .unwrap();
        let target = f.service.resolve_publish_target(regional).unwrap();
        assert_eq!(target.server_url, "rtmp://fra.example.net/app");

        let keyless = f.service.add(&twitch(), None).unwrap();
        assert!(matches!(
            f.service.resolve_publish_target(keyless),
            Err(DestinationError::MissingStreamKey(id)) if id == keyless
        ));

        let local = f
            .service
            .add(
                &draft("custom", Protocol::Whip, Some("http://localhost:8080/whip")),
                None,
            )
            .unwrap();
        let target = f.service.resolve_publish_target(local).unwrap();
        assert!(
            target.stream_key.is_none(),
            "a custom server may need no key"
        );

        assert!(matches!(
            f.service
                .resolve_publish_target(DestinationId::from_raw(99)),
            Err(DestinationError::NotFound(_))
        ));
    }

    #[test]
    fn resolve_checks_a_hand_edited_destination_again() {
        let f = fixture_with(vec![stored(
            1,
            "custom",
            Some("rtmps://user:hunter2@host/app"),
        )]);
        f.credentials
            .store(stream_key(DestinationId::from_raw(1)), &Secret::new(KEY))
            .unwrap();
        let error = f
            .service
            .resolve_publish_target(DestinationId::from_raw(1))
            .unwrap_err();
        assert!(matches!(
            error,
            DestinationError::InvalidIngestUrl(UrlProblem::UserInfo)
        ));

        let f = fixture_with(vec![stored(1, "gone-platform", None)]);
        assert!(matches!(
            f.service.resolve_publish_target(DestinationId::from_raw(1)),
            Err(DestinationError::UnknownPlatform(_))
        ));
    }

    #[test]
    fn resolve_enabled_isolates_a_broken_destination() {
        let f = fixture();
        let healthy = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        let keyless = f.service.add(&twitch(), None).unwrap();
        let disabled = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        f.service.set_enabled(disabled, false).unwrap();

        let resolved = f.service.resolve_enabled().unwrap();
        let ids: Vec<DestinationId> = resolved.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [healthy, keyless]);
        assert!(resolved[0].1.is_ok());
        assert!(matches!(
            resolved[1].1,
            Err(DestinationError::MissingStreamKey(_))
        ));
    }

    // ----- failures and ordering --------------------------------------------

    /// A repository whose writes always fail.
    #[derive(Debug, Default)]
    struct ReadOnlyRepository {
        inner: InMemoryDestinationRepository,
    }

    impl DestinationRepository for ReadOnlyRepository {
        fn list(&self) -> Result<Vec<Destination>, ApplicationError> {
            self.inner.list()
        }

        fn upsert(&self, _: Destination) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("disk full".into()))
        }

        fn remove(&self, _: DestinationId) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("disk full".into()))
        }
    }

    /// A credential store whose deletes always fail.
    #[derive(Debug, Default)]
    struct UndeletableCredentials {
        inner: InMemoryCredentialStore,
    }

    impl CredentialStore for UndeletableCredentials {
        fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
            self.inner.store(key, secret)
        }

        fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
            self.inner.load(key)
        }

        fn delete(&self, _: CredentialKey) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter("credential store locked".into()))
        }
    }

    #[test]
    fn a_failed_save_deletes_the_key_it_just_stored() {
        let credentials = Arc::new(InMemoryCredentialStore::default());
        let service =
            DestinationService::new(Arc::new(ReadOnlyRepository::default()), credentials.clone());
        let error = service.add(&twitch(), Some(Secret::new(KEY))).unwrap_err();
        assert!(matches!(error, DestinationError::Storage(_)));
        assert!(credentials
            .load(stream_key(DestinationId::from_raw(1)))
            .unwrap()
            .is_none());
    }

    #[test]
    fn a_failed_secret_deletion_keeps_the_destination() {
        let repository = Arc::new(InMemoryDestinationRepository::with(vec![stored(
            4, "twitch", None,
        )]));
        let credentials = Arc::new(UndeletableCredentials::default());
        let id = DestinationId::from_raw(4);
        credentials
            .store(stream_key(id), &Secret::new(KEY))
            .unwrap();
        let service = DestinationService::new(repository.clone(), credentials.clone());

        assert!(matches!(
            service.remove(id),
            Err(DestinationError::Storage(_))
        ));
        assert_eq!(repository.list().unwrap().len(), 1);
        assert!(credentials.load(stream_key(id)).unwrap().is_some());
        // The purge of stale secrets fails too, so nothing is added.
        assert!(matches!(
            service.add(&twitch(), None),
            Err(DestinationError::Storage(_))
        ));
        assert_eq!(repository.list().unwrap().len(), 1);
    }

    // ----- SRT passphrases --------------------------------------------------

    const PASSPHRASE: &str = "srt-pass-0123456789";

    fn restream_srt() -> DestinationDraft {
        draft("restream", Protocol::Srt, None)
    }

    fn passphrase(id: DestinationId) -> CredentialKey {
        credential(id, CredentialKind::SrtPassphrase)
    }

    /// A credential store that refuses to store an SRT passphrase.
    #[derive(Debug, Default)]
    struct PassphraseRefusingCredentials {
        inner: InMemoryCredentialStore,
    }

    impl CredentialStore for PassphraseRefusingCredentials {
        fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
            if key.kind == CredentialKind::SrtPassphrase {
                return Err(ApplicationError::Adapter("credential store locked".into()));
            }
            self.inner.store(key, secret)
        }

        fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
            self.inner.load(key)
        }

        fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
            self.inner.delete(key)
        }
    }

    /// A credential store that fails every call, as one that is missing.
    #[derive(Debug, Default)]
    struct MissingCredentials;

    impl CredentialStore for MissingCredentials {
        fn store(&self, _: CredentialKey, _: &Secret) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter(
                "credential store unavailable".into(),
            ))
        }

        fn load(&self, _: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
            Err(ApplicationError::Adapter(
                "credential store unavailable".into(),
            ))
        }

        fn delete(&self, _: CredentialKey) -> Result<(), ApplicationError> {
            Err(ApplicationError::Adapter(
                "credential store unavailable".into(),
            ))
        }
    }

    #[test]
    fn srt_passphrases_are_checked_without_echoing_them() {
        let check = |value: &str| validate_srt_passphrase(Secret::new(value));
        assert_eq!(check("  \n").unwrap_err(), PassphraseProblem::Empty);
        assert_eq!(check("tooshort9").unwrap_err(), PassphraseProblem::TooShort);
        assert_eq!(
            check(&"p".repeat(MAX_SRT_PASSPHRASE_BYTES + 1)).unwrap_err(),
            PassphraseProblem::TooLong
        );
        assert_eq!(
            check("abcdefghij\u{7}klm").unwrap_err(),
            PassphraseProblem::ControlCharacter
        );
        // Bytes are counted, not characters: five two-byte letters are 10.
        assert!(check(&"é".repeat(5)).is_ok());
        assert!(check(&"p".repeat(MIN_SRT_PASSPHRASE_BYTES)).is_ok());
        assert!(check(&"p".repeat(MAX_SRT_PASSPHRASE_BYTES)).is_ok());
        assert_eq!(
            check(&format!("  {PASSPHRASE}\r\n")).unwrap().expose(),
            PASSPHRASE
        );
        assert_eq!(
            check("words with spaces").unwrap().expose(),
            "words with spaces"
        );

        let f = fixture();
        for (value, problem) in [
            ("tooshort9", PassphraseProblem::TooShort),
            ("abcdefghij\u{7}klm", PassphraseProblem::ControlCharacter),
        ] {
            let error = f
                .service
                .add_with_srt_passphrase(
                    &restream_srt(),
                    Some(Secret::new(KEY)),
                    Some(Secret::new(value)),
                )
                .unwrap_err();
            assert!(
                matches!(error, DestinationError::InvalidSrtPassphrase(p) if p == problem),
                "{error:?}"
            );
            assert!(!error.to_string().contains(value), "{error}");
        }
        assert_eq!(f.service.list().unwrap(), Vec::<Destination>::new());
        assert!(f
            .credentials
            .load(stream_key(DestinationId::from_raw(1)))
            .unwrap()
            .is_none());
    }

    #[test]
    fn only_srt_destinations_take_a_passphrase() {
        let f = fixture();
        let error = f
            .service
            .add_with_srt_passphrase(
                &twitch(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap_err();
        assert!(matches!(error, DestinationError::SrtPassphraseNeedsSrt));
        assert_eq!(f.service.list().unwrap(), Vec::<Destination>::new());
        let first = DestinationId::from_raw(1);
        assert!(f.credentials.load(stream_key(first)).unwrap().is_none());
        assert!(f.credentials.load(passphrase(first)).unwrap().is_none());

        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        let error = f
            .service
            .update_with_srt_passphrase(
                id,
                &twitch(),
                StreamKeyChange::Keep,
                SrtPassphraseChange::Replace(Secret::new(PASSPHRASE)),
            )
            .unwrap_err();
        assert!(matches!(error, DestinationError::SrtPassphraseNeedsSrt));
        assert!(!f.service.has_srt_passphrase(id).unwrap());
        assert_eq!(
            error.to_string(),
            "only an SRT destination takes a passphrase"
        );
    }

    #[test]
    fn the_passphrase_is_stored_apart_and_resolved_with_the_key() {
        let f = fixture();
        let id = f
            .service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(format!(" {PASSPHRASE}\n"))),
            )
            .unwrap();
        let destination = &f.service.list().unwrap()[0];
        assert!(!format!("{destination:?}").contains(PASSPHRASE));
        assert_eq!(
            f.credentials
                .load(passphrase(id))
                .unwrap()
                .unwrap()
                .expose(),
            PASSPHRASE,
            "stored trimmed"
        );
        assert!(f.service.has_srt_passphrase(id).unwrap());
        assert!(f.service.has_stream_key(id).unwrap());

        let target = f.service.resolve_publish_target(id).unwrap();
        assert_eq!(target.protocol, Protocol::Srt);
        assert_eq!(target.server_url, "srt://live.restream.io:2010");
        assert_eq!(target.stream_key.as_ref().unwrap().expose(), KEY);
        assert_eq!(target.srt_passphrase.as_ref().unwrap().expose(), PASSPHRASE);

        // A passphrase is optional: an SRT ingest may run unencrypted.
        let plain = f
            .service
            .add(&restream_srt(), Some(Secret::new(KEY)))
            .unwrap();
        assert!(!f.service.has_srt_passphrase(plain).unwrap());
        let target = f.service.resolve_publish_target(plain).unwrap();
        assert!(target.srt_passphrase.is_none());

        let resolved = f.service.resolve_enabled().unwrap();
        assert_eq!(resolved.len(), 2);
        let with = resolved[0].1.as_ref().unwrap();
        assert_eq!(with.srt_passphrase.as_ref().unwrap().expose(), PASSPHRASE);
    }

    #[test]
    fn other_protocols_never_read_or_carry_a_passphrase() {
        let f = fixture();
        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        // A passphrase left under this identifier, for example by a hand
        // edited settings file that changed the protocol.
        f.credentials
            .store(passphrase(id), &Secret::new(PASSPHRASE))
            .unwrap();
        let target = f.service.resolve_publish_target(id).unwrap();
        assert!(target.srt_passphrase.is_none());
        f.service.remove(id).unwrap();
        assert!(f.credentials.load(passphrase(id)).unwrap().is_none());
    }

    #[test]
    fn update_keeps_replaces_or_removes_the_passphrase() {
        let f = fixture();
        let id = f
            .service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap();
        let load = || f.credentials.load(passphrase(id)).unwrap();

        f.service
            .update(id, &restream_srt(), StreamKeyChange::Keep)
            .unwrap();
        assert_eq!(load().unwrap().expose(), PASSPHRASE);

        f.service
            .update_with_srt_passphrase(
                id,
                &restream_srt(),
                StreamKeyChange::Keep,
                SrtPassphraseChange::Replace(Secret::new("another-passphrase")),
            )
            .unwrap();
        assert_eq!(load().unwrap().expose(), "another-passphrase");
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            KEY
        );

        let mut disabled = restream_srt();
        disabled.enabled = false;
        f.service
            .edit_with_srt_passphrase(
                id,
                &disabled,
                StreamKeyChange::Keep,
                SrtPassphraseChange::Remove,
            )
            .unwrap();
        assert!(load().is_none());
        assert!(f.service.list().unwrap()[0].enabled, "edit keeps enabled");

        f.service
            .edit_with_srt_passphrase(
                id,
                &restream_srt(),
                StreamKeyChange::Keep,
                SrtPassphraseChange::Replace(Secret::new(PASSPHRASE)),
            )
            .unwrap();
        assert_eq!(load().unwrap().expose(), PASSPHRASE);

        // Leaving SRT drops the passphrase, even when asked to keep it.
        let rtmp = draft("restream", Protocol::Rtmp, None);
        f.service.update(id, &rtmp, StreamKeyChange::Keep).unwrap();
        assert!(load().is_none());
        assert_eq!(f.service.list().unwrap()[0].protocol, Protocol::Rtmp);
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            KEY
        );

        // A rejected passphrase changes nothing, the key included.
        let error = f
            .service
            .update_with_srt_passphrase(
                id,
                &restream_srt(),
                StreamKeyChange::Replace(Secret::new("new-key-0001")),
                SrtPassphraseChange::Replace(Secret::new("short")),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            DestinationError::InvalidSrtPassphrase(PassphraseProblem::TooShort)
        ));
        assert_eq!(f.service.list().unwrap()[0].protocol, Protocol::Rtmp);
        assert_eq!(
            f.credentials
                .load(stream_key(id))
                .unwrap()
                .unwrap()
                .expose(),
            KEY
        );
    }

    #[test]
    fn destinations_that_never_used_srt_are_edited_without_a_store() {
        let repository = Arc::new(InMemoryDestinationRepository::with(vec![stored(
            2, "twitch", None,
        )]));
        let service = DestinationService::new(repository.clone(), Arc::new(MissingCredentials));
        let id = DestinationId::from_raw(2);
        let mut renamed = twitch();
        renamed.channel = "renamed".into();
        service.update(id, &renamed, StreamKeyChange::Keep).unwrap();
        service.edit(id, &renamed, StreamKeyChange::Keep).unwrap();
        assert_eq!(repository.list().unwrap()[0].channel, "renamed");
    }

    #[test]
    fn a_new_destination_never_inherits_a_stale_passphrase() {
        let f = fixture();
        let stale = DestinationId::from_raw(1);
        f.credentials
            .store(passphrase(stale), &Secret::new("stale-passphrase"))
            .unwrap();
        let id = f
            .service
            .add(&restream_srt(), Some(Secret::new(KEY)))
            .unwrap();
        assert_eq!(id, stale);
        assert!(!f.service.has_srt_passphrase(id).unwrap());
        assert!(f
            .service
            .resolve_publish_target(id)
            .unwrap()
            .srt_passphrase
            .is_none());
    }

    #[test]
    fn remove_deletes_the_passphrase_with_the_other_secrets() {
        let f = fixture();
        let id = f
            .service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap();
        f.service.remove(id).unwrap();
        assert_eq!(f.service.list().unwrap(), Vec::<Destination>::new());
        for kind in CredentialKind::ALL {
            assert!(f.credentials.load(credential(id, kind)).unwrap().is_none());
        }
    }

    #[test]
    fn a_failed_save_deletes_the_key_and_the_passphrase_it_just_stored() {
        let credentials = Arc::new(InMemoryCredentialStore::default());
        let service =
            DestinationService::new(Arc::new(ReadOnlyRepository::default()), credentials.clone());
        let error = service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap_err();
        assert!(matches!(error, DestinationError::Storage(_)));
        let id = DestinationId::from_raw(1);
        assert!(credentials.load(stream_key(id)).unwrap().is_none());
        assert!(credentials.load(passphrase(id)).unwrap().is_none());
    }

    #[test]
    fn a_passphrase_that_fails_to_store_takes_the_key_back() {
        let repository = Arc::new(InMemoryDestinationRepository::default());
        let credentials = Arc::new(PassphraseRefusingCredentials::default());
        let service = DestinationService::new(repository.clone(), credentials.clone());
        let error = service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap_err();
        assert!(matches!(error, DestinationError::Storage(_)));
        assert_eq!(repository.list().unwrap(), Vec::<Destination>::new());
        assert!(credentials
            .load(stream_key(DestinationId::from_raw(1)))
            .unwrap()
            .is_none());
    }

    #[test]
    fn passphrases_never_print() {
        let f = fixture();
        let id = f
            .service
            .add_with_srt_passphrase(
                &restream_srt(),
                Some(Secret::new(KEY)),
                Some(Secret::new(PASSPHRASE)),
            )
            .unwrap();
        let target = f.service.resolve_publish_target(id).unwrap();
        let change = SrtPassphraseChange::Replace(Secret::new(PASSPHRASE));
        let rejected = f
            .service
            .add_with_srt_passphrase(&twitch(), None, Some(Secret::new(PASSPHRASE)))
            .unwrap_err();
        for text in [
            format!("{target:?}"),
            format!("{change:?}"),
            format!("{rejected:?}"),
            rejected.to_string(),
            format!("{:?}", f.service.list().unwrap()),
        ] {
            assert!(!text.contains(PASSPHRASE), "{text}");
            assert!(!text.contains(KEY), "{text}");
        }
        assert!(format!("{target:?}").contains("srt_passphrase: Some(Secret(<redacted>))"));
        for problem in [
            PassphraseProblem::Empty,
            PassphraseProblem::TooShort,
            PassphraseProblem::TooLong,
            PassphraseProblem::ControlCharacter,
        ] {
            let error = DestinationError::InvalidSrtPassphrase(problem);
            assert!(error.to_string().starts_with("invalid SRT passphrase: "));
            assert!(matches!(
                ApplicationError::from(error),
                ApplicationError::Domain(DomainError::InvariantViolated(_))
            ));
        }
    }

    // ----- redaction and mapping --------------------------------------------

    #[test]
    fn debug_output_never_contains_a_secret() {
        let f = fixture();
        let id = f.service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        let target = f.service.resolve_publish_target(id).unwrap();
        let change = StreamKeyChange::Replace(Secret::new(KEY));
        for text in [
            format!("{target:?}"),
            format!("{change:?}"),
            format!("{:?}", f.service),
            format!(
                "{:?}",
                DestinationError::Storage(ApplicationError::Adapter("x".into()))
            ),
        ] {
            assert!(!text.contains(KEY), "{text}");
        }
        assert!(format!("{target:?}")
            .contains("rtmps://ingest.global-contribute.live-video.net/<redacted>"));
    }

    #[test]
    fn publish_target_debug_hides_a_key_pasted_into_the_url() {
        let f = fixture();
        for (url, origin) in [
            (
                "rtmp://relay.example.com:1935/app/pasted_key_123",
                "rtmp://relay.example.com:1935/<redacted>",
            ),
            (
                "srt://relay.example.com:9000?latency=pasted_key_123",
                "srt://relay.example.com:9000/<redacted>",
            ),
            ("srt://relay.example.com", "srt://relay.example.com"),
        ] {
            let protocol = if url.starts_with("srt") {
                Protocol::Srt
            } else {
                Protocol::Rtmp
            };
            let id = f
                .service
                .add(&draft("custom", protocol, Some(url)), None)
                .unwrap();
            let target = f.service.resolve_publish_target(id).unwrap();
            assert_eq!(target.server_url, url, "the adapter gets the whole URL");
            let text = format!("{target:?}");
            assert!(!text.contains("pasted_key_123"), "{text}");
            assert!(text.contains(origin), "{text}");
        }
    }

    #[test]
    fn a_draft_and_a_checked_destination_print_no_key_pasted_into_the_url() {
        // A draft is printed before anything refused its password.
        for (url, origin) in [
            (
                "rtmp://relay.example.com/app/pasted_key_123",
                "rtmp://relay.example.com/<redacted>",
            ),
            (
                "rtmp://me:pasted_key_123@relay.example.com",
                "rtmp://<redacted>",
            ),
        ] {
            let text = format!("{:?}", draft("custom", Protocol::Rtmp, Some(url)));
            assert!(!text.contains("pasted_key_123"), "{text}");
            assert!(text.contains(origin), "{text}");
        }
        let checked = CheckedDestination {
            platform: PlatformId::new("custom"),
            channel: "mine".into(),
            protocol: Protocol::Rtmp,
            ingest_url: Some("rtmp://relay.example.com/app/pasted_key_123".into()),
            enabled: true,
        };
        let text = format!("{checked:?}");
        assert!(!text.contains("pasted_key_123"), "{text}");
        assert!(
            text.contains("rtmp://relay.example.com/<redacted>"),
            "{text}"
        );
    }

    #[test]
    fn errors_map_onto_application_errors() {
        let id = DestinationId::from_raw(3);
        assert!(matches!(
            ApplicationError::from(DestinationError::NotFound(id)),
            ApplicationError::Domain(DomainError::NotFound(_))
        ));
        assert!(matches!(
            ApplicationError::from(DestinationError::Storage(ApplicationError::Cancelled)),
            ApplicationError::Cancelled
        ));
        assert!(matches!(
            ApplicationError::from(DestinationError::IngestUrlRequired),
            ApplicationError::Domain(DomainError::InvariantViolated(_))
        ));
        assert_eq!(
            DestinationError::NotFound(id).to_string(),
            "destination 3 does not exist"
        );
    }

    #[test]
    fn concurrent_adds_get_distinct_ids_and_keep_their_keys() {
        let f = fixture();
        let service = Arc::new(f.service);
        let handles: Vec<_> = (0..8)
            .map(|thread| {
                let service = Arc::clone(&service);
                std::thread::spawn(move || {
                    (0..10)
                        .map(|i| {
                            let id = service
                                .add(&twitch(), Some(Secret::new(format!("key-{thread}-{i}"))))
                                .unwrap();
                            (id, format!("key-{thread}-{i}"))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let added: Vec<(DestinationId, String)> = handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap())
            .collect();
        let mut ids: Vec<u64> = added.iter().map(|(id, _)| id.get()).collect();
        ids.sort_unstable();
        assert_eq!(ids, (1..=80).collect::<Vec<u64>>());
        for (id, key) in &added {
            assert_eq!(
                f.credentials
                    .load(stream_key(*id))
                    .unwrap()
                    .unwrap()
                    .expose(),
                key
            );
        }
        assert_eq!(f.repository.list().unwrap().len(), 80);
    }

    /// A credential store that counts the key reads made while the
    /// service lock was free.
    #[derive(Debug, Default)]
    struct LockProbe {
        inner: InMemoryCredentialStore,
        service: std::sync::OnceLock<std::sync::Weak<DestinationService>>,
        unlocked_reads: std::sync::atomic::AtomicUsize,
    }

    impl CredentialStore for LockProbe {
        fn store(&self, key: CredentialKey, secret: &Secret) -> Result<(), ApplicationError> {
            self.inner.store(key, secret)
        }

        fn load(&self, key: CredentialKey) -> Result<Option<Secret>, ApplicationError> {
            let service = self.service.get().and_then(std::sync::Weak::upgrade);
            if service.is_some_and(|service| service.write.try_lock().is_ok()) {
                self.unlocked_reads
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            self.inner.load(key)
        }

        fn delete(&self, key: CredentialKey) -> Result<(), ApplicationError> {
            self.inner.delete(key)
        }
    }

    #[test]
    fn keys_are_read_under_the_service_lock() {
        let probe = Arc::new(LockProbe::default());
        let service = Arc::new(DestinationService::new(
            Arc::new(InMemoryDestinationRepository::default()),
            probe.clone(),
        ));
        probe.service.set(Arc::downgrade(&service)).unwrap();

        let id = service.add(&twitch(), Some(Secret::new(KEY))).unwrap();
        assert!(service.has_stream_key(id).unwrap());
        assert!(service.resolve_publish_target(id).is_ok());
        assert_eq!(service.resolve_enabled().unwrap().len(), 1);
        assert_eq!(
            probe
                .unlocked_reads
                .load(std::sync::atomic::Ordering::SeqCst),
            0,
            "a key was read while another thread could remove its destination"
        );
    }

    #[test]
    fn identifiers_never_overflow() {
        let full = vec![stored(u64::MAX, "twitch", None)];
        assert!(matches!(next_id(&full), Err(DestinationError::Storage(_))));
    }
}
