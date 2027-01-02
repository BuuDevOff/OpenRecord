//! The destination form without its widgets: which protocols and servers
//! a platform offers, what the key field asks for, and validation.
//!
//! The stream key never enters this module's state. [`FormModel`] holds
//! everything but the key; [`FormModel::validate`] borrows the key as a
//! `&str` for the duration of the call, and no error message quotes it.
//!
//! Sources for the address rules:
//! - WHIP requires HTTPS and sends the bearer token in the
//!   `Authorization` header: <https://www.rfc-editor.org/rfc/rfc9725.html>.
//! - SRT addresses are `srt://host:port?options`, the port being mandatory
//!   for a caller:
//!   <https://github.com/Haivision/srt/blob/master/docs/apps/srt-live-transmit.md>.

use std::fmt;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::services::destinations::{
    validate_srt_passphrase, DestinationDraft, PassphraseProblem, MAX_SRT_PASSPHRASE_BYTES,
    MIN_SRT_PASSPHRASE_BYTES,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{AuthMethod, IngestEndpoint, PlatformId, PlatformInfo};
use openrecord_domain::stream::profile::DestinationProfile;
use openrecord_domain::stream::{Destination, Protocol, ServerOrigin};

use super::plugin_choice::{self, PluginChoice};
use super::stream_metadata::MetadataChoices;
use super::stream_profile::StreamChoices;
use crate::locale::{say, say_with, Key, Sentence};

/// Longest channel name, in characters.
pub(in crate::views::settings) const CHANNEL_MAX_CHARS: usize = 100;
/// Longest server address, in bytes.
pub(in crate::views::settings) const URL_MAX_LEN: usize = 2048;
/// Longest key, in bytes. The key field accepts twice as much, so a longer
/// paste is reported here rather than cut down to fit.
pub(in crate::views::settings) const KEY_MAX_LEN: usize = 1024;

/// The message shown when a server address carries what looks like a
/// secret: the address is stored and shown in clear.
const SECRET_IN_URL: Key = Key::DestSecretInUrl;

/// An SRT address that carries a passphrase or a stream ID: each has a
/// field of its own (TASK.md 9.3d).
const SRT_SECRET_IN_URL: Key = Key::DestSrtSecretInUrl;

/// Every network protocol, in the order the custom server offers them.
pub(in crate::views::settings) const ALL_PROTOCOLS: [Protocol; 4] = [
    Protocol::Rtmp,
    Protocol::Rtmps,
    Protocol::Srt,
    Protocol::Whip,
];

/// User-facing name of `protocol`.
pub(in crate::views::settings) fn protocol_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "RTMP",
        Protocol::Rtmps => "RTMPS",
        Protocol::Srt => "SRT",
        Protocol::Whip => "WHIP",
        Protocol::Plugin => say(Key::DestPluginName),
    }
}

/// The URL scheme of `protocol`'s server addresses. WHIP runs over HTTPS.
pub(in crate::views::settings) fn scheme(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "rtmp",
        Protocol::Rtmps => "rtmps",
        Protocol::Srt => "srt",
        Protocol::Whip => "https",
        Protocol::Plugin => "plugin",
    }
}

/// The protocol whose addresses use the lower-case `scheme`.
fn protocol_for_scheme(scheme: &str) -> Option<Protocol> {
    ALL_PROTOCOLS
        .into_iter()
        .find(|protocol| self::scheme(*protocol) == scheme)
}

/// What the key field of `protocol` is called.
pub(in crate::views::settings) fn key_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp | Protocol::Rtmps => say(Key::DestKeyStream),
        Protocol::Srt => say(Key::DestKeyStreamId),
        // RFC 9725 section 4.4: a bearer token.
        Protocol::Whip => say(Key::DestKeyToken),
        // A plugin gets no key: the field is not shown.
        Protocol::Plugin => "",
    }
}

/// An example server address for `protocol`, for messages.
fn example_url(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rtmp => "rtmp://ingest.example.com/live",
        Protocol::Rtmps => "rtmps://ingest.example.com/live",
        Protocol::Srt => "srt://ingest.example.com:9000",
        Protocol::Whip => "https://ingest.example.com/whip",
        Protocol::Plugin => "plugin://org.example.relay",
    }
}

/// The protocols `platform` documents, in order, each once; every
/// protocol when it documents none (the custom server).
pub(in crate::views::settings) fn protocol_options(platform: &PlatformInfo) -> Vec<Protocol> {
    if platform.ingest.is_empty() {
        return ALL_PROTOCOLS.to_vec();
    }
    let mut protocols = Vec::new();
    for endpoint in platform.ingest {
        if !protocols.contains(&endpoint.protocol) {
            protocols.push(endpoint.protocol);
        }
    }
    protocols
}

/// The documented endpoints of `platform` for `protocol`, with their index
/// in `platform.ingest`.
fn endpoints_for(
    platform: &PlatformInfo,
    protocol: Protocol,
) -> impl Iterator<Item = (usize, &'static IngestEndpoint)> {
    platform
        .ingest
        .iter()
        .enumerate()
        .filter(move |(_, endpoint)| endpoint.protocol == protocol)
}

/// The endpoint a destination with no address of its own uses: the first
/// one documented for `protocol` (see `Destination::ingest_url`). `None`
/// when there is none, or when the platform gives every account its own
/// server (an empty address).
pub(in crate::views::settings) fn automatic_endpoint(
    platform: &PlatformInfo,
    protocol: Protocol,
) -> Option<&'static IngestEndpoint> {
    endpoints_for(platform, protocol)
        .next()
        .map(|(_, endpoint)| endpoint)
        .filter(|endpoint| !endpoint.url.is_empty())
}

/// Which server a destination uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum EndpointChoice {
    /// The first documented endpoint for the protocol, stored as no
    /// address so it follows the catalog.
    Automatic,
    /// Another documented endpoint: an index in `PlatformInfo::ingest`.
    Listed(usize),
    /// An address the user types.
    Custom,
}

/// The server choices for `protocol`, in the order the form lists them:
/// automatic, the other documented endpoints, then an address of the
/// user's own, which is always offered.
pub(in crate::views::settings) fn endpoint_options(
    platform: &PlatformInfo,
    protocol: Protocol,
) -> Vec<EndpointChoice> {
    let automatic = automatic_endpoint(platform, protocol).is_some();
    let mut options = Vec::new();
    if automatic {
        options.push(EndpointChoice::Automatic);
    }
    for (position, (index, endpoint)) in endpoints_for(platform, protocol).enumerate() {
        if (automatic && position == 0) || endpoint.url.is_empty() {
            continue;
        }
        options.push(EndpointChoice::Listed(index));
    }
    options.push(EndpointChoice::Custom);
    options
}

/// The endpoint of `choice`, if it names a documented one.
pub(in crate::views::settings) fn endpoint_of(
    platform: &PlatformInfo,
    protocol: Protocol,
    choice: EndpointChoice,
) -> Option<&'static IngestEndpoint> {
    match choice {
        EndpointChoice::Automatic => automatic_endpoint(platform, protocol),
        EndpointChoice::Listed(index) => platform.ingest.get(index),
        EndpointChoice::Custom => None,
    }
}

