//! The request builders and the adapter over a fake exchange. Nothing
//! here opens a socket; `tests/provider_metadata.rs` sends to a loopback
//! server.

use std::collections::VecDeque;
use std::sync::Mutex;

use openrecord_application::services::destinations::METADATA_APIS;

use super::youtube::KeptSnippet;
use super::*;

fn metadata(title: &str, category: &str) -> StreamMetadata {
    StreamMetadata::new(title, category).unwrap()
}

fn session(client_id: Option<&str>, target: Option<&str>) -> ProviderSession {
    ProviderSession {
        access_token: Secret::new("token-never-printed"),
        client_id: client_id.map(str::to_owned),
        target: target.map(str::to_owned),
    }
}

pub(super) const BASE: &str = "https://api.example.test";

#[test]
fn the_adapter_covers_exactly_the_platforms_the_application_lists() {
    let mut listed: Vec<&str> = METADATA_APIS.iter().map(|api| api.platform).collect();
    let mut built = PLATFORMS.to_vec();
    listed.sort_unstable();
    built.sort_unstable();
    assert_eq!(listed, built);
}

#[test]
fn twitch_patches_only_the_fields_set() {
    let s = session(Some("abc123client"), Some("141981764"));
    let request = twitch::update(BASE, &s, &metadata("Night \"run\" 配信", "509658")).unwrap();
    assert_eq!(request.method, HttpMethod::Patch);
    assert_eq!(
        request.url,
        "https://api.example.test/helix/channels?broadcaster_id=141981764"
    );
    assert_eq!(
        request.headers,
        vec![
            ("Client-Id", "abc123client".to_owned()),
            ("Content-Type", "application/json".to_owned())
        ]
    );
    assert_eq!(
        request.body.as_deref(),
        Some("{\"title\":\"Night \\\"run\\\" 配信\",\"game_id\":\"509658\"}")
    );
    // An empty title is left out: Twitch refuses one.
    let category_only = twitch::update(BASE, &s, &metadata("", "33")).unwrap();
    assert_eq!(category_only.body.as_deref(), Some("{\"game_id\":\"33\"}"));
    let title_only = twitch::update(BASE, &s, &metadata("Hi", "")).unwrap();
    assert_eq!(title_only.body.as_deref(), Some("{\"title\":\"Hi\"}"));
}

#[test]
fn twitch_needs_a_client_id_a_numeric_broadcaster_and_a_numeric_category() {
    let m = metadata("Hi", "");
    for s in [
        session(None, Some("1")),
        session(Some(""), Some("1")),
        session(Some("bad id"), Some("1")),
        session(Some("client"), None),
        session(Some("client"), Some("nova_plays")),
        session(Some("client"), Some("1&x=2")),
    ] {
        assert_eq!(
            twitch::update(BASE, &s, &m),
            Err(MetadataError::NotSignedIn),
            "{s:?}"
        );
    }
    assert_eq!(
        twitch::update(
            BASE,
            &session(Some("client"), Some("1")),
            &metadata("", "Just-Chatting")
        ),
        Err(MetadataError::Invalid)
    );
}

#[test]
fn kick_patches_the_signed_in_channel_with_a_numeric_category() {
    let request = kick::update(BASE, &metadata("Late \\ night", "15")).unwrap();
    assert_eq!(request.method, HttpMethod::Patch);
    assert_eq!(request.url, "https://api.example.test/public/v1/channels");
    assert_eq!(
        request.headers,
        vec![("Content-Type", "application/json".to_owned())]
    );
    assert_eq!(
        request.body.as_deref(),
        Some("{\"stream_title\":\"Late \\\\ night\",\"category_id\":15}")
    );
    assert_eq!(
        kick::update(BASE, &metadata("", "007"))
            .unwrap()
            .body
            .as_deref(),
        Some("{\"category_id\":7}")
    );
    for category in ["abc", "99999999999999999999", "1.5"] {
        assert_eq!(
            kick::update(BASE, &metadata("", category)),
            Err(MetadataError::Invalid),
            "{category}"
        );
    }
}

