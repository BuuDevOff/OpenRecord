//! Twitch chat lines as chat events.
//!
//! With the `twitch.tv/tags` and `twitch.tv/commands` capabilities, Twitch
//! sends a chat message as `PRIVMSG` with tags (`id`, `user-id`,
//! `display-name`, `color`, `badges`, `emotes`, `tmi-sent-ts`), a
//! moderator's deletion of one message as `CLEARMSG` (tag
//! `target-msg-id`), a timeout or ban as `CLEARCHAT #channel :login`
//! (tag `target-user-id`), and a cleared chat as `CLEARCHAT #channel`
//! with no user. A `USERNOTICE` (a renewed subscription, an announcement)
//! that carries what its author wrote is a message too; the alert it may
//! stand for is `super::twitch_alerts`'s.
//!
//! The `emotes` tag reads `id:start-end,start-end/id:start-end`, the
//! positions counting characters (Unicode code points) of the message
//! text from 0, both ends included. A `/me` message arrives wrapped as
//! `\x01ACTION text\x01`; the wrapper is removed and the positions are
//! taken in the text without it. Each emote segment references its
//! picture on Twitch's emote server by the emote's identifier
//! ([`emote_picture`]); the picture is read only once the user turned
//! emote pictures on (ADR-0280).
//!
//! These formats follow Twitch's IRC documentation as the author knew it;
//! the pages were not read for this change (see
//! `docs/accounts/chat-providers.md`).

use openrecord_application::ports::chat::ChatEvent;
use openrecord_domain::chat::{
    AuthorBadge, ChatAuthor, ChatMessage, ImageRef, ProviderId, Segment, UnixMillis,
};
use openrecord_domain::platform::PlatformId;

use super::irc::IrcMessage;

/// The platform of every event.
pub(crate) const TWITCH: &str = "twitch";

/// Most emote ranges read from one message; the rest are left as text.
const MAX_EMOTE_RANGES: usize = 200;

/// The host of Twitch's emote pictures: the one host the chat pictures
/// are read from for Twitch (ADR-0280).
pub const TWITCH_PICTURE_HOST: &str = "static-cdn.jtvnw.net";

/// Longest emote identifier turned into a picture reference.
const MAX_EMOTE_ID_BYTES: usize = 64;

/// The reference of the picture of the emote `id`: the static (not
/// animated) PNG, for a dark background, at the smallest size (28
/// pixels). `None` when `id` is not made of ASCII letters, digits and
/// `_` only, so a hostile tag cannot change the path or the host. The
/// address follows Twitch's documented emote CDN as the author knew it;
/// it was not checked against Twitch's pages for this change.
pub(crate) fn emote_picture(id: &str) -> Option<ImageRef> {
    let valid = !id.is_empty()
        && id.len() <= MAX_EMOTE_ID_BYTES
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    valid
        .then(|| {
            ImageRef::new(format!(
                "https://{TWITCH_PICTURE_HOST}/emoticons/v2/{id}/static/dark/1.0"
            ))
        })
        .flatten()
}

/// The event a line stands for, if any. `received_at` stamps a message
/// whose `tmi-sent-ts` tag is missing or not a number.
pub(crate) fn event_for(line: &IrcMessage<'_>, received_at: UnixMillis) -> Option<ChatEvent> {
    match line.command {
        "PRIVMSG" => message(line, received_at).map(ChatEvent::Message),
        "USERNOTICE" if line.param(1).is_some_and(|text| !text.is_empty()) => {
            message(line, received_at).map(ChatEvent::Message)
        }
        "CLEARMSG" => line
            .non_empty_tag("target-msg-id")
            .and_then(ProviderId::new)
            .map(ChatEvent::MessageDeleted),
        "CLEARCHAT" => {
            if line.param(1).is_some_and(|user| !user.is_empty()) {
                // A user's timeout or ban: without the user's identifier
                // there is nothing to match, so nothing is deleted.
                line.non_empty_tag("target-user-id")
                    .and_then(ProviderId::new)
                    .map(ChatEvent::UserCleared)
            } else {
                Some(ChatEvent::ChatCleared)
            }
        }
        _ => None,
    }
}