/// The server choice and the text of the address field that show the
/// stored `ingest_url`.
pub(in crate::views::settings) fn choice_for(
    platform: &PlatformInfo,
    protocol: Protocol,
    ingest_url: Option<&str>,
) -> (EndpointChoice, String) {
    let options = endpoint_options(platform, protocol);
    match ingest_url {
        None if options.contains(&EndpointChoice::Automatic) => {
            (EndpointChoice::Automatic, String::new())
        }
        None => (EndpointChoice::Custom, String::new()),
        Some(url) => options
            .into_iter()
            .find(|choice| {
                matches!(choice, EndpointChoice::Listed(_))
                    && endpoint_of(platform, protocol, *choice).map(|e| e.url) == Some(url)
            })
            .map_or_else(
                || (EndpointChoice::Custom, url.to_owned()),
                |choice| (choice, String::new()),
            ),
    }
}

/// The address stored for `choice`: none for the automatic endpoint (see
/// `Destination::ingest_url`), the documented address, or the trimmed
/// text the user typed.
pub(in crate::views::settings) fn ingest_url(
    platform: &PlatformInfo,
    choice: EndpointChoice,
    typed: &str,
) -> Option<String> {
    match choice {
        EndpointChoice::Automatic => None,
        EndpointChoice::Listed(index) => platform.ingest.get(index).map(|e| e.url.to_owned()),
        EndpointChoice::Custom => Some(typed.trim().to_owned()),
    }
}

/// What the key field asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum KeyNeed {
    /// A key must be entered.
    Required,
    /// A key may be entered; empty keeps the saved one, if any.
    Optional,
    /// The platform only offers sign-in, or is a plugin: there is no key
    /// field.
    NotUsed,
}

/// Whether the form adds a destination or edits one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views::settings) enum FormMode {
    /// A new destination.
    Add,
    /// The destination with this identifier.
    Edit(DestinationId),
}

/// The validation message of each field, if any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::views::settings) struct FieldErrors {
    /// The channel name.
    pub channel: Option<String>,
    /// The server address.
    pub url: Option<String>,
    /// The key.
    pub key: Option<String>,
    /// The SRT passphrase.
    pub passphrase: Option<String>,
}

impl FieldErrors {
    /// Whether no field has an error.
    pub fn is_empty(&self) -> bool {
        self.channel.is_none()
            && self.url.is_none()
            && self.key.is_none()
            && self.passphrase.is_none()
    }
}

/// What a valid form saves. The key is not part of it: the caller moves
/// it out of its field only once validation passed. `Debug` shows only the
/// origin of the server address, which may hold a pasted key.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::views::settings) struct Valid {
    /// The channel name, trimmed.
    pub channel: String,
    /// The protocol.
    pub protocol: Protocol,
    /// The server address, or `None` for the automatic endpoint.
    pub ingest_url: Option<String>,
    /// Whether the key field holds a key to save.
    pub key_given: bool,
    /// Whether the passphrase field holds an SRT passphrase to save.
    pub passphrase_given: bool,
    /// Whether the saved SRT passphrase is to be deleted: asked for, and
    /// no new one typed.
    pub passphrase_removed: bool,
}

impl fmt::Debug for Valid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Valid")
            .field("channel", &self.channel)
            .field("protocol", &self.protocol)
            .field("ingest_url", &self.ingest_url.as_deref().map(ServerOrigin))
            .field("key_given", &self.key_given)
            .field("passphrase_given", &self.passphrase_given)
            .field("passphrase_removed", &self.passphrase_removed)
            .finish()
    }
}

impl Valid {
    /// What the destination service saves for these fields on the
    /// platform `platform`. The draft is enabled, as a new destination
    /// starts; an edit keeps the switch as it is stored instead.
    pub fn into_draft(self, platform: PlatformId) -> DestinationDraft {
        DestinationDraft {
            platform,
            channel: self.channel,
            protocol: self.protocol,
            ingest_url: self.ingest_url,
            enabled: true,
        }
    }
}

/// The state of the destination form, everything but its text fields.
/// Holds no key.
#[derive(Debug, Clone)]
pub(in crate::views::settings) struct FormModel {
    /// Adding or editing.
    pub mode: FormMode,
    /// The platform of the destination. When editing a destination whose
    /// platform left the catalog, `platform` is a stand-in and this keeps
    /// the stored identifier.
    pub platform_id: PlatformId,
    /// The catalog entry of the platform.
    pub platform: PlatformInfo,
    /// The protocol chosen.
    pub protocol: Protocol,
    /// The server chosen.
    pub endpoint: EndpointChoice,
    /// Whether the user tried to save. From then on every edit validates
    /// again, so fixed errors clear as the user types.
    pub attempted: bool,
    /// The messages of the last validation.
    pub errors: FieldErrors,
    /// Why the last save failed, if it did.
    pub save_error: Option<Sentence>,
    /// When editing: whether a key is saved for the destination.
    pub key_saved: bool,
    /// Whether a failed save cleared the key the user had entered, which
    /// must then be entered again.
    pub key_cleared: bool,
    /// The SRT passphrase field.
    pub passphrase: PassphraseState,
    /// The SRT latency saved with the address, as its field starts
    /// (ADR-0312).
    pub latency: String,
    /// The Stream section (ADR-0178).
    pub stream: StreamChoices,
    /// The Title section (ADR-0190).
    pub metadata: MetadataChoices,
    /// The plugins to choose from, once read, for a destination that is
    /// one (ADR-0452).
    pub plugins: Option<Vec<PluginChoice>>,
}

/// What the form knows of the SRT passphrase.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::views::settings) struct PassphraseState {
    /// When editing: whether a passphrase is saved for the destination.
    pub saved: bool,
    /// Whether a failed save cleared the passphrase the user had entered,
    /// which must then be entered again.
    pub cleared: bool,
    /// When editing: whether the user asked to delete the saved
    /// passphrase. A passphrase typed in the field replaces it instead.
    pub remove: bool,
}

impl FormModel {
    /// A form adding a destination on `platform`, with its first protocol
    /// and server.
    pub fn add(platform: &PlatformInfo) -> Self {
        let protocol = protocol_options(platform)[0];
        Self {
            mode: FormMode::Add,
            platform_id: platform.platform_id(),
            platform: *platform,
            protocol,
            endpoint: endpoint_options(platform, protocol)[0],
            attempted: false,
            errors: FieldErrors::default(),
            save_error: None,
            key_saved: false,
            key_cleared: false,
            passphrase: PassphraseState::default(),
            latency: String::new(),
            stream: StreamChoices::new(DestinationProfile::default()),
            metadata: MetadataChoices::default(),
            plugins: None,
        }
    }

