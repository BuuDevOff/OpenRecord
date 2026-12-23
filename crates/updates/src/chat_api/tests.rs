//! The YouTube and Kick chats against an API in this process, on the
//! loopback interface: no platform is contacted.

use std::sync::atomic::AtomicUsize;
use std::sync::{Condvar, Mutex};

use openrecord_application::ports::chat::{ChatProvider, ChatSignIn};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::alert::AlertKind;
use openrecord_domain::chat::{AuthorBadge, ProviderId};
use serde_json::json;

use super::test_api::{Request, TestApi};
use super::*;

const WAIT: Duration = Duration::from_secs(20);

/// An account linked to `Nova` with `scopes`, whose tokens are `token-0`,
/// `token-1`, one more each time the platform refused one.
struct Account {
    scopes: Vec<&'static str>,
    refused: AtomicUsize,
}

impl Account {
    fn with(scopes: &[&'static str]) -> Arc<Self> {
        Arc::new(Self {
            scopes: scopes.to_vec(),
            refused: AtomicUsize::new(0),
        })
    }
}

impl ChatSignIns for Account {
    fn linked(&self, _: &PlatformId, channel: &str, scopes: &[&str]) -> bool {
        channel == "Nova" && scopes.iter().all(|scope| self.scopes.contains(scope))
    }

    fn sign_in(&self, _: &PlatformId, channel: &str) -> Option<ChatSignIn> {
        assert_eq!(channel, "Nova");
        Some(ChatSignIn {
            token: Secret::new(format!("token-{}", self.refused.load(Ordering::SeqCst))),
            client_id: "client".to_owned(),
        })
    }

    fn refused(&self, _: &PlatformId, _: &str) {
        self.refused.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<ChatEvent>>,
    changed: Condvar,
}

impl ChatSink for Recorder {
    fn deliver(&self, event: ChatEvent) {
        self.events.lock().unwrap().push(event);
        self.changed.notify_all();
    }
}

impl Recorder {
    /// The events, once `done` holds for them.
    fn wait(&self, done: impl Fn(&[ChatEvent]) -> bool) -> Vec<ChatEvent> {
        let (events, timeout) = self
            .changed
            .wait_timeout_while(self.events.lock().unwrap(), WAIT, |events| !done(events))
            .unwrap();
        assert!(!timeout.timed_out(), "events so far: {:?}", *events);
        events.clone()
    }