/// The message `text` the signed-in account just sent, as `state`, the
/// `USERSTATE` that answers it, describes the account.
pub(crate) fn sent_message(state: &IrcMessage<'_>, text: &str, now: UnixMillis) -> ChatMessage {
    message_of(state, text, now)
}

fn message(line: &IrcMessage<'_>, received_at: UnixMillis) -> Option<ChatMessage> {
    Some(message_of(line, line.param(1)?, received_at))
}

/// The message `raw` whose author and identifiers are the tags of `line`.
fn message_of(line: &IrcMessage<'_>, raw: &str, received_at: UnixMillis) -> ChatMessage {
    let text = raw
        .strip_prefix("\u{1}ACTION ")
        .map_or(raw, |action| action.strip_suffix('\u{1}').unwrap_or(action));
    let name = line
        .non_empty_tag("display-name")
        .or_else(|| line.non_empty_tag("login"))
        .or_else(|| line.nick())
        .unwrap_or_default();
    let mut author = ChatAuthor::new(name.trim()).with_badges(badges(line.tag("badges")));
    if let Some(color) = line.tag("color").and_then(color) {
        author = author.with_color(color);
    }
    if let Some(id) = line.non_empty_tag("user-id").and_then(ProviderId::new) {
        author = author.with_id(id);
    }
    let sent_at = line
        .tag("tmi-sent-ts")
        .and_then(|ts| ts.parse::<i64>().ok())
        .map_or(received_at, UnixMillis::from_millis);
    let mut message = ChatMessage::new(
        PlatformId::new(TWITCH),
        sent_at,
        author,
        segments(text, line.tag("emotes").unwrap_or_default()),
    );
    if let Some(id) = line.non_empty_tag("id").and_then(ProviderId::new) {
        message = message.with_provider_id(id);
    }
    message
}

