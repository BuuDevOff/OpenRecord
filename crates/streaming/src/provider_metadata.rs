//! Setting a stream's title and category through a platform's official
//! API (TASK.md section 9, ADR-0190): the adapter behind the
//! application's [`ProviderMetadata`] port.
//!
//! Each platform module builds its requests and nothing else: Twitch's
//! Modify Channel Information, Kick's channel update, X's broadcast
//! update, and YouTube's video update after a read of the video's snippet
//! (the update replaces the whole snippet, so what the user wrote on
//! YouTube is read and sent back). [`HttpProviderMetadata`] takes a destination's sign-in from
//! [`ProviderSessions`], builds the requests and hands each to an
//! [`HttpExchange`], which sends it with the access token. A sign-in that
//! does not name what the request changes is asked first: Twitch for the
//! signed-in user, YouTube and X for the broadcast waiting to start or
//! live. A platform that no longer accepts the access token (401) has it
//! renewed once, and is asked again. Before a stream starts,
//! [`HttpProviderMetadata`] also opens the YouTube broadcast it will be
//! shown in, and [`channels`] reads the key of a new sign-in (ADR-0370).
//!
//! The endpoints, fields, headers and status codes here are those of the
//! API references listed in
//! `openrecord_application::services::destinations::METADATA_APIS`, read on
//! 2026-12-22 (ADR-0341). None was tried against a platform. Nothing in
//! this crate sends a request to one: the app brings the HTTPS exchange,
//! and the tests send to a server on the loopback interface.
//!
//! No access token, title or server text reaches a log, an error or
//! `Debug` output: the token travels beside the request, never in it.
//!
//! [`ProviderMetadata`]: openrecord_application::ports::destinations::metadata::ProviderMetadata

pub mod channels;
mod json;
mod kick;
mod twitch;
mod x;
mod youtube;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use openrecord_application::ports::destinations::metadata::{MetadataError, ProviderMetadata};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::metadata::StreamMetadata;

/// The HTTP methods the requests use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    /// Read.
    Get,
    /// Create, or tie together.
    Post,
    /// Change the fields sent, keep the others.
    Patch,
    /// Replace what is sent.
    Put,
}

impl HttpMethod {
    /// The method's name on the wire.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Put => "PUT",
        }
    }
}

/// One request, built and not sent. The access token is not in it: the
/// exchange adds `Authorization: Bearer <token>`.
#[derive(Clone, PartialEq, Eq)]
pub struct MetadataRequest {
    /// The method.
    pub method: HttpMethod,
    /// The full URL, query included.
    pub url: String,
    /// Headers other than `Authorization`, such as `Client-Id` and
    /// `Content-Type`.
    pub headers: Vec<(&'static str, String)>,
    /// The JSON body, if any.
    pub body: Option<String>,
}

/// The URL up to its query or a broadcast's ID, the header names and the
/// body's length: the rest names the channel, or holds the user's title.
impl fmt::Debug for MetadataRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.url.split('?').next().unwrap_or_default();
        let path = path.split("/broadcasts/").next().unwrap_or_default();
        let headers: Vec<&str> = self.headers.iter().map(|(name, _)| *name).collect();
        f.debug_struct("MetadataRequest")
            .field("method", &self.method)
            .field("url", &path)
            .field("headers", &headers)
            .field("body_bytes", &self.body.as_ref().map(String::len))
            .finish()
    }
}

/// What a platform answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    /// The status code.
    pub status: u16,
    /// The body, at most what the exchange reads.
    pub body: Vec<u8>,
}

/// The request could not be sent or its reply not received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExchangeFailed;

/// Sends a request with the access token and returns the reply.
pub trait HttpExchange: Send + Sync {
    /// Send `request` with `Authorization: Bearer <token>`.
    ///
    /// # Errors
    ///
    /// [`ExchangeFailed`] when nothing usable came back.
    fn send(&self, request: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed>;
}

/// A destination's sign-in to its platform.
#[derive(Clone)]
pub struct ProviderSession {
    /// The OAuth access token.
    pub access_token: Secret,
    /// The application's client identifier, which Twitch wants in a
    /// `Client-Id` header.
    pub client_id: Option<String>,
    /// What the request changes: the Twitch broadcaster ID, the YouTube
    /// broadcast's video ID or the X broadcast's ID; `None` asks the
    /// platform for it. Kick changes the signed-in channel and needs none.
    pub target: Option<String>,
}

impl fmt::Debug for ProviderSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderSession")
            .field("access_token", &self.access_token)
            .field("client_id_set", &self.client_id.is_some())
            .field("target_set", &self.target.is_some())
            .finish()
    }
}

