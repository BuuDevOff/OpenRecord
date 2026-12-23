//! YouTube: a channel's live chat, polled, and written to, with the
//! account linked to it (to be checked by the owner against
//! <https://developers.google.com/youtube/v3/live/docs/liveChatMessages>
//! and <https://developers.google.com/youtube/v3/live/docs/liveBroadcasts>).
//!
//! `GET /youtube/v3/liveBroadcasts?part=snippet&broadcastStatus=active`
//! lists the signed-in channel's stream on air, whose
//! `snippet.liveChatId` names its chat; before the stream starts there is
//! none, and it is looked for again every minute. Then
//! `GET /youtube/v3/liveChat/messages` gives the messages of the last
//! minutes and a `nextPageToken`; each following page holds the ones since
//! the page before, asked for no sooner than the `pollingIntervalMillis`
//! YouTube gives and than [`MIN_POLL`], as each page costs some of the
//! app's daily quota. `POST /youtube/v3/liveChat/messages` writes one;
//! it comes back with the next page.
//!
//! A Super Chat, a Super Sticker, a new or a renewed membership and gifted
//! memberships are alerts, except on the first page of a stream already on
//! air when the chat was joined: it holds what happened before. A request
//! that fails is made again from the same page, so that nothing written
//! meanwhile is lost ([`Reading`]).
//!
//! Reading needs one of [`YOUTUBE_CHAT_SCOPES`] or
//! `youtube.readonly`; writing one of [`YOUTUBE_CHAT_SCOPES`].

use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSignIns, ChatSink,
    ChatStatus,
};
use openrecord_domain::alert::{AlertEvent, AlertKind, Money};
use openrecord_domain::chat::{
    AuthorBadge, ChatAuthor, ChatMessage, ImageRef, ProviderId, RateLimit, Segment, UnixMillis,
};
use openrecord_domain::platform::PlatformId;
use serde_json::{json, Value};

use super::{backoff, encoded, now_millis, start, Api, Joining, Session, Trouble};

const PLATFORM: &str = "youtube";

/// The scopes that let an app write to a live chat: either is enough.
pub const YOUTUBE_CHAT_SCOPES: [&str; 2] = [
    "https://www.googleapis.com/auth/youtube.force-ssl",
    "https://www.googleapis.com/auth/youtube",
];

/// The scope that lets an app read a live chat only.
const READ_SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";

/// The host of the authors' pictures.
pub const YOUTUBE_PICTURE_HOST: &str = "yt3.ggpht.com";

/// Most characters of one message.
const MAX_CHARS: usize = 200;

/// Shortest wait between two pages.
pub(super) const MIN_POLL: Duration = Duration::from_secs(5);

/// Longest wait between two pages, whatever the answer asks for.
const MAX_POLL: Duration = Duration::from_secs(60);

/// YouTube documents no rate for this; the app keeps to 10 in 30 seconds.
const WRITER: ChatCapabilities = ChatCapabilities {
    read: true,
    write: true,
    max_outgoing_chars: MAX_CHARS,
    rate_limit: RateLimit::new(
        match NonZeroU32::new(10) {
            Some(messages) => messages,
            None => NonZeroU32::MIN,
        },
        Duration::from_secs(30),
    ),
};

/// The waits of a joined chat.
#[derive(Debug, Clone, Copy)]
struct Waits {
    /// Before looking for the stream again.
    not_live: Duration,
    /// Between two pages, at least.
    poll: Duration,
    /// After a first failure.
    retry: Duration,
}

/// YouTube's live chat, with the linked account.
pub struct YouTubeChat {
    api: Api,
    sign_ins: Arc<dyn ChatSignIns>,
    waits: Waits,
}

impl fmt::Debug for YouTubeChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("YouTubeChat")
    }
}

impl YouTubeChat {
    /// YouTube's live chat with the accounts of `sign_ins`.
    #[must_use]
    pub fn new(sign_ins: Arc<dyn ChatSignIns>) -> Self {
        Self {
            api: Api::https("https://www.googleapis.com"),
            sign_ins,
            waits: Waits {
                not_live: Duration::from_secs(60),
                poll: MIN_POLL,
                retry: Duration::from_secs(1),
            },
        }
    }