/// `#RRGGBB` as 0xRRGGBB.
fn color(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// Twitch's badges (`name/version,...`) mapped onto the shared ones; the
/// others are not kept.
fn badges(value: Option<&str>) -> Vec<AuthorBadge> {
    value
        .unwrap_or_default()
        .split(',')
        .filter_map(|badge| match badge.split('/').next()? {
            "broadcaster" => Some(AuthorBadge::Broadcaster),
            "moderator" => Some(AuthorBadge::Moderator),
            "vip" => Some(AuthorBadge::Vip),
            "subscriber" | "founder" => Some(AuthorBadge::Subscriber),
            "partner" | "staff" => Some(AuthorBadge::Verified),
            _ => None,
        })
        .collect()
}

/// `text` cut into text and emote segments by the `emotes` tag. Ranges
/// out of the text, reversed, overlapping an earlier one or past
/// [`MAX_EMOTE_RANGES`] are ignored, so a bad tag leaves text, never
/// fails.
fn segments(text: &str, emotes: &str) -> Vec<Segment> {
    let chars: Vec<char> = text.chars().collect();
    let mut ranges: Vec<(usize, usize, &str)> = emotes
        .split('/')
        .filter_map(|emote| emote.split_once(':'))
        .flat_map(|(id, positions)| positions.split(',').map(move |range| (id, range)))
        .filter_map(|(id, range)| {
            let (start, end) = range.split_once('-')?;
            Some((start.parse().ok()?, end.parse().ok()?, id))
        })
        .filter(|&(start, end, _)| start <= end && end < chars.len())
        .take(MAX_EMOTE_RANGES)
        .collect();
    ranges.sort_unstable();
    let mut segments = Vec::new();
    let mut at = 0;
    for (start, end, id) in ranges {
        if start < at {
            continue;
        }
        if start > at {
            segments.push(Segment::Text(chars[at..start].iter().collect()));
        }
        segments.push(Segment::Emote {
            code: chars[start..=end].iter().collect(),
            image: emote_picture(id),
        });
        at = end + 1;
    }
    if at < chars.len() {
        segments.push(Segment::Text(chars[at..].iter().collect()));
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: UnixMillis = UnixMillis::from_millis(42);

    fn event(line: &str) -> Option<ChatEvent> {
        event_for(&IrcMessage::parse(line).expect("parsed"), NOW)
    }

    fn shown(line: &str) -> ChatMessage {
        match event(line) {
            Some(ChatEvent::Message(message)) => message,
            other => panic!("expected a message, got {other:?}"),
        }
    }

    fn text(value: &str) -> Segment {
        Segment::Text(value.to_owned())
    }

    fn emote(code: &str) -> Segment {
        let id = match code {
            "Kappa" => "25",
            "Keepo" => "1902",
            other => panic!("no id for {other}"),
        };
        Segment::Emote {
            code: code.to_owned(),
            image: emote_picture(id),
        }
    }

    #[test]
    fn a_privmsg_with_tags_becomes_a_message() {
        let message = shown(
            "@badge-info=subscriber/8;badges=broadcaster/1,subscriber/6,glhf-pledge/1;\
             color=#1E90FF;display-name=Nova\\sPlays;emotes=25:0-4,12-16/1902:6-10;\
             id=b34ccfc7-4977-403a-8a94-33c6bac34fb8;tmi-sent-ts=1507246572675;\
             user-id=1337 :novaplays!novaplays@novaplays.tmi.twitch.tv PRIVMSG #nova \
             :Kappa Keepo Kappa",
        );
        assert_eq!(message.platform().as_str(), "twitch");
        assert_eq!(
            message.sent_at(),
            UnixMillis::from_millis(1_507_246_572_675)
        );
        assert_eq!(
            message.provider_id().map(ProviderId::as_str),
            Some("b34ccfc7-4977-403a-8a94-33c6bac34fb8")
        );
        let author = message.author();
        assert_eq!(author.display_name(), "Nova Plays");
        assert_eq!(author.id().map(ProviderId::as_str), Some("1337"));
        assert_eq!(author.color(), Some(0x1E_90FF));
        assert_eq!(
            author.badges(),
            &[AuthorBadge::Broadcaster, AuthorBadge::Subscriber]
        );
        assert_eq!(
            message.segments(),
            &[
                emote("Kappa"),
                text(" "),
                emote("Keepo"),
                text(" "),
                emote("Kappa")
            ]
        );
    }

    #[test]
    fn emotes_reference_their_picture_on_twitchs_server_only() {
        assert_eq!(
            emote_picture("25").map(|image| image.as_str().to_owned()),
            Some("https://static-cdn.jtvnw.net/emoticons/v2/25/static/dark/1.0".to_owned())
        );
        assert!(emote_picture("emotesv2_dcd06b30a5c24f6eb871e8f5edbd44f7").is_some());
        for hostile in [
            "",
            "../../x",
            "25/../../evil",
            "25?x",
            "25#x",
            "@evil.example",
            "25 x",
            "\u{e9}",
            &"9".repeat(MAX_EMOTE_ID_BYTES + 1),
        ] {
            assert_eq!(emote_picture(hostile), None, "{hostile:?}");
        }
        let message = shown("@emotes=x.y?z:0-4 :a!a@a PRIVMSG #nova :Kappa");
        assert_eq!(
            message.segments(),
            &[Segment::Emote {
                code: "Kappa".to_owned(),
                image: None
            }]
        );
    }

    #[test]
    fn emote_positions_count_characters_not_bytes() {
        // "é" is two bytes, "😀" four: positions are in characters.
        let message =
            shown("@emotes=25:6-10;id=x :a!a@a PRIVMSG #nova :\u{e9}t\u{e9} \u{1f600} Kappa !");
        assert_eq!(
            message.segments(),
            &[text("\u{e9}t\u{e9} \u{1f600} "), emote("Kappa"), text(" !")]
        );
    }

    #[test]
    fn bad_emote_ranges_leave_text() {
        for emotes in [
            "25:0-99",
            "25:4-0",
            "25:x-y",
            "25",
            "25:0-",
            ":-",
            "25:0-4,2-6",
        ] {
            let message = shown(&format!(
                "@emotes={emotes} :a!a@a PRIVMSG #nova :Kappa Keepo"
            ));
            assert_eq!(message.plain_text(), "Kappa Keepo", "{emotes}");
        }
        // An overlapping second range is ignored, the first kept.
        let message = shown("@emotes=25:0-4,2-6 :a!a@a PRIVMSG #nova :Kappa Keepo");
        assert_eq!(message.segments(), &[emote("Kappa"), text(" Keepo")]);
    }

    #[test]
    fn an_action_loses_its_wrapper() {
        let message = shown("@emotes=25:6-10 :a!a@a PRIVMSG #nova :\u{1}ACTION waves Kappa\u{1}");
        assert_eq!(message.segments(), &[text("waves "), emote("Kappa")]);
    }

    #[test]
    fn missing_tags_fall_back() {
        let message = shown(":viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #nova :hi");
        assert_eq!(message.author().display_name(), "viewer");
        assert_eq!(message.sent_at(), NOW);
        assert_eq!(message.provider_id(), None);
        assert_eq!(message.author().id(), None);
        assert_eq!(message.author().color(), None);
        let odd = shown("@color=red;tmi-sent-ts=soon;display-name= :v!v@v PRIVMSG #nova :hi");
        assert_eq!(odd.author().color(), None);
        assert_eq!(odd.sent_at(), NOW);
        assert_eq!(odd.author().display_name(), "v");
    }

    #[test]
    fn a_notice_with_its_authors_words_is_a_message() {
        let message = shown(
            "@badges=subscriber/12;display-name=Nova;id=n-1;login=nova;msg-id=resub;user-id=1 \
             :tmi.twitch.tv USERNOTICE #nova :A year already",
        );
        assert_eq!(message.plain_text(), "A year already");
        assert_eq!(message.author().display_name(), "Nova");
        assert_eq!(message.author().badges(), &[AuthorBadge::Subscriber]);
        assert_eq!(
            event("@login=nova;msg-id=sub :tmi.twitch.tv USERNOTICE #nova"),
            None
        );
    }

    #[test]
    fn hostile_text_is_kept_as_data() {
        let message = shown(":a!a@a PRIVMSG #nova :<b>\u{202e}hi\u{1b}[0m {0}");
        assert_eq!(message.plain_text(), "<b>\u{202e}hi\u{1b}[0m {0}");
    }

    #[test]
    fn clearmsg_deletes_one_message() {
        let deleted = event(
            "@login=ronni;room-id=;target-msg-id=abc-123;tmi-sent-ts=1642720582342 \
             :tmi.twitch.tv CLEARMSG #nova :HeyGuys",
        );
        assert_eq!(
            deleted,
            Some(ChatEvent::MessageDeleted(
                ProviderId::new("abc-123").expect("valid")
            ))
        );
        assert_eq!(
            event_for(
                &IrcMessage::parse(":tmi.twitch.tv CLEARMSG #nova :x").expect("parsed"),
                NOW
            ),
            None
        );
    }

    #[test]
    fn clearchat_with_a_user_clears_that_user() {
        let cleared = event(
            "@ban-duration=350;room-id=12345678;target-user-id=87654321;tmi-sent-ts=1642715756806 \
             :tmi.twitch.tv CLEARCHAT #nova :ronni",
        );
        assert_eq!(
            cleared,
            Some(ChatEvent::UserCleared(
                ProviderId::new("87654321").expect("valid")
            ))
        );
        // A user named without an identifier deletes nothing.
        assert_eq!(event(":tmi.twitch.tv CLEARCHAT #nova :ronni"), None);
    }

    #[test]
    fn clearchat_without_a_user_clears_the_chat() {
        assert_eq!(
            event("@room-id=12345678;tmi-sent-ts=1642715695392 :tmi.twitch.tv CLEARCHAT #nova"),
            Some(ChatEvent::ChatCleared)
        );
    }

    #[test]
    fn other_commands_are_not_events() {
        for line in [
            "PING :tmi.twitch.tv",
            ":tmi.twitch.tv 001 justinfan1 :Welcome",
            "@emote-only=0 :tmi.twitch.tv ROOMSTATE #nova",
            ":a!a@a PRIVMSG",
        ] {
            assert_eq!(event(line), None, "{line}");
        }
    }

    #[test]
    fn colours_are_read_strictly() {
        assert_eq!(color("#000000"), Some(0));
        assert_eq!(color("#ffFFff"), Some(0xFF_FFFF));
        for bad in [
            "", "#", "#12345", "#1234567", "123456", "#12345g", "#+12345",
        ] {
            assert_eq!(color(bad), None, "{bad}");
        }
    }
}