    /// A form editing `destination`, whose platform is `platform`, and the
    /// text the address field starts with.
    pub fn edit(
        destination: &Destination,
        platform: &PlatformInfo,
        key_saved: bool,
    ) -> (Self, String) {
        let (endpoint, url) = choice_for(
            platform,
            destination.protocol,
            destination.ingest_url.as_deref(),
        );
        let model = Self {
            mode: FormMode::Edit(destination.id),
            platform_id: destination.platform.clone(),
            platform: *platform,
            protocol: destination.protocol,
            endpoint,
            attempted: false,
            errors: FieldErrors::default(),
            save_error: None,
            key_saved,
            key_cleared: false,
            passphrase: PassphraseState::default(),
            latency: String::new(),
            stream: StreamChoices::new(DestinationProfile::default()),
            metadata: MetadataChoices::default(),
            plugins: None,
        };
        (model, url)
    }

    /// The protocols to choose from. When editing, the stored protocol is
    /// offered even if the platform no longer documents it.
    pub fn protocol_options(&self) -> Vec<Protocol> {
        let mut options = protocol_options(&self.platform);
        if !options.contains(&self.protocol) {
            options.push(self.protocol);
        }
        options
    }

    /// Switch to `protocol`, back on its first server. Returns whether
    /// anything changed.
    pub fn set_protocol(&mut self, protocol: Protocol) -> bool {
        if self.protocol == protocol {
            return false;
        }
        self.protocol = protocol;
        self.endpoint = self.endpoint_options()[0];
        true
    }

    /// The servers to choose from for the current protocol.
    pub fn endpoint_options(&self) -> Vec<EndpointChoice> {
        endpoint_options(&self.platform, self.protocol)
    }

    /// Whether the address field is shown and required.
    pub fn url_required(&self) -> bool {
        self.endpoint == EndpointChoice::Custom
    }

    /// What the key field asks for.
    pub fn key_need(&self) -> KeyNeed {
        if self.platform.auth == AuthMethod::OAuth || self.platform.is_plugin() {
            KeyNeed::NotUsed
        } else if self.key_cleared {
            KeyNeed::Required
        } else if self.platform_id == PlatformId::custom() {
            // A server of the user's own may take no key.
            KeyNeed::Optional
        } else if matches!(self.mode, FormMode::Edit(_)) && self.key_saved {
            KeyNeed::Optional
        } else {
            KeyNeed::Required
        }
    }

    /// Whether the SRT passphrase field is shown: for SRT only.
    pub fn passphrase_shown(&self) -> bool {
        self.protocol == Protocol::Srt
    }

    /// Whether the saved passphrase can be removed here: an edit of an
    /// SRT destination that has one.
    pub fn passphrase_removable(&self) -> bool {
        self.editing().is_some() && self.passphrase.saved && self.passphrase_shown()
    }

    /// The identifier of the destination being edited.
    pub fn editing(&self) -> Option<DestinationId> {
        match self.mode {
            FormMode::Add => None,
            FormMode::Edit(id) => Some(id),
        }
    }

    /// Check the fields: `channel` and `url` as typed, `key` borrowed from
    /// its field, against the `existing` destinations. Records the errors
    /// and returns what to save when there are none.
    #[cfg(test)]
    pub fn validate(
        &mut self,
        channel: &str,
        url: &str,
        key: &str,
        existing: &[Destination],
    ) -> Result<Valid, FieldErrors> {
        self.validate_with_passphrase(channel, url, key, "", existing)
    }

    /// [`Self::validate`], with the SRT passphrase borrowed from its
    /// field; it is checked only while the field is shown.
    pub fn validate_with_passphrase(
        &mut self,
        channel: &str,
        url: &str,
        key: &str,
        passphrase: &str,
        existing: &[Destination],
    ) -> Result<Valid, FieldErrors> {
        let shown = self.passphrase_shown();
        let errors = FieldErrors {
            channel: channel_error(
                channel,
                &self.platform_id,
                self.platform.name,
                existing,
                self.editing(),
            ),
            url: if self.platform.is_plugin() {
                plugin_choice::error(url, existing, self.editing())
            } else if self.url_required() {
                url_error(url, self.protocol)
            } else {
                None
            },
            key: if self.key_cleared && key.is_empty() {
                Some(say(Key::DestKeyCleared).to_owned())
            } else {
                key_error(key, self.key_need(), self.protocol)
            },
            passphrase: if !shown || (self.passphrase.remove && passphrase.is_empty()) {
                None
            } else if self.passphrase.cleared && passphrase.is_empty() {
                Some(say(Key::DestPassphraseCleared).to_owned())
            } else {
                passphrase_error(passphrase)
            },
        };
        self.errors = errors.clone();
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(Valid {
            channel: channel.trim().to_owned(),
            protocol: self.protocol,
            ingest_url: ingest_url(&self.platform, self.endpoint, url),
            key_given: self.key_need() != KeyNeed::NotUsed && !key.is_empty(),
            passphrase_given: shown && !passphrase.is_empty(),
            passphrase_removed: self.passphrase_removable()
                && self.passphrase.remove
                && passphrase.is_empty(),
        })
    }
}

/// Whether `ch` is a bidirectional formatting character (the
/// Bidi_Control property), which can make text read differently from
/// what it holds.
fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// What is wrong with the channel name, if anything. `editing` is the
/// destination being edited, which may keep its own name.
pub(in crate::views::settings) fn channel_error(
    channel: &str,
    platform_id: &PlatformId,
    platform_name: &str,
    existing: &[Destination],
    editing: Option<DestinationId>,
) -> Option<String> {
    let channel = channel.trim();
    if channel.is_empty() {
        return Some(say(Key::DestChannelEmpty).to_owned());
    }
    if channel.chars().count() > CHANNEL_MAX_CHARS {
        return Some(say_with(
            Key::DestChannelTooLong,
            &[("max", &CHANNEL_MAX_CHARS.to_string())],
        ));
    }
    if channel
        .chars()
        .any(|ch| ch.is_control() || is_bidi_control(ch))
    {
        return Some(say(Key::DestControlCharacters).to_owned());
    }
    let lower = channel.to_lowercase();
    let taken = existing.iter().any(|destination| {
        Some(destination.id) != editing
            && destination.platform == *platform_id
            && destination.channel.trim().to_lowercase() == lower
    });
    taken.then(|| say_with(Key::DestTaken, &[("platform", platform_name)]))
}

