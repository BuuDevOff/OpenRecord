//! The channel of a sign-in over scripted answers: no socket is opened.

use super::super::tests::{reply, ScriptedExchange, BASE};
use super::*;

type Replies = Vec<(u16, &'static str)>;

/// What reading the channel of `platform` gives over `replies`, and the
/// exchange that answered them.
fn read(
    platform: &str,
    replies: Replies,
) -> (
    Result<SignedInChannel, ChannelReadError>,
    Arc<ScriptedExchange>,
) {
    let replies = replies
        .into_iter()
        .map(|(status, body)| Ok(reply(status, body)))
        .collect();
    let exchange = ScriptedExchange::answering(replies);
    let port = HttpPlatformChannels::new(Arc::clone(&exchange) as _, ApiBases::all_at(BASE));
    let read = port.read(&PlatformId::new(platform), &Secret::new("token"), "client1");
    (read, exchange)
}

fn channel(name: &str, server: Option<&str>, key: &str) -> SignedInChannel {
    SignedInChannel {
        name: name.into(),
        server_url: server.map(str::to_owned),
        stream_key: Secret::new(key),
    }
}

const TWITCH_USER: &str =
    r#"{"data":[{"id":"141981764","login":"nova_plays","display_name":"Nova Plays"}]}"#;

#[test]
fn twitch_gives_the_login_and_the_key_for_its_documented_server() {
    let (read, exchange) = read(
        "twitch",
        vec![
            (200, TWITCH_USER),
            (200, r#"{"data":[{"stream_key":"live_141_abc"}]}"#),
        ],
    );
    assert_eq!(read, Ok(channel("nova_plays", None, "live_141_abc")));
    let sent = exchange.sent();
    assert_eq!(
        sent[1].0.url,
        "https://api.example.test/helix/streams/key?broadcaster_id=141981764"
    );
    assert_eq!(sent[1].0.headers, [("Client-Id", "client1".to_owned())]);
}

const YOUTUBE_CHANNEL: &str = r#"{"items":[{"id":"UC1","snippet":{"title":"Nova"}}]}"#;

#[test]
fn youtube_uses_the_stream_of_open_record_and_leaves_the_others() {
    let (read, exchange) = read(
        "youtube",
        vec![
            (200, YOUTUBE_CHANNEL),
            (
                200,
                r#"{"items":[
                {"id":"a","snippet":{"title":"Default stream key"},"cdn":{"ingestionInfo":
                  {"streamName":"aaaa","rtmpsIngestionAddress":"rtmps://a.test/live2"}}},
                {"id":"b","snippet":{"title":"Open Record"},"cdn":{"ingestionInfo":
                  {"streamName":"bbbb","rtmpsIngestionAddress":"rtmps://b.test/live2"}}}]}"#,
            ),
        ],
    );
    assert_eq!(
        read,
        Ok(channel("Nova", Some("rtmps://b.test/live2"), "bbbb"))
    );
    assert_eq!(exchange.sent().len(), 2);
}

#[test]
fn youtube_creates_the_stream_of_open_record_the_first_time() {
    let (read, exchange) = read(
        "youtube",
        vec![
            (200, YOUTUBE_CHANNEL),
            (200, r#"{"items":[]}"#),
            (
                200,
                r#"{"id":"c","snippet":{"title":"Open Record"},"cdn":{"ingestionInfo":
                {"streamName":"cccc","rtmpsIngestionAddress":"rtmps://c.test/live2"}}}"#,
            ),
        ],
    );
    assert_eq!(
        read,
        Ok(channel("Nova", Some("rtmps://c.test/live2"), "cccc"))
    );
    let created = &exchange.sent()[2].0;
    assert_eq!(created.method, HttpMethod::Post);
    assert_eq!(
        created.body.as_deref(),
        Some(
            r#"{"snippet":{"title":"Open Record"},"cdn":{"ingestionType":"rtmp","resolution":"variable","frameRate":"variable"}}"#
        )
    );
}

#[test]
fn kick_gives_the_slug_its_server_and_its_key() {
    let (read, _) = read(
        "kick",
        vec![(
            200,
            r#"{"data":[{"slug":"nova","stream":{"key":"sk_1",
                "url":"rtmps://fa7.global-contribute.live-video.net"}}]}"#,
        )],
    );
    let server = "rtmps://fa7.global-contribute.live-video.net/app/";
    assert_eq!(read, Ok(channel("nova", Some(server), "sk_1")));
    for (given, kept) in [
        (server, server),
        (
            "fa7.global-contribute.live-video.net:443",
            "rtmps://fa7.global-contribute.live-video.net:443/app/",
        ),
        ("rtmps://ingest.example.test", "rtmps://ingest.example.test"),
        (
            "rtmps://ingest.example.test/live",
            "rtmps://ingest.example.test/live",
        ),
    ] {
        assert_eq!(kick_server(given), kept);
    }
}

#[test]
fn an_account_that_cannot_stream_says_why() {
    let cases: Vec<(&str, Replies, ChannelReadError)> = vec![
        ("twitch", vec![(401, "")], ChannelReadError::SignInRefused),
        (
            "twitch",
            vec![(200, TWITCH_USER), (403, "")],
            ChannelReadError::NotAllowed,
        ),
        ("twitch", vec![(200, "{}")], ChannelReadError::Unreachable),
        (
            "youtube",
            vec![(200, r#"{"pageInfo":{}}"#)],
            ChannelReadError::NoChannel,
        ),
        (
            "youtube",
            vec![(200, YOUTUBE_CHANNEL), (403, "")],
            ChannelReadError::NotAllowed,
        ),
        ("youtube", vec![(429, "")], ChannelReadError::RateLimited),
        (
            "kick",
            vec![(200, r#"{"data":[]}"#)],
            ChannelReadError::NoChannel,
        ),
        (
            "kick",
            vec![(
                200,
                r#"{"data":[{"slug":"nova","stream":{"key":"","url":""}}]}"#,
            )],
            ChannelReadError::NotAllowed,
        ),
        ("kick", vec![(500, "")], ChannelReadError::Unreachable),
        ("tiktok", Vec::new(), ChannelReadError::NoApi),
    ];
    for (platform, replies, why) in cases {
        assert_eq!(read(platform, replies).0, Err(why), "{platform}");
    }
}

#[test]
fn debug_output_shows_neither_the_key_nor_the_server() {
    let printed = format!("{:?}", channel("nova", Some("rtmps://x.test"), "sk_1"));
    for hidden in ["nova", "x.test", "sk_1"] {
        assert!(!printed.contains(hidden), "{printed}");
    }
}