    #[cfg(test)]
    pub(super) fn for_tests(base: String, sign_ins: Arc<dyn ChatSignIns>) -> Self {
        Self {
            api: Api::plain_http_for_tests(base),
            sign_ins,
            waits: Waits {
                not_live: Duration::from_millis(20),
                poll: Duration::from_millis(20),
                retry: Duration::from_millis(10),
            },
        }
    }
}

impl ChatProvider for YouTubeChat {
    fn platform(&self) -> PlatformId {
        PlatformId::new(PLATFORM)
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn capabilities_in(&self, channel: &str) -> ChatCapabilities {
        let platform = self.platform();
        let linked = |scope| self.sign_ins.linked(&platform, channel, &[scope]);
        if YOUTUBE_CHAT_SCOPES.into_iter().any(linked) {
            WRITER
        } else {
            ChatCapabilities {
                read: linked(READ_SCOPE),
                ..ChatCapabilities::read_only()
            }
        }
    }

    fn join(
        &self,
        channel: &str,
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        if channel.trim().is_empty() {
            return Err(ChatError::InvalidChannel);
        }
        let capabilities = self.capabilities_in(channel);
        if !capabilities.read {
            return Ok(super::signed_out(sink.as_ref()));
        }
        let waits = self.waits;
        start(
            Joining {
                api: &self.api,
                sign_ins: &self.sign_ins,
                platform: self.platform(),
                channel,
                sink,
                writes: capabilities.write.then_some(MAX_CHARS),
                name: "youtube-chat",
            },
            move |session| run(session, waits),
        )
    }
}

/// Most paid messages and memberships remembered as told.
const MAX_TOLD: usize = 500;

/// Where one live chat was read to, kept while its requests fail.
struct Reading {
    /// The chat's identifier.
    chat: String,
    /// The page to ask for next; `None` for the first.
    page: Option<String>,
    /// Whether the first page tells alerts: the stream started while the
    /// chat was already waited for.
    from_start: bool,
    /// The identifiers of the items whose alert was told or left out, in
    /// case a page gives them again.
    told: VecDeque<String>,
}

impl Reading {
    fn new(chat: String, from_start: bool) -> Self {
        Self {
            chat,
            page: None,
            from_start,
            told: VecDeque::new(),
        }
    }