/// What is wrong with the server address `url` for `protocol`, if
/// anything.
pub(in crate::views::settings) fn url_error(url: &str, protocol: Protocol) -> Option<String> {
    let url = url.trim();
    let expected = scheme(protocol);
    if url.is_empty() {
        return Some(say_with(
            Key::DestUrlEmpty,
            &[("example", example_url(protocol))],
        ));
    }
    if url.len() > URL_MAX_LEN {
        return Some(say_with(
            Key::DestTooLong,
            &[("max", &URL_MAX_LEN.to_string())],
        ));
    }
    if url.chars().any(char::is_whitespace) {
        return Some(say(Key::DestSpaces).to_owned());
    }
    if !url.chars().all(|ch| ch.is_ascii_graphic()) {
        return Some(say(Key::DestAscii).to_owned());
    }
    let Some((written, rest)) = url.split_once("://") else {
        return Some(say_with(Key::DestScheme, &[("scheme", expected)]));
    };
    let written = written.to_ascii_lowercase();
    if written != expected {
        return Some(scheme_message(&written, protocol));
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains('@') {
        return Some(say(SECRET_IN_URL).to_owned());
    }
    if let Some(message) = authority_error(authority, protocol) {
        return Some(message);
    }
    if query_has_secret(tail) {
        let key = if protocol == Protocol::Srt {
            SRT_SECRET_IN_URL
        } else {
            SECRET_IN_URL
        };
        return Some(say(key).to_owned());
    }
    let path = tail.split(['?', '#']).next().unwrap_or_default();
    if matches!(protocol, Protocol::Rtmp | Protocol::Rtmps) && path.trim_matches('/').is_empty() {
        return Some(say_with(
            Key::DestPathMissing,
            &[("example", example_url(protocol))],
        ));
    }
    None
}

/// Why an address starting with `written://` does not suit `protocol`.
fn scheme_message(written: &str, protocol: Protocol) -> String {
    let expected = scheme(protocol);
    if protocol == Protocol::Whip && written == "http" {
        // RFC 9725 section 4.1: "HTTPS SHALL be used".
        return say(Key::DestWhipHttps).to_owned();
    }
    match protocol_for_scheme(written) {
        Some(other) => say_with(
            Key::DestSchemeOther,
            &[
                ("written", written),
                ("protocol", protocol_label(other)),
                ("scheme", expected),
            ],
        ),
        None => say_with(
            Key::DestSchemeWrong,
            &[("protocol", protocol_label(protocol)), ("scheme", expected)],
        ),
    }
}

/// What is wrong with the `host[:port]` part of an address, if anything.
fn authority_error(authority: &str, protocol: Protocol) -> Option<String> {
    let port = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((inside, after)) = bracketed.split_once(']') else {
            return Some(say(Key::DestIpv6Open).to_owned());
        };
        let is_ipv6 = |ch: char| ch.is_ascii_hexdigit() || ch == ':' || ch == '.';
        if inside.is_empty() || !inside.chars().all(is_ipv6) {
            return Some(say(Key::DestIpv6).to_owned());
        }
        match after.strip_prefix(':') {
            Some(port) => Some(port),
            None if after.is_empty() => None,
            None => return Some(say(Key::DestPort).to_owned()),
        }
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if host.is_empty() {
            return Some(say_with(
                Key::DestHostMissing,
                &[("scheme", scheme(protocol))],
            ));
        }
        let is_host = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_');
        if !host.chars().all(is_host) {
            return Some(say(Key::DestHost).to_owned());
        }
        port
    };
    match port {
        Some(port) if !is_valid_port(port) => Some(say(Key::DestPort).to_owned()),
        None if protocol == Protocol::Srt => Some(say_with(
            Key::DestSrtPort,
            &[("example", example_url(Protocol::Srt))],
        )),
        _ => None,
    }
}

/// Whether `port` is a decimal port number from 1 to 65535.
fn is_valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.chars().all(|ch| ch.is_ascii_digit())
        && port
            .parse::<u32>()
            .is_ok_and(|port| (1..=65_535).contains(&port))
}

/// Whether the path, query and fragment `tail` of an address passes an
/// SRT passphrase or stream ID, secrets that belong in the key field.
fn query_has_secret(tail: &str) -> bool {
    let Some((_, query)) = tail.split_once('?') else {
        return false;
    };
    let query = query.split('#').next().unwrap_or_default();
    query.split('&').any(|parameter| {
        let name = parameter.split('=').next().unwrap_or_default();
        name.eq_ignore_ascii_case("passphrase") || name.eq_ignore_ascii_case("streamid")
    })
}

/// What is wrong with an SRT passphrase, if anything; empty is fine (no
/// passphrase, or the saved one kept). The service's own check, so the
/// form refuses what a save would. The message never quotes it.
pub(in crate::views::settings) fn passphrase_error(passphrase: &str) -> Option<String> {
    if passphrase.is_empty() {
        return None;
    }
    let problem = validate_srt_passphrase(Secret::new(passphrase)).err()?;
    Some(match problem {
        PassphraseProblem::Empty => say(Key::DestPassphraseEmpty).to_owned(),
        PassphraseProblem::TooShort | PassphraseProblem::TooLong => say_with(
            Key::DestPassphraseLength,
            &[
                ("min", &MIN_SRT_PASSPHRASE_BYTES.to_string()),
                ("max", &MAX_SRT_PASSPHRASE_BYTES.to_string()),
            ],
        ),
        PassphraseProblem::ControlCharacter => say(Key::DestControlCharacters).to_owned(),
    })
}

