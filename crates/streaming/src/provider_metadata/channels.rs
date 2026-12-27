//! The channel of a sign-in, read through its platform's official API
//! (ADR-0370): the adapter behind the application's [`PlatformChannels`]
//! port. Read on 2026-12-27; none was tried against a platform.
//!
//! - Twitch: Get Users names the signed-in user, and `GET
//!   {base}/helix/streams/key?broadcaster_id={id}` gives the key
//!   (<https://dev.twitch.tv/docs/api/reference/streams#get-stream-key>,
//!   scope `channel:read:stream_key`). The server is the catalog's.
//! - YouTube: `channels?part=snippet&mine=true` names the channel, and
//!   `liveStreams` gives its keys with their server
//!   (<https://developers.google.com/youtube/v3/live/docs/liveStreams>).
//!   Open Record uses a stream of its own, called "Open Record", and
//!   creates it the first time: the key other software uses stays free.
//! - Kick: `GET {base}/public/v1/channels` gives the slug of the
//!   signed-in user's channel with its server and key
//!   (<https://docs.kick.com/apis/channels>, scopes `channel:read` and
//!   `streamkey:read`).
//!
//! No token, key or server text reaches a log, an error or `Debug`.

use std::fmt;
use std::sync::Arc;

use openrecord_application::ports::destinations::channels::{
    ChannelReadError, PlatformChannels, SignedInChannel,
};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::platform::PlatformId;

use super::json::{self, Value};
use super::{
    is_number, json_content, kick, twitch, youtube, ApiBases, ExchangeFailed, HttpExchange,
    HttpMethod, MetadataRequest,
};

/// The platforms whose channel is read.
const PLATFORMS: [&str; 3] = [twitch::PLATFORM, youtube::PLATFORM, kick::PLATFORM];

/// The ending of the servers Amazon IVS gives, Kick's among them. Its
/// ingest is always the application `app`, which IVS prints beside the
/// server (<https://docs.aws.amazon.com/ivs/latest/LowLatencyUserGuide/streaming-config.html>).
const IVS_HOST: &str = ".global-contribute.live-video.net";

/// The [`PlatformChannels`] port over HTTP; see the module documentation.
pub struct HttpPlatformChannels {
    exchange: Arc<dyn HttpExchange>,
    bases: ApiBases,
}

impl fmt::Debug for HttpPlatformChannels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpPlatformChannels")
            .field("bases", &self.bases)
            .finish_non_exhaustive()
    }
}

impl HttpPlatformChannels {
    /// An adapter sending through `exchange` to the APIs at `bases`.
    #[must_use]
    pub fn new(exchange: Arc<dyn HttpExchange>, bases: ApiBases) -> Self {
        Self { exchange, bases }
    }

    /// The JSON a platform answered to `request`.
    fn ask(&self, request: &MetadataRequest, token: &Secret) -> Result<Value, ChannelReadError> {
        let reply = self
            .exchange
            .send(request, token)
            .map_err(|ExchangeFailed| ChannelReadError::Unreachable)?;
        match reply.status {
            200..=299 => json::parse(&reply.body).ok_or(ChannelReadError::Unreachable),
            401 => Err(ChannelReadError::SignInRefused),
            403 => Err(ChannelReadError::NotAllowed),
            429 => Err(ChannelReadError::RateLimited),
            _ => Err(ChannelReadError::Unreachable),
        }
    }

    fn twitch(&self, token: &Secret, client: &str) -> Result<SignedInChannel, ChannelReadError> {
        let base = &self.bases.twitch;
        let header =
            twitch::client_id_header(Some(client)).map_err(|_| ChannelReadError::SignInRefused)?;
        let get = |url| MetadataRequest {
            method: HttpMethod::Get,
            url,
            headers: vec![header.clone()],
            body: None,
        };
        let reply = self.ask(&get(format!("{base}/helix/users")), token)?;
        let user = first(&reply, "data").ok_or(ChannelReadError::Unreachable)?;
        let id = text(user, "id")
            .filter(|id| is_number(id))
            .ok_or(ChannelReadError::Unreachable)?;
        // The login, not the display name: it is what names the chat.
        let name = text(user, "login").ok_or(ChannelReadError::Unreachable)?;
        let url = format!("{base}/helix/streams/key?broadcaster_id={id}");
        let reply = self.ask(&get(url), token)?;
        let key = first(&reply, "data")
            .and_then(|data| text(data, "stream_key"))
            .ok_or(ChannelReadError::Unreachable)?;
        Ok(SignedInChannel {
            name: name.to_owned(),
            server_url: None,
            stream_key: Secret::new(key),
        })
    }