    /// Whether `item`, whose alert is about to be told, is a new one.
    fn is_new(&mut self, item: &Value) -> bool {
        let Some(id) = item["id"].as_str().filter(|id| !id.is_empty()) else {
            return true;
        };
        if self.told.iter().any(|told| told == id) {
            return false;
        }
        if self.told.len() == MAX_TOLD {
            self.told.pop_front();
        }
        self.told.push_back(id.to_owned());
        true
    }
}

/// How reading one live chat ended.
enum Ended {
    /// The chat was left.
    Left,
    /// The stream is over.
    StreamOver,
    /// It failed.
    Failed(Trouble),
}

fn run(session: &Session, waits: Waits) {
    session.status(ChatStatus::Connecting);
    let mut attempt = 0u32;
    let mut reading: Option<Reading> = None;
    let mut waited = false;
    while !session.stopped() {
        let ended = match live_chat(session) {
            Ok(Some(chat)) => {
                let reading = match reading.take().filter(|reading| reading.chat == chat) {
                    Some(same) => reading.insert(same),
                    None => reading.insert(Reading::new(chat, waited)),
                };
                read(session, reading, waits, &mut attempt)
            }
            Ok(None) => Ended::StreamOver,
            Err(trouble) => Ended::Failed(trouble),
        };
        match ended {
            Ended::Left => return,
            Ended::StreamOver => {
                attempt = 0;
                waited = true;
                session.status(ChatStatus::NotLive);
                if !session.wait_refusing(waits.not_live, ChatError::NotJoined) {
                    return;
                }
            }
            Ended::Failed(trouble) if trouble.passes() => {
                attempt = attempt.saturating_add(1);
                let cause = trouble.error();
                session.status(ChatStatus::Reconnecting { attempt, cause });
                if !session.wait_refusing(backoff(waits.retry, attempt), cause) {
                    return;
                }
            }
            Ended::Failed(trouble) => {
                session.status(ChatStatus::Failed(trouble.error()));
                return;
            }
        }
    }
}

/// The chat of the signed-in channel's stream on air, if it has one.
fn live_chat(session: &Session) -> Result<Option<String>, Trouble> {
    let answer = session
        .get("/youtube/v3/liveBroadcasts?part=snippet&broadcastStatus=active&broadcastType=all")?;
    let items = answer["items"].as_array().ok_or(Trouble::Protocol)?;
    Ok(items
        .iter()
        .find_map(|item| item["snippet"]["liveChatId"].as_str())
        .map(str::to_owned))
}

/// Read a chat page after page from where `reading` is, and write to it,
/// until it is left or ends.
fn read(session: &Session, reading: &mut Reading, waits: Waits, attempt: &mut u32) -> Ended {
    let mut joined = false;
    loop {
        let mut path = format!(
            "/youtube/v3/liveChat/messages?liveChatId={}&part=id,snippet,authorDetails",
            encoded(&reading.chat)
        );
        if let Some(token) = &reading.page {
            path.push_str("&pageToken=");
            path.push_str(&encoded(token));
        }
        let answer = match session.get(&path) {
            Ok(answer) => answer,
            Err(Trouble::Status(_, reason))
                if matches!(
                    reason.as_str(),
                    "liveChatEnded" | "liveChatNotFound" | "liveChatDisabled"
                ) =>
            {
                return Ended::StreamOver;
            }
            // The page is not known any more: from the last minutes again.
            Err(Trouble::Status(400 | 404, _)) if reading.page.is_some() => {
                reading.page = None;
                reading.from_start = true;
                continue;
            }
            Err(trouble) => return Ended::Failed(trouble),
        };
        let Some(items) = answer["items"].as_array() else {
            return Ended::Failed(Trouble::Protocol);
        };
        *attempt = 0;
        if !std::mem::replace(&mut joined, true) {
            session.status(ChatStatus::Joined);
        }
        let tells = reading.page.is_some() || reading.from_start;
        let mut over = !answer["offlineAt"].is_null();
        for item in items {
            over |= item["snippet"]["type"] == "chatEndedEvent";
            for event in events(item) {
                let told = matches!(event, ChatEvent::Alert(_));
                if !told || (reading.is_new(item) && tells) {
                    session.sink.deliver(event);
                }
            }
        }
        if over {
            return Ended::StreamOver;
        }
        let Some(next) = answer["nextPageToken"].as_str() else {
            return Ended::Failed(Trouble::Protocol);
        };
        reading.page = Some(next.to_owned());
        let asked = Duration::from_millis(answer["pollingIntervalMillis"].as_u64().unwrap_or(0));
        let wait = asked.clamp(waits.poll, MAX_POLL);
        if !session.wait(wait, |text| {
            if let Err(trouble) = write(session, &reading.chat, text) {
                session.sink.deliver(ChatEvent::NotSent(trouble.error()));
            }
        }) {
            return Ended::Left;
        }
    }
}

/// Write `text` to `chat`.
fn write(session: &Session, chat: &str, text: &str) -> Result<(), Trouble> {
    session
        .post(
            "/youtube/v3/liveChat/messages?part=snippet",
            &json!({ "snippet": {
                "liveChatId": chat,
                "type": "textMessageEvent",
                "textMessageDetails": { "messageText": text },
            } }),
        )
        .map(drop)
}

/// What one item of a page stands for: a message, an alert, or both.
fn events(item: &Value) -> Vec<ChatEvent> {
    let snippet = &item["snippet"];
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let (written, kind) = match snippet["type"].as_str().unwrap_or_default() {
        "textMessageEvent" => (text(&snippet["textMessageDetails"]["messageText"]), None),
        "superChatEvent" => {
            let details = &snippet["superChatDetails"];
            (text(&details["userComment"]), paid(details))
        }
        "superStickerEvent" => (String::new(), paid(&snippet["superStickerDetails"])),
        "newSponsorEvent" => (String::new(), Some(membership(1))),
        "memberMilestoneChatEvent" => {
            let details = &snippet["memberMilestoneChatDetails"];
            let months = count(&details["memberMonth"]).max(1);
            (text(&details["userComment"]), Some(membership(months)))
        }
        "membershipGiftingEvent" => {
            let details = &snippet["membershipGiftingDetails"];
            let count = count(&details["giftMembershipsCount"]).max(1);
            (
                String::new(),
                Some(AlertKind::GiftedSubscriptions { count }),
            )
        }
        "messageDeletedEvent" => {
            return id(&snippet["messageDeletedDetails"]["deletedMessageId"])
                .map(ChatEvent::MessageDeleted)
                .into_iter()
                .collect();
        }
        "userBannedEvent" => {
            return id(&snippet["userBannedDetails"]["bannedUserDetails"]["channelId"])
                .map(ChatEvent::UserCleared)
                .into_iter()
                .collect();
        }
        _ => return Vec::new(),
    };
    let author = &item["authorDetails"];
    let name = author["displayName"].as_str().unwrap_or_default().trim();
    let at = snippet["publishedAt"]
        .as_str()
        .and_then(rfc3339_millis)
        .map_or_else(now_millis, UnixMillis::from_millis);
    let mut events = Vec::with_capacity(2);
    if !written.is_empty() {
        let mut message = ChatMessage::new(
            PlatformId::new(PLATFORM),
            at,
            author_of(author, name),
            [Segment::Text(written.clone())],
        );
        if let Some(id) = id(&item["id"]) {
            message = message.with_provider_id(id);
        }
        events.push(ChatEvent::Message(message));
    }
    if let Some(kind) = kind {
        let alert = AlertEvent::new(PlatformId::new(PLATFORM), kind, name, at)
            .with_ids(id(&item["id"]), id(&author["channelId"]));
        events.push(ChatEvent::Alert(alert.with_message(&written)));
    }
    events
}

fn author_of(details: &Value, name: &str) -> ChatAuthor {
    let badges = [
        ("isChatOwner", AuthorBadge::Broadcaster),
        ("isChatModerator", AuthorBadge::Moderator),
        ("isChatSponsor", AuthorBadge::Subscriber),
        ("isVerified", AuthorBadge::Verified),
    ]
    .into_iter()
    .filter(|(field, _)| details[*field].as_bool() == Some(true))
    .map(|(_, badge)| badge);
    let mut author = ChatAuthor::new(name).with_badges(badges);
    if let Some(id) = id(&details["channelId"]) {
        author = author.with_id(id);
    }
    if let Some(avatar) = details["profileImageUrl"].as_str().and_then(ImageRef::new) {
        author = author.with_avatar(avatar);
    }
    author
}

const fn membership(months: u32) -> AlertKind {
    AlertKind::Subscription {
        months,
        gifted: false,
    }
}

/// The alert of a paid message: its amount comes in millionths of the
/// currency.
fn paid(details: &Value) -> Option<AlertKind> {
    // The currencies without a smaller unit (ISO 4217) YouTube takes.
    const WHOLE: [&str; 6] = ["CLP", "ISK", "JPY", "KRW", "PYG", "VND"];
    let micros = number(&details["amountMicros"])?;
    let currency = details["currency"].as_str()?;
    let (minor, exponent) = if WHOLE.contains(&currency) {
        (micros / 1_000_000, 0)
    } else {
        (micros / 10_000, 2)
    };
    let amount = Money::new(minor, exponent, currency).ok()?;
    Some(AlertKind::Donation { amount })
}

/// A number, which the API writes as one or, past 32 bits, as a string.
fn number(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn count(value: &Value) -> u32 {
    number(value)
        .and_then(|count| u32::try_from(count).ok())
        .unwrap_or(0)
}

fn id(value: &Value) -> Option<ProviderId> {
    value.as_str().and_then(ProviderId::new)
}

/// An RFC 3339 time in milliseconds since the Unix epoch; `None` when it is
/// not one.
fn rfc3339_millis(text: &str) -> Option<i64> {
    let digits = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let bytes = text.as_bytes();
    let sign = |at: usize, wanted: u8| bytes.get(at).is_some_and(|&b| b == wanted);
    if !(sign(4, b'-') && sign(7, b'-') && sign(13, b':') && sign(16, b':')) {
        return None;
    }
    if !matches!(bytes.get(10), Some(b'T' | b't' | b' ')) {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let (hour, minute, second) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = text.get(19..)?;
    let mut millis = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let end = fraction
            .bytes()
            .position(|b| !b.is_ascii_digit())
            .unwrap_or(fraction.len());
        let (number, tail) = fraction.split_at(end);
        if number.is_empty() {
            return None;
        }
        for place in 0..3 {
            let digit = number.as_bytes().get(place).map_or(0, |b| b - b'0');
            millis = millis * 10 + i64::from(digit);
        }
        rest = tail;
    }
    let offset = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first()? {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (hours, minutes) = rest.get(1..)?.split_once(':')?;
            if hours.len() != 2 || minutes.len() != 2 {
                return None;
            }
            sign * (hours.parse::<i64>().ok()? * 60 + minutes.parse::<i64>().ok()?)
        }
    };
    // Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset * 60;
    Some(seconds * 1000 + millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_rfc_3339_writes_them() {
        assert_eq!(rfc3339_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            rfc3339_millis("2023-11-14T22:13:20.123456Z"),
            Some(1_700_000_000_123)
        );
        assert_eq!(
            rfc3339_millis("2023-11-15T00:13:20.5+02:00"),
            Some(1_700_000_000_500)
        );
        assert_eq!(
            rfc3339_millis("2024-02-29T00:00:00-00:30"),
            Some(1_709_166_600_000)
        );
        for bad in [
            "",
            "yesterday",
            "2023-13-01T00:00:00Z",
            "2023-11-14T25:00:00Z",
            "2023-11-14T22:13:20",
            "2023-11-14T22:13:20.Z",
            "2023-11-14T22:13:20+2",
            "2023-11-14T22:13:20+0a:00",
            "\u{e9}023-11-14T22:13:20Z",
            "2023-1\u{e9}-14T22:13:20Z",
        ] {
            assert_eq!(rfc3339_millis(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn hostile_items_give_nothing_or_stay_data() {
        for item in [
            json!(null),
            json!([]),
            json!({ "snippet": 3 }),
            json!({ "snippet": { "type": "superChatEvent" } }),
            json!({ "snippet": { "type": "superChatEvent",
                "superChatDetails": { "amountMicros": -5, "currency": "EUR" } } }),
            json!({ "snippet": { "type": "superChatEvent",
                "superChatDetails": { "amountMicros": "5000000", "currency": "euro" } } }),
            json!({ "snippet": { "type": "messageDeletedEvent" } }),
            json!({ "snippet": { "type": "userBannedEvent", "userBannedDetails": [] } }),
            json!({ "snippet": { "type": "textMessageEvent" } }),
        ] {
            assert_eq!(events(&item), [], "{item}");
        }
    }

    /// Randomized items (`docs/security/fuzzing.md`): what an item says is
    /// read or left out, never a panic or a hang.
    #[test]
    fn fuzz_the_items_of_a_page() {
        let author = json!({ "channelId": "UC1", "displayName": "Ana", "isChatOwner": true,
            "isVerified": false, "profileImageUrl": "https://yt3.ggpht.com/a" });
        let seeds: Vec<Vec<u8>> = [
            json!({ "type": "textMessageEvent", "publishedAt": "2023-11-14T22:13:20.12+01:00",
                "textMessageDetails": { "messageText": "hello" } }),
            json!({ "type": "superChatEvent", "publishedAt": "2023-11-14T22:13:20Z",
                "superChatDetails": { "amountMicros": "5000000", "currency": "EUR",
                    "userComment": "thanks" } }),
            json!({ "type": "memberMilestoneChatEvent",
                "memberMilestoneChatDetails": { "memberMonth": 7, "userComment": "again" } }),
            json!({ "type": "membershipGiftingEvent",
                "membershipGiftingDetails": { "giftMembershipsCount": 5 } }),
            json!({ "type": "messageDeletedEvent",
                "messageDeletedDetails": { "deletedMessageId": "m1" } }),
            json!({ "type": "userBannedEvent",
                "userBannedDetails": { "bannedUserDetails": { "channelId": "UC2" } } }),
        ]
        .into_iter()
        .map(|snippet| {
            let item = json!({ "id": "m0", "snippet": snippet, "authorDetails": author });
            assert!(!events(&item).is_empty(), "{item}");
            serde_json::to_vec(&item).expect("an item")
        })
        .collect();
        crate::fuzz_tests::json::check("youtube chat items", seeds, 4000, |input| {
            if let Ok(item) = serde_json::from_slice::<Value>(input) {
                assert!(events(&item).len() <= 2, "a message and its alert");
            }
        });
        let times = ["2023-11-14T22:13:20.123456Z", "2024-02-29T00:00:00-00:30"];
        let seeds = times.map(|time| time.as_bytes().to_vec()).to_vec();
        crate::fuzz_tests::harness::check("youtube chat times", seeds, 4000, |input| {
            let _ = rfc3339_millis(&String::from_utf8_lossy(input));
        });
    }
}