/// The sign-ins of the destinations.
pub trait ProviderSessions: Send + Sync {
    /// The sign-in of `destination` to `platform`.
    ///
    /// # Errors
    ///
    /// [`MetadataError::NotSignedIn`] when it has none,
    /// [`MetadataError::SignInExpired`] when the platform no longer renews
    /// it, and [`MetadataError::Unreachable`] when it could not be renewed
    /// for now.
    fn session(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
    ) -> Result<ProviderSession, MetadataError>;

    /// The platform answered 401 to a request signed with the session of
    /// `destination`: the next [`Self::session`] gives a renewed one, or
    /// says why there is none.
    fn refused(&self, destination: DestinationId, platform: &PlatformId) {
        let _ = (destination, platform);
    }
}

/// Where each API is, without a trailing slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiBases {
    /// Twitch's Helix API host.
    pub twitch: String,
    /// The YouTube Data API host.
    pub youtube: String,
    /// Kick's public API host.
    pub kick: String,
    /// The X API host.
    pub x: String,
}

impl ApiBases {
    /// The official hosts, as the API references name them.
    #[must_use]
    pub fn official() -> Self {
        Self {
            twitch: "https://api.twitch.tv".into(),
            youtube: "https://youtube.googleapis.com".into(),
            kick: "https://api.kick.com".into(),
            x: "https://api.x.com".into(),
        }
    }

    /// Every API at `base`, for the tests' loopback server.
    #[must_use]
    pub fn all_at(base: &str) -> Self {
        Self {
            twitch: base.into(),
            youtube: base.into(),
            kick: base.into(),
            x: base.into(),
        }
    }
}

/// The platforms this adapter builds requests for.
pub const PLATFORMS: [&str; 4] = [
    twitch::PLATFORM,
    youtube::PLATFORM,
    kick::PLATFORM,
    x::PLATFORM,
];

/// The [`ProviderMetadata`] port over HTTP; see the module documentation.
pub struct HttpProviderMetadata {
    sessions: Arc<dyn ProviderSessions>,
    exchange: Arc<dyn HttpExchange>,
    bases: ApiBases,
    /// The YouTube broadcast each destination's stream goes to, as far as
    /// [`ProviderMetadata::prepare`] knows: with several waiting to start,
    /// the title goes to this one.
    prepared: Mutex<HashMap<DestinationId, String>>,
}

impl fmt::Debug for HttpProviderMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpProviderMetadata")
            .field("bases", &self.bases)
            .finish_non_exhaustive()
    }
}

impl HttpProviderMetadata {
    /// An adapter taking sign-ins from `sessions` and sending through
    /// `exchange` to the APIs at `bases`.
    #[must_use]
    pub fn new(
        sessions: Arc<dyn ProviderSessions>,
        exchange: Arc<dyn HttpExchange>,
        bases: ApiBases,
    ) -> Self {
        Self {
            sessions,
            exchange,
            bases,
            prepared: Mutex::new(HashMap::new()),
        }
    }

    fn prepared(&self) -> MutexGuard<'_, HashMap<DestinationId, String>> {
        self.prepared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The YouTube broadcast that shows what is sent with `key`: the one
    /// already tied to it, live or waiting to start, or else a new one.
    /// `None` when the key is not one of the account's streams: the user
    /// pasted it and prepares the broadcast on YouTube.
    fn youtube_broadcast(
        &self,
        session: &ProviderSession,
        key: &Secret,
        metadata: &StreamMetadata,
    ) -> Result<Option<String>, MetadataError> {
        let base = &self.bases.youtube;
        let streams = self.send(&youtube::streams(base), session)?;
        let Some(stream) = youtube::stream_of_key(&streams.body, key)? else {
            return Ok(None);
        };
        for status in youtube::BROADCASTS {
            let listed = self.send(&youtube::broadcasts(base, status), session)?;
            if let Some(tied) = youtube::broadcast_of_stream(&listed.body, &stream)? {
                return Ok(Some(tied));
            }
        }
        let opened = youtube::open_broadcast(base, metadata, SystemTime::now());
        let broadcast = youtube::created(&self.send(&opened, session)?.body)?;
        self.send(&youtube::tie(base, &broadcast, &stream)?, session)?;
        Ok(Some(broadcast))
    }

    fn send(
        &self,
        request: &MetadataRequest,
        session: &ProviderSession,
    ) -> Result<HttpReply, MetadataError> {
        let reply = self
            .exchange
            .send(request, &session.access_token)
            .map_err(|ExchangeFailed| MetadataError::Unreachable)?;
        status_result(reply.status)?;
        Ok(reply)
    }

    /// `session` naming the Twitch user it is signed in as, asked for when
    /// it does not say.
    fn on_twitch(&self, mut session: ProviderSession) -> Result<ProviderSession, MetadataError> {
        if session.target.is_none() {
            let ask = twitch::signed_in_user(&self.bases.twitch, &session)?;
            session.target = Some(twitch::user_id(&self.send(&ask, &session)?.body)?);
        }
        Ok(session)
    }