#[test]
fn youtube_reads_the_snippet_then_sends_it_back_with_the_new_title() {
    let s = session(None, Some("dQw4w9WgXcQ"));
    let read = youtube::read(BASE, &s).unwrap();
    assert_eq!(read.method, HttpMethod::Get);
    assert_eq!(
        read.url,
        "https://api.example.test/youtube/v3/videos?part=snippet&id=dQw4w9WgXcQ"
    );
    assert_eq!(read.body, None);

    let reply = br#"{"kind":"youtube#videoListResponse","items":[{"id":"dQw4w9WgXcQ",
        "snippet":{"title":"Old","categoryId":"20","description":"Links:\nhttps://x.test",
        "tags":["speedrun","any%"],"defaultLanguage":"en","channelId":"UC1"}}]}"#;
    let kept = youtube::kept_snippet(reply).unwrap();
    assert_eq!(
        kept,
        KeptSnippet {
            description: Some("Links:\nhttps://x.test".into()),
            tags: vec!["speedrun".into(), "any%".into()],
            default_language: Some("en".into()),
            default_audio_language: None,
        }
    );
    let update = youtube::update(BASE, &s, &metadata("New \"title\"", "20"), &kept).unwrap();
    assert_eq!(update.method, HttpMethod::Put);
    assert_eq!(
        update.url,
        "https://api.example.test/youtube/v3/videos?part=snippet"
    );
    let body = update.body.unwrap();
    assert_eq!(
        body,
        "{\"id\":\"dQw4w9WgXcQ\",\"snippet\":{\"title\":\"New \\\"title\\\"\",\"categoryId\":\"20\",\"description\":\"Links:\\nhttps://x.test\",\"tags\":[\"speedrun\",\"any%\"],\"defaultLanguage\":\"en\"}}"
    );
    // The body is JSON that reads back to the same fields.
    let value = json::parse(body.as_bytes()).unwrap();
    let snippet = value.get("snippet").unwrap();
    assert_eq!(
        snippet.get("title").and_then(json::Value::as_str),
        Some("New \"title\"")
    );
    // Read-only fields such as channelId are not sent back.
    assert_eq!(snippet.get("channelId"), None);
}

#[test]
fn youtube_needs_a_video_both_fields_and_a_readable_reply() {
    let s = session(None, Some("dQw4w9WgXcQ"));
    let kept = KeptSnippet::default();
    for m in [
        metadata("Title", ""),
        metadata("", "20"),
        metadata("Title", "Gaming"),
        metadata("a > b", "20"),
        metadata(&"é".repeat(101), "20"),
    ] {
        assert_eq!(
            youtube::update(BASE, &s, &m, &kept),
            Err(MetadataError::Invalid)
        );
    }
    for target in [None, Some(""), Some("id with space"), Some("a/b")] {
        assert_eq!(
            youtube::read(BASE, &session(None, target)),
            Err(MetadataError::NotSignedIn)
        );
    }
    assert_eq!(
        youtube::kept_snippet(b"{\"items\":[]}"),
        Err(MetadataError::Refused)
    );
    for reply in [
        &b"not json"[..],
        b"{}",
        b"{\"items\":[{}]}",
        b"{\"items\":[{\"snippet\":{\"tags\":[1]}}]}",
    ] {
        assert_eq!(
            youtube::kept_snippet(reply),
            Err(MetadataError::Unreachable),
            "{}",
            String::from_utf8_lossy(reply)
        );
    }
    // A snippet without the optional fields keeps nothing.
    assert_eq!(
        youtube::kept_snippet(b"{\"items\":[{\"snippet\":{\"title\":\"t\"}}]}"),
        Ok(KeptSnippet::default())
    );
}