/// What is wrong with the key, if anything. The message never quotes it.
pub(in crate::views::settings) fn key_error(
    key: &str,
    need: KeyNeed,
    protocol: Protocol,
) -> Option<String> {
    if need == KeyNeed::NotUsed {
        return None;
    }
    if key.is_empty() {
        let message = match protocol {
            Protocol::Rtmp | Protocol::Rtmps => say(Key::DestKeyMissing),
            Protocol::Srt => say(Key::DestStreamIdMissing),
            Protocol::Whip => say(Key::DestTokenMissing),
            Protocol::Plugin => return None,
        };
        return (need == KeyNeed::Required).then(|| message.to_owned());
    }
    if key.len() > KEY_MAX_LEN {
        return Some(say_with(
            Key::DestTooLong,
            &[("max", &KEY_MAX_LEN.to_string())],
        ));
    }
    if key.chars().any(char::is_whitespace) {
        return Some(
            match protocol {
                Protocol::Rtmp | Protocol::Rtmps => say(Key::DestKeySpaces),
                Protocol::Srt => say(Key::DestStreamIdSpaces),
                Protocol::Whip => say(Key::DestTokenSpaces),
                Protocol::Plugin => return None,
            }
            .to_owned(),
        );
    }
    if key.chars().any(|ch| ch.is_control() || is_bidi_control(ch)) {
        return Some(say(Key::DestControlCharacters).to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use openrecord_domain::platform::CUSTOM;

    use super::*;
    use crate::views::settings::destinations::catalog::UNKNOWN_PLATFORM;
    use crate::views::settings::test_catalog::entry;

    /// A key only a leak would print.
    const MARKER: &str = "live_9f3k_MARKER";

    fn destination(id: u64, platform: &str, channel: &str) -> Destination {
        Destination {
            id: DestinationId::from_raw(id),
            platform: PlatformId::new(platform),
            channel: channel.to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: None,
            enabled: true,
        }
    }

    // ----- Channel -----

    #[test]
    fn a_channel_is_required_and_trimmed() {
        let mut form = FormModel::add(entry("test-01"));
        let errors = form.validate("   ", "", "key", &[]).unwrap_err();
        assert_eq!(errors.channel.as_deref(), Some("Enter a channel name."));
        let valid = form.validate("  nova_plays  ", "", "key", &[]).unwrap();
        assert_eq!(valid.channel, "nova_plays");
    }

    #[test]
    fn a_channel_has_at_most_a_hundred_characters() {
        let id = PlatformId::new("test-01");
        let hundred = "é".repeat(100);
        assert_eq!(channel_error(&hundred, &id, "P", &[], None), None);
        let longer = "é".repeat(101);
        assert_eq!(
            channel_error(&longer, &id, "P", &[], None).as_deref(),
            Some("Use at most 100 characters.")
        );
    }

    #[test]
    fn a_channel_has_no_control_or_bidi_characters_but_keeps_emoji() {
        let id = PlatformId::new("test-01");
        for bad in ["a\u{0007}b", "evil\u{202E}gpj", "x\u{2066}y", "tab\tbed"] {
            assert_eq!(
                channel_error(bad, &id, "P", &[], None).as_deref(),
                Some("Remove control characters."),
                "{bad:?}"
            );
        }
        // The zero-width joiner of an emoji sequence stays.
        assert_eq!(
            channel_error("team 👨\u{200D}👩\u{200D}👧", &id, "P", &[], None),
            None
        );
    }

    #[test]
    fn a_channel_is_unique_per_platform_ignoring_case() {
        let existing = [
            destination(1, "test-01", "Nova_Plays"),
            destination(2, "test-02", "other"),
        ];
        let id = PlatformId::new("test-01");
        assert_eq!(
            channel_error(" nova_plays ", &id, "Test Platform 01", &existing, None).as_deref(),
            Some("Already set up for Test Platform 01.")
        );
        // Another platform may use the same name.
        assert_eq!(
            channel_error("other", &id, "Test Platform 01", &existing, None),
            None
        );
        // A destination keeps its own name when edited.
        assert_eq!(
            channel_error(
                "nova_plays",
                &id,
                "Test Platform 01",
                &existing,
                Some(DestinationId::from_raw(1))
            ),
            None
        );
    }

    // ----- Server address -----

    #[test]
    fn each_protocol_accepts_its_own_scheme() {
        let good = [
            (Protocol::Rtmp, "rtmp://live.example.com/app"),
            (Protocol::Rtmp, "RTMP://Live.Example.com:1935/app"),
            (Protocol::Rtmps, "rtmps://live.example.com:443/app"),
            (Protocol::Srt, "srt://srt.example.com:9000"),
            (Protocol::Srt, "srt://[2001:db8::1]:9000?latency=200"),
            (Protocol::Whip, "https://whip.example.com/endpoint"),
            (Protocol::Rtmp, "rtmp://192.0.2.10/live"),
        ];
        for (protocol, url) in good {
            assert_eq!(url_error(url, protocol), None, "{url}");
        }
    }

    #[test]
    fn a_scheme_of_another_protocol_names_both_ways_out() {
        assert_eq!(
            url_error("rtmps://live.example.com/app", Protocol::Rtmp).as_deref(),
            Some("Starts with rtmps://. Choose RTMPS or use rtmp://.")
        );
        assert_eq!(
            url_error("rtmp://live.example.com/app", Protocol::Rtmps).as_deref(),
            Some("Starts with rtmp://. Choose RTMP or use rtmps://.")
        );
        assert_eq!(
            url_error("rtmp://live.example.com/app", Protocol::Srt).as_deref(),
            Some("Starts with rtmp://. Choose RTMP or use srt://.")
        );
        assert_eq!(
            url_error("srt://srt.example.com:9000", Protocol::Rtmps).as_deref(),
            Some("Starts with srt://. Choose SRT or use rtmps://.")
        );
        assert_eq!(
            url_error("https://whip.example.com/x", Protocol::Rtmp).as_deref(),
            Some("Starts with https://. Choose WHIP or use rtmp://.")
        );
        assert_eq!(
            url_error("srt://srt.example.com:9000", Protocol::Whip).as_deref(),
            Some("Starts with srt://. Choose SRT or use https://.")
        );
    }

    #[test]
    fn whip_requires_https() {
        assert_eq!(
            url_error("http://whip.example.com/endpoint", Protocol::Whip).as_deref(),
            Some("WHIP needs https://.")
        );
    }

    #[test]
    fn unknown_or_missing_schemes_say_what_to_start_with() {
        assert_eq!(
            url_error("ftp://live.example.com", Protocol::Rtmps).as_deref(),
            Some("RTMPS addresses start with rtmps://.")
        );
        assert_eq!(
            url_error("http://live.example.com/app", Protocol::Rtmp).as_deref(),
            Some("RTMP addresses start with rtmp://.")
        );
        assert_eq!(
            url_error("live.example.com/app", Protocol::Rtmp).as_deref(),
            Some("Start the address with rtmp://.")
        );
    }

    #[test]
    fn an_address_is_required_when_typed_in() {
        assert_eq!(
            url_error("  ", Protocol::Srt).as_deref(),
            Some("Enter a server address, like srt://ingest.example.com:9000.")
        );
    }

    #[test]
    fn hosts_and_ports_are_checked() {
        assert_eq!(
            url_error("rtmp:///app", Protocol::Rtmp).as_deref(),
            Some("Add the server name after rtmp://.")
        );
        assert_eq!(
            url_error("rtmp://:1935/app", Protocol::Rtmp).as_deref(),
            Some("Add the server name after rtmp://.")
        );
        assert_eq!(
            url_error("rtmp://live_example!.com/app", Protocol::Rtmp).as_deref(),
            Some("Use only letters, digits, dots, hyphens and underscores in the server name.")
        );
        for (url, protocol) in [
            ("rtmp://my_server/live", Protocol::Rtmp),
            ("rtmps://my_server/live", Protocol::Rtmps),
            ("srt://my_server:9000", Protocol::Srt),
            ("https://my_server/whip", Protocol::Whip),
        ] {
            assert_eq!(url_error(url, protocol), None, "{url}");
        }
        for port in ["0", "65536", "", "12a", "99999999999"] {
            assert_eq!(
                url_error(
                    &format!("rtmp://live.example.com:{port}/app"),
                    Protocol::Rtmp
                )
                .as_deref(),
                Some("Use a port between 1 and 65535."),
                "{port}"
            );
        }
        assert_eq!(
            url_error("rtmp://live.example.com:1/app", Protocol::Rtmp),
            None
        );
        assert_eq!(
            url_error("rtmp://live.example.com:65535/app", Protocol::Rtmp),
            None
        );
        assert!(url_error("srt://[2001:db8::1", Protocol::Srt).is_some());
        assert!(url_error("srt://[zz]:9000", Protocol::Srt).is_some());
    }

    #[test]
    fn srt_needs_a_port() {
        assert_eq!(
            url_error("srt://srt.example.com", Protocol::Srt).as_deref(),
            Some("SRT needs a port, like srt://ingest.example.com:9000.")
        );
        assert_eq!(
            url_error("srt://[2001:db8::1]", Protocol::Srt).as_deref(),
            Some("SRT needs a port, like srt://ingest.example.com:9000.")
        );
    }

    #[test]
    fn rtmp_needs_a_path() {
        for url in [
            "rtmp://live.example.com",
            "rtmp://live.example.com:1935/",
            "rtmp://live.example.com//",
        ] {
            assert_eq!(
                url_error(url, Protocol::Rtmp).as_deref(),
                Some("Add the path after the server name, like rtmp://ingest.example.com/live."),
                "{url}"
            );
        }
        assert_eq!(
            url_error("rtmps://live.example.com?x=1", Protocol::Rtmps).as_deref(),
            Some("Add the path after the server name, like rtmps://ingest.example.com/live.")
        );
        assert_eq!(url_error("https://whip.example.com", Protocol::Whip), None);
    }

    #[test]
    fn secrets_are_kept_out_of_addresses() {
        let expected = Some("Put secrets in the key field, not here.");
        for (protocol, url) in [
            (Protocol::Rtmp, "rtmp://user:pass@live.example.com/app"),
            (Protocol::Whip, "https://token@whip.example.com/x"),
            (Protocol::Srt, "srt://user@srt.example.com:9000"),
        ] {
            assert_eq!(url_error(url, protocol).as_deref(), expected, "{url}");
        }
        // SRT has a field for each of its two secrets.
        let expected = Some(say(SRT_SECRET_IN_URL));
        for (protocol, url) in [
            (
                Protocol::Srt,
                "srt://srt.example.com:9000?passphrase=abcdefghij",
            ),
            (
                Protocol::Srt,
                "srt://srt.example.com:9000?latency=200&streamid=abc",
            ),
            (Protocol::Srt, "srt://srt.example.com:9000?StreamID=abc#x"),
        ] {
            assert_eq!(url_error(url, protocol).as_deref(), expected, "{url}");
        }
        // A parameter that merely contains the word is fine.
        assert_eq!(
            url_error("srt://srt.example.com:9000?latency=200", Protocol::Srt),
            None
        );
    }

    #[test]
    fn addresses_are_plain_ascii_without_spaces_and_bounded() {
        assert_eq!(
            url_error("rtmp://live.example.com/my app", Protocol::Rtmp).as_deref(),
            Some("Remove the spaces.")
        );
        assert_eq!(
            url_error("rtmp://bücher.example/app", Protocol::Rtmp).as_deref(),
            Some("Use ASCII only. Write international names in punycode (xn--).")
        );
        let long = format!("rtmp://live.example.com/{}", "a".repeat(URL_MAX_LEN));
        assert_eq!(
            url_error(&long, Protocol::Rtmp).as_deref(),
            Some("Too long: use at most 2048 characters.")
        );
        // Surrounding spaces from a paste are trimmed, not refused.
        assert_eq!(
            url_error("  rtmp://live.example.com/app ", Protocol::Rtmp),
            None
        );
    }

    // ----- Key -----

    #[test]
    fn keys_are_required_on_catalog_platforms_when_adding() {
        let form = FormModel::add(entry("test-01"));
        assert_eq!(form.key_need(), KeyNeed::Required);
        assert_eq!(
            key_error("", KeyNeed::Required, Protocol::Rtmps).as_deref(),
            Some("Paste your stream key.")
        );
        assert_eq!(
            key_error("", KeyNeed::Required, Protocol::Srt).as_deref(),
            Some("Paste your stream ID or key.")
        );
        assert_eq!(
            key_error("", KeyNeed::Required, Protocol::Whip).as_deref(),
            Some("Paste your bearer token.")
        );
    }

    #[test]
    fn keys_are_optional_on_custom_servers_and_when_one_is_saved() {
        assert_eq!(FormModel::add(&CUSTOM).key_need(), KeyNeed::Optional);
        let saved = destination(4, "test-01", "nova");
        let (with_key, _) = FormModel::edit(&saved, entry("test-01"), true);
        assert_eq!(with_key.key_need(), KeyNeed::Optional);
        let (without_key, _) = FormModel::edit(&saved, entry("test-01"), false);
        assert_eq!(without_key.key_need(), KeyNeed::Required);
        assert_eq!(key_error("", KeyNeed::Optional, Protocol::Rtmps), None);
    }

    #[test]
    fn sign_in_only_platforms_have_no_key() {
        let saved = destination(4, "test-04", "nova");
        let (form, _) = FormModel::edit(&saved, entry("test-04"), false);
        assert_eq!(form.key_need(), KeyNeed::NotUsed);
        assert_eq!(
            key_error("anything at all", KeyNeed::NotUsed, Protocol::Rtmps),
            None
        );
    }

    #[test]
    fn keys_have_no_spaces_and_a_bounded_length() {
        assert_eq!(
            key_error("live_123 abc", KeyNeed::Required, Protocol::Rtmps).as_deref(),
            Some("Remove the spaces. Paste only the key.")
        );
        assert_eq!(
            key_error(" live", KeyNeed::Optional, Protocol::Whip).as_deref(),
            Some("Remove the spaces. Paste only the token.")
        );
        assert_eq!(
            key_error("a\u{202E}b", KeyNeed::Optional, Protocol::Rtmp).as_deref(),
            Some("Remove control characters.")
        );
        assert_eq!(
            key_error(&"k".repeat(KEY_MAX_LEN), KeyNeed::Required, Protocol::Rtmp),
            None
        );
        assert_eq!(
            key_error(
                &"k".repeat(KEY_MAX_LEN + 1),
                KeyNeed::Required,
                Protocol::Rtmp
            )
            .as_deref(),
            Some("Too long: use at most 1024 characters.")
        );
    }

    #[test]
    fn a_key_cleared_by_a_failed_save_must_be_entered_again() {
        let mut form = FormModel::add(&CUSTOM);
        form.endpoint = EndpointChoice::Custom;
        form.key_cleared = true;
        assert_eq!(form.key_need(), KeyNeed::Required);
        let errors = form
            .validate("nova", "rtmp://live.example.com/app", "", &[])
            .unwrap_err();
        assert_eq!(
            errors.key.as_deref(),
            Some("The key was not saved and was cleared. Paste it again.")
        );
    }

    // ----- Protocols and servers -----

    #[test]
    fn protocols_come_from_the_documented_endpoints() {
        assert_eq!(
            protocol_options(entry("test-01")),
            [Protocol::Rtmps, Protocol::Rtmp]
        );
        assert_eq!(
            protocol_options(entry("test-06")),
            [Protocol::Srt, Protocol::Rtmps]
        );
        assert_eq!(protocol_options(&CUSTOM), ALL_PROTOCOLS);
        assert_eq!(protocol_options(&UNKNOWN_PLATFORM), ALL_PROTOCOLS);
    }

    #[test]
    fn servers_are_automatic_then_listed_then_custom() {
        let platform = entry("test-01");
        assert_eq!(
            endpoint_options(platform, Protocol::Rtmps),
            [
                EndpointChoice::Automatic,
                EndpointChoice::Listed(1),
                EndpointChoice::Custom
            ]
        );
        assert_eq!(
            endpoint_options(platform, Protocol::Rtmp),
            [EndpointChoice::Automatic, EndpointChoice::Custom]
        );
        assert_eq!(
            automatic_endpoint(platform, Protocol::Rtmp).map(|e| e.url),
            Some("rtmp://live.example.invalid/app")
        );
    }

    #[test]
    fn an_endpoint_without_an_address_forces_one() {
        let per_account = entry("test-08");
        assert_eq!(automatic_endpoint(per_account, Protocol::Rtmps), None);
        assert_eq!(
            endpoint_options(per_account, Protocol::Rtmps),
            [EndpointChoice::Custom]
        );
        let form = FormModel::add(per_account);
        assert!(form.url_required());
        // So does the custom server.
        assert!(FormModel::add(&CUSTOM).url_required());
    }

    #[test]
    fn server_choices_map_to_the_stored_address() {
        let platform = entry("test-01");
        assert_eq!(
            ingest_url(platform, EndpointChoice::Automatic, "ignored"),
            None
        );
        assert_eq!(
            ingest_url(platform, EndpointChoice::Listed(1), "ignored").as_deref(),
            Some("rtmps://eu.live.example.invalid/app")
        );
        assert_eq!(
            ingest_url(
                platform,
                EndpointChoice::Custom,
                "  rtmps://mine.example/x "
            )
            .as_deref(),
            Some("rtmps://mine.example/x")
        );
    }

    #[test]
    fn stored_addresses_map_back_to_their_choice() {
        let platform = entry("test-01");
        let rtmps = Protocol::Rtmps;
        assert_eq!(
            choice_for(platform, rtmps, None),
            (EndpointChoice::Automatic, String::new())
        );
        assert_eq!(
            choice_for(platform, rtmps, Some("rtmps://eu.live.example.invalid/app")),
            (EndpointChoice::Listed(1), String::new())
        );
        // The automatic endpoint pinned by address stays exactly as stored.
        assert_eq!(
            choice_for(platform, rtmps, Some("rtmps://live.example.invalid/app")),
            (
                EndpointChoice::Custom,
                "rtmps://live.example.invalid/app".to_owned()
            )
        );
        assert_eq!(
            choice_for(platform, rtmps, Some("rtmps://mine.example/x")),
            (EndpointChoice::Custom, "rtmps://mine.example/x".to_owned())
        );
        assert_eq!(
            choice_for(&CUSTOM, Protocol::Rtmp, None),
            (EndpointChoice::Custom, String::new())
        );
    }

    #[test]
    fn switching_protocol_resets_the_server() {
        let mut form = FormModel::add(entry("test-01"));
        assert_eq!(form.protocol, Protocol::Rtmps);
        form.endpoint = EndpointChoice::Listed(1);
        assert!(form.set_protocol(Protocol::Rtmp));
        assert_eq!(form.endpoint, EndpointChoice::Automatic);
        assert!(!form.set_protocol(Protocol::Rtmp));
    }

    #[test]
    fn editing_keeps_a_protocol_the_platform_dropped() {
        let mut stored = destination(3, "test-13", "nova");
        stored.protocol = Protocol::Srt;
        let (form, _) = FormModel::edit(&stored, entry("test-13"), true);
        assert_eq!(form.protocol_options(), [Protocol::Rtmp, Protocol::Srt]);
        assert!(form.url_required());
    }

    #[test]
    fn a_valid_form_returns_what_to_save() {
        let mut form = FormModel::add(&CUSTOM);
        form.set_protocol(Protocol::Srt);
        let valid = form
            .validate("my server", "srt://srt.example.com:9000", "", &[])
            .unwrap();
        assert_eq!(
            valid,
            Valid {
                channel: "my server".to_owned(),
                protocol: Protocol::Srt,
                ingest_url: Some("srt://srt.example.com:9000".to_owned()),
                key_given: false,
                passphrase_given: false,
                passphrase_removed: false,
            }
        );
        assert!(form.errors.is_empty());
        let valid = form
            .validate("my server", "srt://srt.example.com:9000", MARKER, &[])
            .unwrap();
        assert!(valid.key_given);
    }

    // ----- SRT passphrase -----

    #[test]
    fn the_passphrase_is_asked_for_srt_only_and_checked_as_the_service_does() {
        let mut form = FormModel::add(&CUSTOM);
        assert!(!form.passphrase_shown());
        // Not SRT: whatever the hidden field holds is neither checked nor
        // saved.
        let valid = form
            .validate_with_passphrase("mine", "rtmp://live.example.com/app", "", "short", &[])
            .unwrap();
        assert!(!valid.passphrase_given);

        form.set_protocol(Protocol::Srt);
        assert!(form.passphrase_shown());
        let url = "srt://srt.example.com:9000";
        // Empty: no passphrase, or the saved one kept.
        let valid = form
            .validate_with_passphrase("mine", url, "", "", &[])
            .unwrap();
        assert!(!valid.passphrase_given);
        let range = Some("Use 10 to 79 characters.");
        let long = "x".repeat(80);
        let longest = "x".repeat(79);
        for (passphrase, expected) in [
            ("123456789", range),
            (long.as_str(), range),
            ("   ", Some("Enter a passphrase, or leave the field empty.")),
            ("0123456789\u{7}", Some("Remove control characters.")),
            ("0123456789", None),
            (" spaced out passphrase ", None),
            (longest.as_str(), None),
        ] {
            let result = form.validate_with_passphrase("mine", url, "", passphrase, &[]);
            assert_eq!(
                form.errors.passphrase.as_deref(),
                expected,
                "{passphrase:?}"
            );
            assert_eq!(result.is_ok(), expected.is_none());
            if let Ok(valid) = result {
                assert!(valid.passphrase_given);
            }
            // The service refuses exactly what the form refuses.
            assert_eq!(
                validate_srt_passphrase(Secret::new(passphrase)).is_err(),
                expected.is_some(),
                "{passphrase:?}"
            );
        }
    }

    #[test]
    fn a_saved_passphrase_is_removed_only_when_asked_and_nothing_is_typed() {
        const KEY: &str = "live_4815162342_abcdefghijkl";
        let mut stored = destination(3, "test-13", "nova");
        stored.protocol = Protocol::Srt;
        stored.ingest_url = Some("srt://srt.example.com:9000".into());
        let (mut form, _) = FormModel::edit(&stored, entry("test-13"), true);
        let url = "srt://srt.example.com:9000";
        // Nothing saved: nothing to remove, whatever was asked.
        form.passphrase.remove = true;
        assert!(!form.passphrase_removable());
        let valid = form
            .validate_with_passphrase("mine", url, KEY, "", &[])
            .unwrap();
        assert!(!valid.passphrase_removed);

        form.passphrase.saved = true;
        assert!(form.passphrase_removable());
        let valid = form
            .validate_with_passphrase("mine", url, KEY, "", &[])
            .unwrap();
        assert!(valid.passphrase_removed && !valid.passphrase_given);
        // A passphrase typed after all replaces the saved one.
        let valid = form
            .validate_with_passphrase("mine", url, KEY, PASSPHRASE, &[])
            .unwrap();
        assert!(valid.passphrase_given && !valid.passphrase_removed);
        // Not asked: an empty field keeps it.
        form.passphrase.remove = false;
        let valid = form
            .validate_with_passphrase("mine", url, KEY, "", &[])
            .unwrap();
        assert!(!valid.passphrase_removed && !valid.passphrase_given);
        // Off SRT the field is gone; the service drops the passphrase.
        form.passphrase.remove = true;
        form.set_protocol(Protocol::Rtmp);
        assert!(!form.passphrase_removable());
    }

    #[test]
    fn a_failed_save_asks_for_the_passphrase_again() {
        let mut form = FormModel::add(&CUSTOM);
        form.set_protocol(Protocol::Srt);
        form.passphrase.cleared = true;
        let url = "srt://srt.example.com:9000";
        form.validate_with_passphrase("mine", url, "", "", &[])
            .unwrap_err();
        assert_eq!(
            form.errors.passphrase.as_deref(),
            Some("The passphrase was not saved and was cleared. Paste it again.")
        );
        assert!(
            form.validate_with_passphrase("mine", url, "", PASSPHRASE, &[])
                .unwrap()
                .passphrase_given
        );
    }

    // ----- Secrets -----

    #[test]
    fn a_valid_form_prints_no_key_pasted_into_the_address() {
        let url = format!("rtmp://relay.example.com/app/{MARKER}");
        let valid = FormModel::add(&CUSTOM)
            .validate("mine", &url, "", &[])
            .unwrap();
        assert_eq!(valid.ingest_url.as_deref(), Some(url.as_str()));
        let printed = format!("{valid:?}");
        assert!(!printed.contains(MARKER), "{printed}");
        assert!(printed.contains("rtmp://relay.example.com/<redacted>"));
    }

    /// A passphrase no test message may print.
    const PASSPHRASE: &str = "kiwi-7d1e-passphrase";

    #[test]
    fn the_passphrase_never_reaches_the_model_its_errors_or_their_debug_output() {
        let mut form = FormModel::add(&CUSTOM);
        form.set_protocol(Protocol::Srt);
        let url = "srt://srt.example.com:9000";
        let bad = format!("{PASSPHRASE}\u{7}");
        let errors = form
            .validate_with_passphrase("mine", url, "", &bad, &[])
            .unwrap_err();
        let valid = form
            .validate_with_passphrase("mine", url, "", PASSPHRASE, &[])
            .unwrap();
        for printed in [
            format!("{form:?}"),
            format!("{errors:?}"),
            format!("{valid:?}"),
            errors.passphrase.clone().unwrap_or_default(),
        ] {
            assert!(!printed.contains("kiwi"), "{printed}");
        }
    }

    #[test]
    fn the_key_never_reaches_the_model_its_errors_or_their_debug_output() {
        let mut form = FormModel::add(entry("test-01"));
        let spaced = format!("{MARKER} {MARKER}");
        let errors = form.validate("", "", &spaced, &[]).unwrap_err();
        assert!(errors.key.is_some());
        let valid = form.validate("nova", "", MARKER, &[]).unwrap();
        for printed in [
            format!("{form:?}"),
            format!("{errors:?}"),
            format!("{valid:?}"),
            format!("{:?}", form.errors),
            errors.key.clone().unwrap_or_default(),
        ] {
            assert!(!printed.contains(MARKER), "{printed}");
            assert!(!printed.contains("9f3k"), "{printed}");
        }
    }

    // ----- Streaming reads what Settings saves -----

    /// Every destination this form accepts on the real catalog, saved
    /// through the `DestinationService` as the form saves it, is resolved
    /// by the same service (what a stream start reads) with the same key
    /// and the server the form showed.
    #[test]
    fn the_destination_service_resolves_whatever_settings_saves() {
        use std::sync::Arc;

        use openrecord_application::in_memory::{
            InMemoryCredentialStore, InMemoryDestinationRepository,
        };
        use openrecord_application::ports::destinations::Secret;
        use openrecord_application::services::destinations::DestinationService;
        use openrecord_domain::platform::PLATFORMS;

        const KEY: &str = "live_4815162342_abcdefghijkl";

        let service = DestinationService::new(
            Arc::new(InMemoryDestinationRepository::default()),
            Arc::new(InMemoryCredentialStore::default()),
        );
        // What each saved destination must resolve to: its server, and
        // whether a key was saved.
        let mut expected = Vec::new();
        for platform in PLATFORMS.iter().chain([&CUSTOM]) {
            if platform.auth == AuthMethod::OAuth {
                continue; // No key field: streaming needs sign-in.
            }
            let mut form = FormModel::add(platform);
            for protocol in form.protocol_options() {
                form.set_protocol(protocol);
                for endpoint in form.endpoint_options() {
                    form.endpoint = endpoint;
                    let typed = if form.url_required() {
                        example_url(protocol)
                    } else {
                        ""
                    };
                    let channel = format!("Channel {}", expected.len() + 1);
                    let listed = service.list().unwrap();
                    let valid = form
                        .validate_with_passphrase(&channel, typed, KEY, PASSPHRASE, &listed)
                        .unwrap_or_else(|errors| {
                            panic!("{} {protocol:?} {endpoint:?}: {errors:?}", platform.id)
                        });
                    assert_eq!(valid.passphrase_given, protocol == Protocol::Srt);
                    let server = match endpoint_of(platform, protocol, endpoint) {
                        Some(documented) => documented.url.to_owned(),
                        None => typed.to_owned(),
                    };
                    let (key_given, srt) = (valid.key_given, valid.passphrase_given);
                    let draft = valid.into_draft(form.platform_id.clone());
                    let id = service
                        .add_with_srt_passphrase(
                            &draft,
                            key_given.then(|| Secret::new(KEY)),
                            srt.then(|| Secret::new(PASSPHRASE)),
                        )
                        .unwrap_or_else(|error| panic!("{} {protocol:?}: {error}", platform.id));
                    expected.push((id, server, key_given, srt));
                }
            }
        }
        assert!(expected.len() > PLATFORMS.len(), "{}", expected.len());

        let resolved = service.resolve_enabled().unwrap();
        assert_eq!(resolved.len(), expected.len());
        let mut srt_saved = 0;
        for ((id, outcome), (expected_id, server, key_given, srt)) in
            resolved.into_iter().zip(expected)
        {
            assert_eq!(id, expected_id);
            let target = outcome.unwrap_or_else(|error| panic!("{id:?}: {error}"));
            assert_eq!(target.server_url, server, "{id:?}");
            assert!(key_given, "{id:?}");
            assert_eq!(target.stream_key.unwrap().expose(), KEY, "{id:?}");
            // What the SRT adapter reads for SRTO_PASSPHRASE.
            assert_eq!(
                target.srt_passphrase.as_ref().map(Secret::expose),
                srt.then_some(PASSPHRASE),
                "{id:?}"
            );
            srt_saved += usize::from(srt);
        }
        assert!(srt_saved > 0, "the catalog has SRT servers");
    }
}
