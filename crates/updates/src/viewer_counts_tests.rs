use openrecord_application::ports::chat::{ChatSignIn, NoSignIns};
use openrecord_application::ports::destinations::Secret;

use super::*;
use crate::chat_api::test_api::{Request, TestApi};

struct SignedIn;

impl ChatSignIns for SignedIn {
    fn linked(&self, _: &PlatformId, _: &str, _: &[&str]) -> bool {
        true
    }

    fn sign_in(&self, _: &PlatformId, _: &str) -> Option<ChatSignIn> {
        Some(ChatSignIn {
            token: Secret::new("token"),
            client_id: "client".into(),
        })
    }

    fn refused(&self, _: &PlatformId, _: &str) {}
}

/// The number of `platform` when its API answers `answer`, and the paths it
/// was asked.
fn asked(
    platform: &str,
    answer: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
) -> (Viewers, Vec<String>) {
    let server = TestApi::start(move |request: &Request| answer(&request.path));
    let counts = PlatformViewerCounts::for_tests(&server.base(), Arc::new(SignedIn));
    let viewers = counts.count(&PlatformId::new(platform), "Nova Live");
    let requests = server.requests();
    assert!(requests
        .iter()
        .all(|request| request.method == "GET" && request.authorization == "Bearer token"));
    let paths = requests.into_iter().map(|request| request.path);
    (viewers, paths.collect())
}

fn says(body: &'static str) -> impl Fn(&str) -> (u16, String) + Send + Sync + 'static {
    move |_| (200, body.to_owned())
}

#[test]
fn twitch_tells_the_viewers_of_a_channel_on_air() {
    let (viewers, paths) = asked("twitch", says(r#"{"data":[{"viewer_count":78365}]}"#));
    assert_eq!(viewers, Viewers::Live(78_365));
    assert_eq!(paths, ["/helix/streams?user_login=nova%20live"]);
    assert_eq!(asked("twitch", says(r#"{"data":[]}"#)).0, Viewers::Offline);
    assert_eq!(asked("twitch", says("{}")).0, Viewers::Unknown);
}

#[test]
fn youtube_tells_the_viewers_of_the_stream_on_air_unless_hidden() {
    let answer = |details: &'static str| {
        move |path: &str| {
            if path.starts_with("/youtube/v3/liveBroadcasts?") {
                (200, r#"{"items":[{"id":"video 1"}]}"#.to_owned())
            } else {
                assert_eq!(
                    path,
                    "/youtube/v3/videos?part=liveStreamingDetails&id=video%201"
                );
                (200, details.to_owned())
            }
        }
    };
    let told = answer(r#"{"items":[{"liveStreamingDetails":{"concurrentViewers":"42"}}]}"#);
    assert_eq!(asked("youtube", told).0, Viewers::Live(42));
    let hidden = answer(r#"{"items":[{"liveStreamingDetails":{}}]}"#);
    assert_eq!(asked("youtube", hidden).0, Viewers::Unknown);
    let (viewers, paths) = asked("youtube", says(r#"{"items":[]}"#));
    assert_eq!((viewers, paths.len()), (Viewers::Offline, 1));
}

#[test]
fn kick_tells_the_viewers_of_the_accounts_channel() {
    let live = r#"{"data":[{"stream":{"is_live":true,"viewer_count":7}}]}"#;
    assert_eq!(asked("kick", says(live)).0, Viewers::Live(7));
    let off = r#"{"data":[{"stream":{"is_live":false,"viewer_count":0}}]}"#;
    assert_eq!(asked("kick", says(off)).0, Viewers::Offline);
}

#[test]
fn a_refusal_another_platform_or_no_account_is_not_known() {
    let refused = |_: &str| (403, String::new());
    assert_eq!(asked("twitch", refused).0, Viewers::Unknown);
    let (viewers, paths) = asked("tiktok", says("{}"));
    assert_eq!((viewers, paths.len()), (Viewers::Unknown, 0));
    let server = TestApi::start(|_: &Request| (200, "{}".to_owned()));
    let counts = PlatformViewerCounts::for_tests(&server.base(), Arc::new(NoSignIns));
    let twitch = PlatformId::new("twitch");
    assert_eq!(counts.count(&twitch, "nova"), Viewers::Unknown);
    assert_eq!(server.requests(), []);
}

const BROADCASTS: &str =
    "/youtube/v3/liveBroadcasts?part=id&broadcastStatus=active&broadcastType=all";

/// The path that asks for the viewers of `videos`.
fn videos(videos: &str) -> String {
    format!("/youtube/v3/videos?part=liveStreamingDetails&id={videos}")
}

#[test]
fn every_youtube_stream_on_air_is_added_up_in_one_question() {
    let (viewers, paths) = asked("youtube", |path: &str| {
        let answer = if path.starts_with("/youtube/v3/liveBroadcasts?") {
            r#"{"items":[{"id":"wide"},{"id":"tall"}]}"#
        } else {
            r#"{"items":[{"liveStreamingDetails":{"concurrentViewers":"10"}},
                {"liveStreamingDetails":{"concurrentViewers":"900"}}]}"#
        };
        (200, answer.to_owned())
    });
    assert_eq!(viewers, Viewers::Live(910));
    assert_eq!(paths, [BROADCASTS.to_owned(), videos("tall,wide")]);
}

#[test]
fn youtube_streams_are_named_again_only_when_one_is_over() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let over = Arc::new(AtomicBool::new(false));
    let ended = Arc::clone(&over);
    let server = TestApi::start(move |request: &Request| {
        let ended = ended.load(Ordering::SeqCst);
        let answer = match request.path.as_str() {
            path if path.contains("liveBroadcasts") && ended => r#"{"items":[]}"#,
            path if path.contains("liveBroadcasts") => r#"{"items":[{"id":"one"}]}"#,
            _ if ended => {
                r#"{"items":[{"liveStreamingDetails":{"actualEndTime":"2026-12-30T20:00:00Z"}}]}"#
            }
            _ => r#"{"items":[{"liveStreamingDetails":{"concurrentViewers":"4"}}]}"#,
        };
        (200, answer.to_owned())
    });
    let counts = PlatformViewerCounts::for_tests(&server.base(), Arc::new(SignedIn));
    let youtube = PlatformId::new("youtube");
    for _ in 0..5 {
        assert_eq!(counts.count(&youtube, "Nova"), Viewers::Live(4));
    }
    over.store(true, Ordering::SeqCst);
    assert_eq!(counts.count(&youtube, "Nova"), Viewers::Offline);
    let paths: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    let (named, count) = (BROADCASTS.to_owned(), videos("one"));
    let mut expected = vec![named.clone(), count.clone(), named.clone(), count.clone()];
    expected.extend([count.clone(), count.clone(), count.clone(), count, named]);
    assert_eq!(paths, expected);
}