#[test]
fn youtube_puts_the_title_on_the_one_broadcast_and_never_guesses() {
    let pick = |body: &str| youtube::only_broadcast(body.as_bytes());
    assert_eq!(pick(r#"{"items":[]}"#), Ok(None));
    assert_eq!(
        pick(r#"{"items":[{"id":"next_1"}]}"#),
        Ok(Some("next_1".to_owned()))
    );
    assert_eq!(
        pick(r#"{"items":[{"id":"next_1"},{"id":"next_2"}]}"#),
        Err(MetadataError::NoBroadcast)
    );
    for unread in ["<html>", "{}", r#"{"items":[{}]}"#] {
        assert_eq!(pick(unread), Err(MetadataError::Unreachable), "{unread}");
    }
}

#[test]
fn x_changes_only_the_fields_set_on_a_broadcast() {
    let s = session(None, Some("1AbCdEfGhIjKl"));
    let request = x::update(BASE, &s, &metadata("Finals, \"game\" 2", "sports")).unwrap();
    assert_eq!(request.method, HttpMethod::Put);
    assert_eq!(
        request.url,
        "https://api.example.test/2/broadcasts/1AbCdEfGhIjKl"
    );
    assert_eq!(
        request.body.as_deref(),
        Some("{\"title\":\"Finals, \\\"game\\\" 2\",\"live_category_id\":\"sports\"}")
    );
    // Left out, a category stays: an empty one would remove it.
    let title_only = x::update(BASE, &s, &metadata("Hi", "")).unwrap();
    assert_eq!(title_only.body.as_deref(), Some("{\"title\":\"Hi\"}"));
    for target in [
        None,
        Some(""),
        Some("a/b"),
        Some("1234567890123456789012345"),
    ] {
        assert_eq!(
            x::update(BASE, &session(None, target), &metadata("Hi", "")),
            Err(MetadataError::NotSignedIn)
        );
    }
    let printed = format!("{request:?}");
    assert!(!printed.contains("1AbCdEfGhIjKl"), "{printed}");
}

#[test]
fn x_puts_the_title_on_the_one_open_broadcast_and_never_guesses() {
    let pick = |body: &str| x::open_broadcast(body.as_bytes());
    assert_eq!(
        pick(
            r#"{"data":[{"id":"old1","state":"ENDED"},{"id":"next1","state":"NOT_STARTED"},
            {"id":"live1","state":"RUNNING"}],"meta":{"result_count":3}}"#
        ),
        Ok("live1".to_owned())
    );
    assert_eq!(
        pick(
            r#"{"data":[{"id":"old1","state":"TIMED_OUT"},{"id":"next1","state":"NOT_STARTED"}]}"#
        ),
        Ok("next1".to_owned())
    );
    for none_or_several in [
        r#"{"meta":{"result_count":0}}"#,
        r#"{"data":[]}"#,
        r#"{"data":[{"id":"old1","state":"ENDED"}]}"#,
        r#"{"data":[{"id":"a1","state":"RUNNING"},{"id":"b2","state":"RUNNING"}]}"#,
    ] {
        assert_eq!(
            pick(none_or_several),
            Err(MetadataError::NoBroadcast),
            "{none_or_several}"
        );
    }
    for unread in [
        "<html>",
        "{}",
        r#"{"data":{}}"#,
        r#"{"data":[{"state":"RUNNING"}]}"#,
        r#"{"data":[{"id":"../2","state":"RUNNING"}]}"#,
    ] {
        assert_eq!(pick(unread), Err(MetadataError::Unreachable), "{unread}");
    }
}

#[test]
fn debug_output_names_no_token_title_or_channel() {
    let s = session(Some("client"), Some("141981764"));
    let request = twitch::update(BASE, &s, &metadata("Secret plans", "")).unwrap();
    let printed = format!("{request:?} {s:?}");
    for hidden in [
        "token-never-printed",
        "Secret plans",
        "141981764",
        "client\"",
    ] {
        assert!(!printed.contains(hidden), "{hidden} in {printed}");
    }
    assert!(printed.contains("/helix/channels"), "{printed}");
}

#[test]
fn statuses_map_to_fixed_errors() {
    assert_eq!(status_result(200), Ok(()));
    assert_eq!(status_result(204), Ok(()));
    assert_eq!(status_result(401), Err(MetadataError::SignInExpired));
    assert_eq!(status_result(403), Err(MetadataError::NotAllowed));
    for status in [400, 404, 409, 422] {
        assert_eq!(status_result(status), Err(MetadataError::Refused));
    }
    assert_eq!(status_result(429), Err(MetadataError::RateLimited));
    for status in [302, 500, 503] {
        assert_eq!(status_result(status), Err(MetadataError::Unreachable));
    }
}

/// Answers from a script and keeps what it was sent.
#[derive(Default)]
pub(super) struct ScriptedExchange {
    replies: Mutex<VecDeque<Result<HttpReply, ExchangeFailed>>>,
    sent: Mutex<Vec<(MetadataRequest, String)>>,
}

impl ScriptedExchange {
    pub(super) fn answering(replies: Vec<Result<HttpReply, ExchangeFailed>>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into()),
            sent: Mutex::default(),
        })
    }

    pub(super) fn sent(&self) -> Vec<(MetadataRequest, String)> {
        self.sent.lock().unwrap().clone()
    }
}