    fn wait_for(&self, wanted: &ChatEvent) -> Vec<ChatEvent> {
        self.wait(|events| events.contains(wanted))
    }
}

fn joined(status: ChatStatus) -> ChatEvent {
    ChatEvent::Status(status)
}

fn texts(events: &[ChatEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Message(message) => Some(message.plain_text()),
            _ => None,
        })
        .collect()
}

/// An error answer as Google's APIs write it.
fn google_error(status: u16, reason: &str) -> (u16, String) {
    let body = json!({ "error": { "code": status, "errors": [{ "reason": reason }] } });
    (status, body.to_string())
}

const LIVE: &str = r#"{"items":[{"snippet":{"liveChatId":"chat/1"}}]}"#;
const PAGE: &str =
    "/youtube/v3/liveChat/messages?liveChatId=chat%2F1&part=id,snippet,authorDetails";

/// A text message of a page.
fn written(id: &str, author: &str, text: &str) -> Value {
    json!({
        "id": id,
        "snippet": {
            "type": "textMessageEvent",
            "publishedAt": "2023-11-14T22:13:20Z",
            "textMessageDetails": { "messageText": text },
        },
        "authorDetails": {
            "channelId": format!("channel-{author}"),
            "displayName": author,
            "profileImageUrl": format!("https://yt3.ggpht.com/{author}"),
            "isChatModerator": true,
        },
    })
}

fn page(items: &[Value], next: &str) -> (u16, String) {
    let page = json!({ "items": items, "nextPageToken": next, "pollingIntervalMillis": 10 });
    (200, page.to_string())
}

#[test]
fn a_youtube_chat_is_read_page_after_page_with_its_alerts() {
    let server = TestApi::start(|request: &Request| match request.path.as_str() {
        path if path.starts_with("/youtube/v3/liveBroadcasts?") => (200, LIVE.to_owned()),
        // What was written before: read, and no alert.
        path if path == PAGE => page(
            &[
                written("m-1", "nova", "hello"),
                json!({ "id": "old", "snippet": { "type": "newSponsorEvent" },
                    "authorDetails": { "displayName": "early" } }),
            ],
            "page 2",
        ),
        path if path == format!("{PAGE}&pageToken=page%202") => page(
            &[
                json!({ "id": "m-2", "snippet": {
                    "type": "superChatEvent",
                    "superChatDetails": { "amountMicros": "5500000", "currency": "EUR",
                        "userComment": "for the coffee" } },
                    "authorDetails": { "displayName": "Luna", "isChatOwner": true } }),
                json!({ "id": "m-3", "snippet": {
                    "type": "memberMilestoneChatEvent",
                    "memberMilestoneChatDetails": { "memberMonth": 7, "userComment": "" } },
                    "authorDetails": { "displayName": "Orion" } }),
                json!({ "id": "m-4", "snippet": {
                    "type": "membershipGiftingEvent",
                    "membershipGiftingDetails": { "giftMembershipsCount": 5 } },
                    "authorDetails": { "displayName": "Vega" } }),
                json!({ "id": "d", "snippet": { "type": "messageDeletedEvent",
                    "messageDeletedDetails": { "deletedMessageId": "m-1" } } }),
                json!({ "id": "b", "snippet": { "type": "userBannedEvent",
                    "userBannedDetails": { "bannedUserDetails": {
                        "channelId": "channel-nova" } } } }),
            ],
            "page-3",
        ),
        _ => page(
            &[json!({ "snippet": { "type": "chatEndedEvent" } })],
            "last",
        ),
    });
    let recorder = Arc::new(Recorder::default());
    let account = Account::with(&YOUTUBE_CHAT_SCOPES[..1]);
    let chat = YouTubeChat::for_tests(server.base(), account);
    assert!(chat.capabilities_in("Nova").write);
    let connection = chat
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait_for(&joined(ChatStatus::NotLive));
    drop(connection);

    assert_eq!(
        events[..2],
        [joined(ChatStatus::Connecting), joined(ChatStatus::Joined)]
    );
    assert_eq!(texts(&events), ["hello", "for the coffee"]);
    let ChatEvent::Message(first) = &events[2] else {
        panic!("a message, not {:?}", events[2]);
    };
    assert_eq!(first.platform().as_str(), "youtube");
    assert_eq!(first.sent_at(), UnixMillis::from_millis(1_700_000_000_000));
    assert_eq!(first.author().display_name(), "nova");
    assert_eq!(first.author().badges(), &[AuthorBadge::Moderator]);
    let avatar = first.author().avatar().expect("its picture");
    assert_eq!(
        avatar.as_str(),
        format!("https://{YOUTUBE_PICTURE_HOST}/nova")
    );
    let alerts: Vec<(String, AlertKind, Option<String>)> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Alert(alert) => Some((
                alert.name().to_owned(),
                *alert.kind(),
                alert.message().map(str::to_owned),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(alerts.len(), 3, "{alerts:?}");
    let AlertKind::Donation { amount } = alerts[0].1 else {
        panic!("a paid message, not {:?}", alerts[0].1);
    };
    assert_eq!(amount.to_string(), "5.50 EUR");
    assert_eq!(
        (alerts[0].0.as_str(), alerts[0].2.as_deref()),
        ("Luna", Some("for the coffee"))
    );
    assert_eq!(
        alerts[1].1,
        AlertKind::Subscription {
            months: 7,
            gifted: false
        }
    );
    assert_eq!(alerts[2].1, AlertKind::GiftedSubscriptions { count: 5 });
    let id = |value: &str| ProviderId::new(value).unwrap();
    assert!(events.contains(&ChatEvent::MessageDeleted(id("m-1"))));
    assert!(events.contains(&ChatEvent::UserCleared(id("channel-nova"))));
    assert!(server
        .requests()
        .iter()
        .all(|request| request.method == "GET" && request.authorization == "Bearer token-0"));
}

#[test]
fn a_message_is_written_to_a_youtube_chat() {
    let server = TestApi::start(|request: &Request| {
        if request.method == "POST" {
            if request.body.contains("again") {
                return google_error(403, "forbidden");
            }
            return (200, "{}".to_owned());
        }
        if request.path.contains("liveBroadcasts") {
            return (200, LIVE.to_owned());
        }
        page(&[], "next")
    });
    let recorder = Arc::new(Recorder::default());
    let mut connection =
        YouTubeChat::for_tests(server.base(), Account::with(&YOUTUBE_CHAT_SCOPES[1..]))
            .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
            .unwrap();
    recorder.wait_for(&joined(ChatStatus::Joined));
    connection.send("a \"quoted\" line").unwrap();
    connection.send("again").unwrap();
    recorder.wait_for(&ChatEvent::NotSent(ChatError::Refused));
    assert_eq!(
        connection.send(&"x".repeat(201)),
        Err(ChatError::TooLong { max: 200 })
    );
    drop(connection);
    let posts: Vec<Request> = server
        .requests()
        .into_iter()
        .filter(|request| request.method == "POST")
        .collect();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].path, "/youtube/v3/liveChat/messages?part=snippet");
    let body: Value = serde_json::from_str(&posts[0].body).unwrap();
    assert_eq!(body["snippet"]["liveChatId"], "chat/1");
    assert_eq!(
        body["snippet"]["textMessageDetails"]["messageText"],
        "a \"quoted\" line"
    );
}

#[test]
fn a_youtube_chat_waits_for_the_stream_and_renews_a_refused_token() {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let server = TestApi::start(move |request: &Request| {
        if request.authorization == "Bearer token-0" {
            return google_error(401, "authError");
        }
        if request.path.contains("liveBroadcasts") {
            return match count.fetch_add(1, Ordering::SeqCst) {
                0 => (200, r#"{"items":[]}"#.to_owned()),
                1 => (500, "oops".to_owned()),
                _ => (200, LIVE.to_owned()),
            };
        }
        page(&[written("m", "nova", "on air")], "next")
    });
    let recorder = Arc::new(Recorder::default());
    let connection = YouTubeChat::for_tests(server.base(), Account::with(&YOUTUBE_CHAT_SCOPES))
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| !texts(events).is_empty());
    drop(connection);
    let cause = ChatError::Network;
    assert_eq!(
        events[..4],
        [
            joined(ChatStatus::Connecting),
            joined(ChatStatus::NotLive),
            joined(ChatStatus::Reconnecting { attempt: 1, cause }),
            joined(ChatStatus::Joined),
        ]
    );
}

/// A failed request is made again from the same page, and a page YouTube
/// does not know any more from the first: no message and no alert is lost,
/// and none comes twice.
#[test]
fn a_youtube_chat_read_again_after_a_failure_shows_each_message_once() {
    use openrecord_application::services::alerts::AlertService;
    use openrecord_application::services::chat::ChatService;
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::source::AlertWidget;

    let joined_member = |id: &str| {
        json!({ "id": id, "snippet": { "type": "newSponsorEvent" },
            "authorDetails": { "displayName": id } })
    };
    let (lost, unknown) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let server = TestApi::start(move |request: &Request| match request.path.as_str() {
        path if path.starts_with("/youtube/v3/liveBroadcasts?") => (200, LIVE.to_owned()),
        PAGE if unknown.load(Ordering::SeqCst) == 0 => page(
            &[written("m-1", "nova", "one"), joined_member("before")],
            "lost",
        ),
        PAGE => page(
            &[
                written("m-1", "nova", "one"),
                joined_member("before"),
                written("m-2", "luna", "two"),
                joined_member("during"),
                written("m-3", "nova", "three"),
                joined_member("after"),
            ],
            "next",
        ),
        path if path.ends_with("&pageToken=lost") => match lost.fetch_add(1, Ordering::SeqCst) {
            0 => (503, String::new()),
            _ => page(
                &[written("m-2", "luna", "two"), joined_member("during")],
                "unknown",
            ),
        },
        path if path.ends_with("&pageToken=unknown") => {
            unknown.fetch_add(1, Ordering::SeqCst);
            google_error(400, "pageTokenInvalid")
        }
        _ => page(&[], "next"),
    });
    let chat = Arc::new(ChatService::default());
    let alerts = Arc::new(AlertService::new());
    chat.send_alerts_to(Arc::clone(&alerts));
    let widget = SourceId::from_raw(1);
    let _drawn = alerts.watch(widget, &AlertWidget::default());
    let youtube = YouTubeChat::for_tests(server.base(), Account::with(&YOUTUBE_CHAT_SCOPES));
    chat.join(&youtube, "Nova").unwrap();
    let shown = || -> Vec<String> {
        chat.view(usize::MAX)
            .entries
            .iter()
            .map(|entry| entry.message().plain_text())
            .collect()
    };
    let deadline = Instant::now() + WAIT;
    while !shown().contains(&"three".to_owned()) {
        assert!(Instant::now() < deadline, "shown so far: {:?}", shown());
        std::thread::sleep(Duration::from_millis(5));
    }
    chat.leave_all();
    assert_eq!(shown(), ["one", "two", "three"]);
    let told: Vec<String> = (0..60)
        .filter_map(|seconds| alerts.shown(widget, Duration::from_secs(seconds)))
        .map(|(card, _)| card.headline)
        .collect();
    let mut told = told;
    told.dedup();
    assert_eq!(told, ["during subscribed", "after subscribed"]);
}

/// The first page of a stream that starts while its chat is waited for
/// holds nothing from before the user came.
#[test]
fn the_first_alerts_of_a_stream_waited_for_are_told() {
    let asked = AtomicUsize::new(0);
    let server = TestApi::start(move |request: &Request| {
        if request.path.contains("liveBroadcasts") {
            return match asked.fetch_add(1, Ordering::SeqCst) {
                0 => (200, r#"{"items":[]}"#.to_owned()),
                _ => (200, LIVE.to_owned()),
            };
        }
        page(
            &[json!({ "id": "s", "snippet": { "type": "newSponsorEvent" },
                "authorDetails": { "displayName": "Luna" } })],
            "next",
        )
    });
    let recorder = Arc::new(Recorder::default());
    let connection = YouTubeChat::for_tests(server.base(), Account::with(&YOUTUBE_CHAT_SCOPES))
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let told = |events: &[ChatEvent]| {
        let alert = |event: &&ChatEvent| matches!(event, ChatEvent::Alert(_));
        events.iter().filter(alert).count()
    };
    recorder.wait(|events| told(events) == 1);
    // The item is on every page here: it is told once.
    let deadline = Instant::now() + WAIT;
    while server.requests().len() < 6 {
        assert!(Instant::now() < deadline, "the chat is not read any more");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(connection);
    assert_eq!(told(&recorder.events.lock().unwrap()), 1);
}

#[test]
fn a_used_up_quota_and_a_missing_right_stop_a_youtube_chat() {
    for (answer, why) in [
        (google_error(403, "quotaExceeded"), ChatError::QuotaUsed),
        (
            google_error(403, "insufficientPermissions"),
            ChatError::Refused,
        ),
        (google_error(401, "authError"), ChatError::NotSignedIn),
    ] {
        let server = TestApi::start(move |_: &Request| answer.clone());
        let recorder = Arc::new(Recorder::default());
        let connection = YouTubeChat::for_tests(server.base(), Account::with(&YOUTUBE_CHAT_SCOPES))
            .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
            .unwrap();
        recorder.wait_for(&joined(ChatStatus::Failed(why)));
        drop(connection);
        let asked = server.requests().len();
        assert!(asked <= 2, "{why:?} is not tried again: {asked}");
    }
}

#[test]
fn a_youtube_chat_needs_an_account_and_is_read_only_with_the_reading_scope() {
    let server = TestApi::start(|_: &Request| (500, String::new()));
    let reader = Account::with(&["https://www.googleapis.com/auth/youtube.readonly"]);
    let chat = YouTubeChat::for_tests(server.base(), reader);
    let capabilities = chat.capabilities_in("Nova");
    assert!(capabilities.read && !capabilities.write);
    assert!(!chat.capabilities_in("someone else").read);

    let recorder = Arc::new(Recorder::default());
    let mut connection = chat
        .join("someone else", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    assert_eq!(
        *recorder.events.lock().unwrap(),
        [joined(ChatStatus::Failed(ChatError::NotSignedIn))]
    );
    assert_eq!(connection.send("hi"), Err(ChatError::NotSignedIn));
    drop(connection);
    assert_eq!(server.requests(), []);
}

#[test]
fn a_message_is_written_to_a_kick_chat_and_shown() {
    let server = TestApi::start(|request: &Request| match request.method.as_str() {
        "GET" => (
            200,
            r#"{"data":[{"broadcaster_user_id":123,"slug":"nova"}],"message":"OK"}"#.to_owned(),
        ),
        _ if request.body.contains("spam") => (
            200,
            r#"{"data":{"is_sent":false,"message_id":""}}"#.to_owned(),
        ),
        _ => (
            200,
            r#"{"data":{"is_sent":true,"message_id":"k-1"},"message":"OK"}"#.to_owned(),
        ),
    });
    let recorder = Arc::new(Recorder::default());
    let chat = KickChat::for_tests(server.base(), Account::with(&KICK_CHAT_SCOPES));
    let capabilities = chat.capabilities_in("Nova");
    assert!(!capabilities.read && capabilities.write);
    assert!(!chat.capabilities_in("someone else").write);
    let mut connection = chat
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    recorder.wait_for(&joined(ChatStatus::Joined));
    connection.send("hello").unwrap();
    let events = recorder.wait(|events| !texts(events).is_empty());
    let Some(ChatEvent::Message(own)) = events.last() else {
        panic!("the message sent, not {events:?}");
    };
    assert_eq!(own.author().display_name(), "Nova");
    assert_eq!(own.author().badges(), &[AuthorBadge::Broadcaster]);
    assert_eq!(own.provider_id().map(ProviderId::as_str), Some("k-1"));
    connection.send("spam").unwrap();
    recorder.wait_for(&ChatEvent::NotSent(ChatError::Refused));
    drop(connection);

    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[0].path, "/public/v1/channels");
    assert_eq!(requests[1].path, "/public/v1/chat");
    assert_eq!(
        serde_json::from_str::<Value>(&requests[1].body).unwrap(),
        json!({ "broadcaster_user_id": 123, "content": "hello", "type": "user" })
    );
}

#[test]
fn the_shipped_adapters_speak_https_to_their_platform_only() {
    let account = Account::with(&[]);
    let youtube = YouTubeChat::new(Arc::clone(&account) as Arc<dyn ChatSignIns>);
    let kick = KickChat::new(account);
    assert_eq!(youtube.platform().as_str(), "youtube");
    assert_eq!(kick.platform().as_str(), "kick");
    assert_eq!(format!("{youtube:?} {kick:?}"), "YouTubeChat KickChat");
    // A plain HTTP address is refused by the client before any connection.
    let server = TestApi::start(|_: &Request| (200, String::new()));
    let api = Api::https(&server.base());
    assert!(api.agent.get(format!("{}/x", api.base)).call().is_err());
    assert_eq!(server.requests(), []);
}

#[test]
fn a_chat_left_during_a_request_does_not_wait_for_it() {
    let server = TestApi::start(|_: &Request| {
        std::thread::sleep(Duration::from_secs(10));
        (200, String::new())
    });
    let connection = KickChat::for_tests(server.base(), Account::with(&KICK_CHAT_SCOPES))
        .join("Nova", Arc::new(Recorder::default()))
        .unwrap();
    let started = Instant::now();
    drop(connection);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn waits_double_up_to_sixty_times_the_first() {
    let first = Duration::from_secs(1);
    let waits: Vec<u64> = (1..=8).map(|n| backoff(first, n).as_secs()).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    assert_eq!(encoded("a b&c=\u{e9}/~"), "a%20b%26c%3D%C3%A9%2F~");
}