    /// `session` naming the YouTube broadcast its stream goes to, asked
    /// for when it does not say: the one already live, or else the only one
    /// waiting to start.
    fn on_youtube(&self, mut session: ProviderSession) -> Result<ProviderSession, MetadataError> {
        if session.target.is_some() {
            return Ok(session);
        }
        for status in youtube::BROADCASTS {
            let ask = youtube::broadcasts(&self.bases.youtube, status);
            let found = youtube::only_broadcast(&self.send(&ask, &session)?.body)?;
            if found.is_some() {
                session.target = found;
                return Ok(session);
            }
        }
        Err(MetadataError::NoBroadcast)
    }

    /// `session` naming the X broadcast its stream goes to, asked for when
    /// it does not say.
    fn on_x(&self, mut session: ProviderSession) -> Result<ProviderSession, MetadataError> {
        if session.target.is_none() {
            let reply = self.send(&x::broadcasts(&self.bases.x), &session)?;
            session.target = Some(x::open_broadcast(&reply.body)?);
        }
        Ok(session)
    }

    /// Set `metadata` on `platform`, one of [`PLATFORMS`], signed with
    /// `session`.
    fn set(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
        session: ProviderSession,
        metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        match platform.as_str() {
            twitch::PLATFORM => {
                let session = self.on_twitch(session)?;
                let request = twitch::update(&self.bases.twitch, &session, metadata)?;
                self.send(&request, &session).map(drop)
            }
            kick::PLATFORM => {
                let request = kick::update(&self.bases.kick, metadata)?;
                self.send(&request, &session).map(drop)
            }
            x::PLATFORM => {
                let session = self.on_x(session)?;
                let request = x::update(&self.bases.x, &session, metadata)?;
                self.send(&request, &session).map(drop)
            }
            _ => {
                // Checked before the read, so a title YouTube would refuse
                // costs no request.
                youtube::check(metadata)?;
                let mut session = session;
                if session.target.is_none() {
                    session.target = self.prepared().get(&destination).cloned();
                }
                let session = self.on_youtube(session)?;
                let read = youtube::read(&self.bases.youtube, &session)?;
                let reply = self.send(&read, &session)?;
                let kept = youtube::kept_snippet(&reply.body)?;
                let request = youtube::update(&self.bases.youtube, &session, metadata, &kept)?;
                self.send(&request, &session).map(drop)
            }
        }
    }
}

/// What a status code means for the request.
///
/// # Errors
///
/// The [`MetadataError`] of a status other than 2xx.
pub fn status_result(status: u16) -> Result<(), MetadataError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(MetadataError::SignInExpired),
        403 => Err(MetadataError::NotAllowed),
        400 | 404 | 409 | 422 => Err(MetadataError::Refused),
        429 => Err(MetadataError::RateLimited),
        _ => Err(MetadataError::Unreachable),
    }
}

impl ProviderMetadata for HttpProviderMetadata {
    fn prepare(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
        stream_key: &Secret,
        metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        if platform.as_str() != youtube::PLATFORM {
            return Ok(());
        }
        self.prepared().remove(&destination);
        let Ok(session) = self.sessions.session(destination, platform) else {
            return Ok(());
        };
        // Why it failed is the same thing to do for the user: open one.
        let found = self
            .youtube_broadcast(&session, stream_key, metadata)
            .map_err(|_| MetadataError::BroadcastNotOpened)?;
        if let Some(broadcast) = found {
            self.prepared().insert(destination, broadcast);
        }
        Ok(())
    }

    fn apply(
        &self,
        destination: DestinationId,
        platform: &PlatformId,
        metadata: &StreamMetadata,
    ) -> Result<(), MetadataError> {
        if !PLATFORMS.contains(&platform.as_str()) {
            return Err(MetadataError::NoApi);
        }
        if metadata.is_empty() {
            return Ok(());
        }
        let session = self.sessions.session(destination, platform)?;
        let refused = session.access_token.clone();
        match self.set(destination, platform, session, metadata) {
            Err(MetadataError::SignInExpired) => {}
            answered => return answered,
        }
        // A platform may end a token before its time: a changed password,
        // a sign-in on another computer. Renewed once, and asked again.
        self.sessions.refused(destination, platform);
        match self.sessions.session(destination, platform) {
            Ok(renewed) if renewed.access_token.expose() != refused.expose() => {
                self.set(destination, platform, renewed, metadata)
            }
            Err(MetadataError::Unreachable) => Err(MetadataError::Unreachable),
            _ => Err(MetadataError::SignInExpired),
        }
    }
}

/// Whether `text` is a whole number of at most 20 digits.
fn is_number(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|b| b.is_ascii_digit())
}

/// The `Content-Type` header of a JSON body.
fn json_content() -> (&'static str, String) {
    ("Content-Type", "application/json".to_owned())
}