impl HttpExchange for ScriptedExchange {
    fn send(&self, request: &MetadataRequest, token: &Secret) -> Result<HttpReply, ExchangeFailed> {
        self.sent
            .lock()
            .unwrap()
            .push((request.clone(), token.expose().to_owned()));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(ExchangeFailed))
    }
}

/// Gives every destination `session`, or none.
struct FixedSessions(Option<ProviderSession>);

impl ProviderSessions for FixedSessions {
    fn session(&self, _: DestinationId, _: &PlatformId) -> Result<ProviderSession, MetadataError> {
        self.0.clone().ok_or(MetadataError::NotSignedIn)
    }
}

fn adapter(
    session: Option<ProviderSession>,
    exchange: &Arc<ScriptedExchange>,
) -> HttpProviderMetadata {
    HttpProviderMetadata::new(
        Arc::new(FixedSessions(session)),
        Arc::clone(exchange) as Arc<dyn HttpExchange>,
        ApiBases::all_at(BASE),
    )
}

pub(super) fn reply(status: u16, body: &str) -> HttpReply {
    HttpReply {
        status,
        body: body.as_bytes().to_vec(),
    }
}

const ID: DestinationId = DestinationId::from_raw(4);

#[test]
fn the_adapter_sends_with_the_sessions_token_and_reads_the_status() {
    let exchange = ScriptedExchange::answering(vec![Ok(reply(204, "")), Ok(reply(401, ""))]);
    let port = adapter(Some(session(Some("client"), Some("1"))), &exchange);
    let twitch = PlatformId::new("twitch");
    assert_eq!(port.apply(ID, &twitch, &metadata("One", "")), Ok(()));
    assert_eq!(
        port.apply(ID, &twitch, &metadata("Two", "")),
        Err(MetadataError::SignInExpired)
    );
    let sent = exchange.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1, "token-never-printed");
    assert_eq!(sent[1].0.body.as_deref(), Some("{\"title\":\"Two\"}"));
}

/// The account's streams, of which `ours` is Open Record's.
const STREAMS: &str = r#"{"items":[
    {"id":"other","snippet":{"title":"Default stream key"},
     "cdn":{"ingestionInfo":{"streamName":"aaaa-1111"}}},
    {"id":"ours","snippet":{"title":"Open Record"},
     "cdn":{"ingestionInfo":{"streamName":"bbbb-2222"}}}]}"#;

const NO_ITEMS: &str = r#"{"items":[]}"#;

fn prepare(port: &HttpProviderMetadata, key: &str) -> Result<(), MetadataError> {
    let title = metadata("Late show", "20");
    port.prepare(ID, &PlatformId::new("youtube"), &Secret::new(key), &title)
}