    fn youtube(&self, token: &Secret) -> Result<SignedInChannel, ChannelReadError> {
        let base = &self.bases.youtube;
        let mine = MetadataRequest {
            method: HttpMethod::Get,
            url: format!("{base}/youtube/v3/channels?part=snippet&mine=true"),
            headers: Vec::new(),
            body: None,
        };
        // An account without a channel answers no item at all.
        let reply = self.ask(&mine, token)?;
        let name = first(&reply, "items")
            .and_then(|channel| text(channel.get("snippet")?, "title"))
            .ok_or(ChannelReadError::NoChannel)?;
        let reply = self.ask(&youtube::streams(base), token)?;
        let ours = reply
            .get("items")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .find(|stream| {
                let title = stream.get("snippet").and_then(|s| text(s, "title"));
                title == Some(youtube::NAME) && server_and_key(stream).is_some()
            })
            .cloned();
        let stream = match ours {
            Some(stream) => stream,
            None => self.ask(&new_youtube_stream(base), token)?,
        };
        let (server, key) = server_and_key(&stream).ok_or(ChannelReadError::Unreachable)?;
        Ok(SignedInChannel {
            name: name.to_owned(),
            server_url: Some(server.to_owned()),
            stream_key: Secret::new(key),
        })
    }

    fn kick(&self, token: &Secret) -> Result<SignedInChannel, ChannelReadError> {
        let mine = MetadataRequest {
            method: HttpMethod::Get,
            url: format!("{}/public/v1/channels", self.bases.kick),
            headers: Vec::new(),
            body: None,
        };
        let reply = self.ask(&mine, token)?;
        let channel = first(&reply, "data").ok_or(ChannelReadError::NoChannel)?;
        let name = text(channel, "slug").ok_or(ChannelReadError::NoChannel)?;
        // Left empty when the user did not grant the key's access.
        let stream = channel.get("stream").ok_or(ChannelReadError::NotAllowed)?;
        let key = text(stream, "key").ok_or(ChannelReadError::NotAllowed)?;
        let server = text(stream, "url").ok_or(ChannelReadError::NotAllowed)?;
        Ok(SignedInChannel {
            name: name.to_owned(),
            server_url: Some(kick_server(server)),
            stream_key: Secret::new(key),
        })
    }
}

/// The request that creates the stream Open Record sends to, whose key
/// serves again at each broadcast (`isReusable` is true by default).
fn new_youtube_stream(base: &str) -> MetadataRequest {
    MetadataRequest {
        method: HttpMethod::Post,
        url: format!("{base}/youtube/v3/liveStreams?part=id,snippet,cdn"),
        headers: vec![json_content()],
        body: Some(format!(
            "{{\"snippet\":{{\"title\":{}}},\"cdn\":{{\"ingestionType\":\"rtmp\",\
             \"resolution\":\"variable\",\"frameRate\":\"variable\"}}}}",
            json::string(youtube::NAME)
        )),
    }
}

/// The RTMPS server and the key of a YouTube stream.
fn server_and_key(stream: &Value) -> Option<(&str, &str)> {
    let info = stream.get("cdn")?.get("ingestionInfo")?;
    let server = text(info, "rtmpsIngestionAddress")?;
    Some((server, youtube::key_of(stream).filter(|k| !k.is_empty())?))
}

/// `server` as Kick gave it, with the scheme and the application its
/// ingest needs when Kick left them out.
fn kick_server(server: &str) -> String {
    let server = if server.contains("://") {
        server.to_owned()
    } else {
        format!("rtmps://{server}")
    };
    let host = server.split_once("://").map_or("", |(_, rest)| rest);
    let (host, path) = host.split_once('/').unwrap_or((host, ""));
    let name = host.split_once(':').map_or(host, |(name, _)| name);
    if path.is_empty() && name.ends_with(IVS_HOST) {
        format!("{}/app/", server.trim_end_matches('/'))
    } else {
        server
    }
}

/// The first item of the array `key` of `reply`.
fn first<'a>(reply: &'a Value, key: &str) -> Option<&'a Value> {
    reply.get(key)?.as_array()?.first()
}

/// The text `key` of `value`, when it is not empty.
fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|text| !text.is_empty())
}

impl PlatformChannels for HttpPlatformChannels {
    fn covers(&self, platform: &PlatformId) -> bool {
        PLATFORMS.contains(&platform.as_str())
    }

    fn read(
        &self,
        platform: &PlatformId,
        access_token: &Secret,
        client_id: &str,
    ) -> Result<SignedInChannel, ChannelReadError> {
        match platform.as_str() {
            twitch::PLATFORM => self.twitch(access_token, client_id),
            youtube::PLATFORM => self.youtube(access_token),
            kick::PLATFORM => self.kick(access_token),
            _ => Err(ChannelReadError::NoApi),
        }
    }
}

#[cfg(test)]
#[path = "channels_tests.rs"]
mod tests;