#[test]
fn a_youtube_stream_without_a_broadcast_gets_one_tied_to_its_key() {
    let exchange = ScriptedExchange::answering(vec![
        Ok(reply(200, STREAMS)),
        Ok(reply(200, NO_ITEMS)),
        Ok(reply(200, NO_ITEMS)),
        Ok(reply(200, r#"{"id":"new_1"}"#)),
        Ok(reply(200, r#"{"id":"new_1"}"#)),
        // Then the title: the broadcast is known, so none is searched for.
        Ok(reply(
            200,
            r#"{"items":[{"snippet":{"title":"Late show"}}]}"#,
        )),
        Ok(reply(200, "{}")),
    ]);
    let port = adapter(Some(session(None, None)), &exchange);
    assert_eq!(prepare(&port, "bbbb-2222"), Ok(()));
    let youtube = PlatformId::new("youtube");
    assert_eq!(
        port.apply(ID, &youtube, &metadata("Late show", "20")),
        Ok(())
    );

    let sent = exchange.sent();
    let created = &sent[3].0;
    assert_eq!(created.method, HttpMethod::Post);
    let body = json::parse(created.body.as_deref().unwrap().as_bytes()).unwrap();
    let title = body.get("snippet").and_then(|snippet| snippet.get("title"));
    assert_eq!(title.and_then(json::Value::as_str), Some("Late show"));
    let details = body.get("contentDetails").unwrap();
    for asked in ["enableAutoStart", "enableAutoStop"] {
        assert_eq!(details.get(asked), Some(&json::Value::Bool(true)));
    }
    assert_eq!(
        sent[4].0.url,
        "https://api.example.test/youtube/v3/liveBroadcasts/bind?part=id&id=new_1&streamId=ours"
    );
    assert_eq!(sent[4].0.body.as_deref(), Some(""));
    assert!(sent[5].0.url.ends_with("/videos?part=snippet&id=new_1"));
    // The key was compared here and sent nowhere.
    assert!(sent.iter().all(|(request, _)| !request.url.contains("bbbb")
        && !request.body.as_deref().unwrap_or_default().contains("bbbb")));
}

#[test]
fn a_youtube_broadcast_the_key_already_has_is_left_as_it_is() {
    let waiting = r#"{"items":[{"id":"b1","contentDetails":{"boundStreamId":"other"}},
        {"id":"b2","contentDetails":{"boundStreamId":"ours"}}]}"#;
    let exchange = ScriptedExchange::answering(vec![
        Ok(reply(200, STREAMS)),
        Ok(reply(200, NO_ITEMS)),
        Ok(reply(200, waiting)),
    ]);
    let port = adapter(Some(session(None, None)), &exchange);
    assert_eq!(prepare(&port, "bbbb-2222"), Ok(()));
    assert_eq!(exchange.sent().len(), 3);

    // A key that is not the account's, or no account: nothing is touched.
    let exchange = ScriptedExchange::answering(vec![Ok(reply(200, STREAMS))]);
    let port = adapter(Some(session(None, None)), &exchange);
    assert_eq!(prepare(&port, "pasted-key"), Ok(()));
    assert_eq!(exchange.sent().len(), 1);
    let exchange = ScriptedExchange::answering(Vec::new());
    assert_eq!(prepare(&adapter(None, &exchange), "bbbb-2222"), Ok(()));
    let twitch = PlatformId::new("twitch");
    let port = adapter(Some(session(Some("client"), None)), &exchange);
    let key = Secret::new("live_1");
    assert_eq!(port.prepare(ID, &twitch, &key, &metadata("", "")), Ok(()));
    assert_eq!(exchange.sent().len(), 0);
}

#[test]
fn a_youtube_broadcast_that_cannot_be_opened_is_told() {
    for replies in [
        vec![Ok(reply(403, ""))],
        vec![Err(ExchangeFailed)],
        vec![
            Ok(reply(200, STREAMS)),
            Ok(reply(200, NO_ITEMS)),
            Ok(reply(200, NO_ITEMS)),
            Ok(reply(400, "{}")),
        ],
    ] {
        let exchange = ScriptedExchange::answering(replies);
        let port = adapter(Some(session(None, None)), &exchange);
        assert_eq!(
            prepare(&port, "bbbb-2222"),
            Err(MetadataError::BroadcastNotOpened)
        );
    }
}

#[test]
fn the_adapter_refuses_before_sending_what_it_cannot_send() {
    let exchange = ScriptedExchange::answering(Vec::new());
    let signed_out = adapter(None, &exchange);
    assert_eq!(
        signed_out.apply(ID, &PlatformId::new("tiktok"), &metadata("x", "")),
        Err(MetadataError::NoApi)
    );
    assert_eq!(
        signed_out.apply(ID, &PlatformId::new("kick"), &metadata("x", "")),
        Err(MetadataError::NotSignedIn)
    );
    let port = adapter(Some(session(Some("client"), Some("1"))), &exchange);
    // Nothing to set is no request at all.
    assert_eq!(
        port.apply(ID, &PlatformId::new("kick"), &StreamMetadata::default()),
        Ok(())
    );
    assert_eq!(
        port.apply(ID, &PlatformId::new("kick"), &metadata("", "abc")),
        Err(MetadataError::Invalid)
    );
    assert_eq!(exchange.sent().len(), 0);
    // A failed exchange reads as an unreachable platform.
    assert_eq!(
        port.apply(ID, &PlatformId::new("kick"), &metadata("x", "")),
        Err(MetadataError::Unreachable)
    );
}

#[test]
fn the_adapter_updates_youtube_after_reading_and_stops_when_the_read_fails() {
    let video = r#"{"items":[{"snippet":{"title":"Old","description":"Keep me","tags":["a"]}}]}"#;
    let exchange = ScriptedExchange::answering(vec![Ok(reply(200, video)), Ok(reply(200, "{}"))]);
    let port = adapter(Some(session(None, Some("vid_1"))), &exchange);
    let youtube = PlatformId::new("youtube");
    assert_eq!(port.apply(ID, &youtube, &metadata("New", "20")), Ok(()));
    let sent = exchange.sent();
    assert_eq!(sent[0].0.method, HttpMethod::Get);
    assert_eq!(sent[1].0.method, HttpMethod::Put);
    assert_eq!(
        sent[1].0.body.as_deref(),
        Some("{\"id\":\"vid_1\",\"snippet\":{\"title\":\"New\",\"categoryId\":\"20\",\"description\":\"Keep me\",\"tags\":[\"a\"]}}")
    );

    // A read refused, or a reply that cannot be read, sends no update.
    for (status, body, error) in [
        (403, "", MetadataError::NotAllowed),
        (200, "{\"items\":[]}", MetadataError::Refused),
        (200, "<html>", MetadataError::Unreachable),
    ] {
        let exchange = ScriptedExchange::answering(vec![Ok(reply(status, body))]);
        let port = adapter(Some(session(None, Some("vid_1"))), &exchange);
        assert_eq!(port.apply(ID, &youtube, &metadata("New", "20")), Err(error));
        assert_eq!(exchange.sent().len(), 1, "{body}");
    }
}

/// Sessions whose token changes once the platform refused it.
#[derive(Default)]
struct Renewed(Mutex<u32>);

impl ProviderSessions for Renewed {
    fn session(&self, _: DestinationId, _: &PlatformId) -> Result<ProviderSession, MetadataError> {
        Ok(ProviderSession {
            access_token: Secret::new(format!("token-{}", self.0.lock().unwrap())),
            ..session(Some("client"), Some("1"))
        })
    }

    fn refused(&self, _: DestinationId, _: &PlatformId) {
        *self.0.lock().unwrap() += 1;
    }
}

#[test]
fn a_refused_token_is_renewed_once_and_the_platform_asked_again() {
    let twitch = PlatformId::new("twitch");
    for (second, comes_to) in [(204, Ok(())), (401, Err(MetadataError::SignInExpired))] {
        let exchange = ScriptedExchange::answering(vec![Ok(reply(401, "")), Ok(reply(second, ""))]);
        let port = HttpProviderMetadata::new(
            Arc::new(Renewed::default()),
            Arc::clone(&exchange) as Arc<dyn HttpExchange>,
            ApiBases::all_at(BASE),
        );
        assert_eq!(port.apply(ID, &twitch, &metadata("One", "")), comes_to);
        let tokens: Vec<String> = exchange.sent().into_iter().map(|(_, t)| t).collect();
        assert_eq!(tokens, ["token-0", "token-1"], "never a third time");
    }
}
