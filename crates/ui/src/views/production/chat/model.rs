//! What the chat panel shows, as plain data (ADR-0232): its title, its
//! rows, the platforms it can filter on, the targets it can send to and
//! what became of a message sent. Pure functions of the chat service's
//! view and the language, tested without a window.

use std::collections::BTreeSet;

use openrecord_application::ports::chat::{ChatError, ChatStatus};
use openrecord_application::services::chat::{
    ChannelState, ChatLine, ChatView, SendOutcome, TargetChoice,
};
use openrecord_domain::chat::{
    AuthorBadge, ChatMessageId, ChatTitle, ImageRef, OutgoingError, Segment, UnixMillis,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};

use crate::locale::{fill, text, Key, Language};

/// Most messages the panel lists: the newest ones the filter accepts.
/// The history keeps more; the list stays short enough to draw at once.
pub const MAX_SHOWN: usize = 200;

/// One message as the panel draws it.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatRow {
    /// The message's identifier in the history.
    pub id: ChatMessageId,
    /// The platform, for its badge.
    pub platform: PlatformId,
    /// The platform's name, for the badge's label.
    pub platform_name: String,
    /// When it was sent.
    pub at: UnixMillis,
    /// When it was sent, as `HH:MM` (with ` UTC` when the time zone is
    /// unknown).
    pub time: String,
    /// The author's name, sanitized.
    pub author: String,
    /// The author's badges: broadcaster, moderator and so on.
    pub badges: Vec<AuthorBadge>,
    /// The author's name colour, `0xRRGGBB`.
    pub author_rgb: Option<u32>,
    /// The author's avatar, drawn once avatars are on (ADR-0280).
    pub avatar: Option<ImageRef>,
    /// Text and emote codes, sanitized; empty when removed.
    pub segments: Vec<Segment>,
    /// Whether a moderator removed it.
    pub removed: bool,
    /// What a screen reader says of it.
    pub label: String,
}

impl std::fmt::Debug for ChatRow {
    // Untrusted content: sizes only.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatRow")
            .field("platform", &self.platform)
            .field("time", &self.time)
            .field("segments", &self.segments.len())
            .field("removed", &self.removed)
            .finish_non_exhaustive()
    }
}

/// The chat's title in `language`: the provider's name only when exactly
/// that provider is selected (TASK.md 10.3).
pub fn title(title: &ChatTitle, language: Language) -> String {
    match title {
        ChatTitle::Global => text(Key::ChatTitleGlobal, language).to_owned(),
        ChatTitle::Provider { name, .. } => {
            fill(Key::ChatTitleProvider, language, &[("provider", name)])
        }
    }
}

/// The name of `platform` as the catalog writes it, or its identifier.
pub fn platform_name(platform: &PlatformId) -> String {
    platform::find(platform)
        .map_or_else(|| platform.as_str().to_owned(), |info| info.name.to_owned())
}

/// `channel` of `platform` as the panel names it, such as `Twitch · nova`:
/// a user often has the same name everywhere.
fn chat_name(platform: &PlatformId, channel: &str) -> String {
    format!("{} · {channel}", platform_name(platform))
}

/// `at` as `HH:MM` on the wall clock `offset_minutes` east of UTC, or in
/// UTC, said to be, when the offset is unknown.
pub fn clock(at: UnixMillis, offset_minutes: Option<i32>, language: Language) -> String {
    let minutes = at.as_millis().div_euclid(60_000) + i64::from(offset_minutes.unwrap_or(0));
    let of_day = minutes.rem_euclid(24 * 60);
    let time = format!("{:02}:{:02}", of_day / 60, of_day % 60);
    if offset_minutes.is_some() {
        time
    } else {
        fill(Key::ChatTimeUtc, language, &[("time", &time)])
    }
}

/// `line` as a row, its time drawn with `offset`.
pub fn row(line: &ChatLine, offset: Option<i32>, language: Language) -> ChatRow {
    let platform_name = platform_name(&line.platform);
    let time = clock(line.sent_at, offset, language);
    let content = if line.deleted {
        text(Key::ChatRemoved, language).to_owned()
    } else {
        line.segments.iter().map(Segment::as_text).collect()
    };
    // A screen reader says the badges with the name.
    let badges: Vec<&str> = line
        .badges
        .iter()
        .map(|&badge| badge_name(badge, language))
        .collect();
    let author = if badges.is_empty() {
        line.author.clone()
    } else {
        format!("{} ({})", line.author, badges.join(", "))
    };
    let label = fill(
        Key::ChatMessageLabel,
        language,
        &[
            ("author", &author),
            ("platform", &platform_name),
            ("time", &time),
            ("text", &content),
        ],
    );
    ChatRow {
        id: line.id,
        platform: line.platform.clone(),
        platform_name,
        at: line.sent_at,
        time,
        author: line.author.clone(),
        badges: line.badges.clone(),
        author_rgb: line.author_color,
        avatar: line.avatar.clone(),
        segments: line.segments.clone(),
        removed: line.deleted,
        label,
    }
}

/// How long after a message the next one of the same author still goes on
/// with it.
const SAME_TALK_MS: i64 = 2 * 60 * 1000;

/// Whether `row` goes on with `before`, the one listed above it: the same
/// author on the same platform, soon after. Its name is not said again.
pub fn follows(before: &ChatRow, row: &ChatRow) -> bool {
    let apart = row.at.as_millis().saturating_sub(before.at.as_millis());
    before.platform == row.platform
        && before.author == row.author
        && (0..=SAME_TALK_MS).contains(&apart)
}

/// What the list says when it has no row, if anything: no chat joined,
/// no message yet, or none passing the filters. `(title, body)`.
pub fn empty_state(
    view: &ChatView,
    filtered: bool,
    language: Language,
) -> Option<(&'static str, &'static str)> {
    if !view.entries.is_empty() {
        return None;
    }
    Some(if filtered {
        (text(Key::ChatNoMatch, language), "")
    } else if view.channels.is_empty() {
        (
            text(Key::ChatNotConnected, language),
            text(Key::ChatNotConnectedBody, language),
        )
    } else {
        (
            text(Key::ChatNoMessages, language),
            text(Key::ChatNoMessagesBody, language),
        )
    })
}

/// What went wrong, one line each: a joined chat whose adapter gave up or
/// whose account's sign-in stopped working, with why and what to do, and a
/// message that did not reach its chat.
pub fn failures(view: &ChatView, language: Language) -> Vec<String> {
    let gave_up = |channel: &ChannelState| {
        let name = chat_name(&channel.platform, &channel.channel);
        let (key, why) = match &channel.status {
            ChatStatus::Failed(ChatError::NotSignedIn) => (Key::ChatSignInToUse, String::new()),
            ChatStatus::Failed(ChatError::InvalidChannel) => (Key::ChatBadChannel, String::new()),
            ChatStatus::Failed(error) => (Key::ChatFailed, reason(error, language)),
            _ if channel.signed_out => (Key::ChatSignedOut, String::new()),
            _ => return None,
        };
        let slots = [("channel", name.as_str()), ("reason", &why)];
        let used = if why.is_empty() { &slots[..1] } else { &slots };
        Some(fill(key, language, used))
    };
    let not_sent = |channel: &ChannelState| {
        let error = channel.not_sent.as_ref()?;
        // The one refused is the message, not the connection.
        let why = match error {
            ChatError::Refused => text(Key::ChatReasonMessageRefused, language).to_owned(),
            other => reason(other, language),
        };
        Some(fill(
            Key::ChatNotSent,
            language,
            &[
                ("channel", &chat_name(&channel.platform, &channel.channel)),
                ("reason", &why),
            ],
        ))
    };
    view.channels
        .iter()
        .flat_map(|channel| [gave_up(channel), not_sent(channel)])
        .flatten()
        .collect()
}

/// Whether joining again may help one of the chats: it gave up, or its
/// account's sign-in stopped working.
pub fn can_retry(view: &ChatView) -> bool {
    view.channels
        .iter()
        .any(|channel| channel.signed_out || matches!(channel.status, ChatStatus::Failed(_)))
}

/// What there is to know of the joined chats, one line each: a chat its
/// platform lets apps write to but not read, one that opens with the live
/// stream, and one that dropped, with why.
pub fn notes(view: &ChatView, language: Language) -> Vec<String> {
    view.channels
        .iter()
        .filter_map(|channel| {
            let name = chat_name(&channel.platform, &channel.channel);
            let key = match channel.status {
                ChatStatus::Failed(_) => return None,
                ChatStatus::Reconnecting { cause, .. } => {
                    let why = reason(&cause, language);
                    let slots = [("channel", name.as_str()), ("reason", &why)];
                    return Some(fill(Key::ChatReconnecting, language, &slots));
                }
                ChatStatus::NotLive => Key::ChatNotLive,
                _ if !channel.readable => Key::ChatWriteOnly,
                _ => return None,
            };
            Some(fill(key, language, &[("channel", &name)]))
        })
        .collect()
}

/// The name of an author's badge.
pub fn badge_name(badge: AuthorBadge, language: Language) -> &'static str {
    let key = match badge {
        AuthorBadge::Broadcaster => Key::ChatBadgeBroadcaster,
        AuthorBadge::Moderator => Key::ChatBadgeModerator,
        AuthorBadge::Vip => Key::ChatBadgeVip,
        AuthorBadge::Subscriber => Key::ChatBadgeSubscriber,
        AuthorBadge::Verified => Key::ChatBadgeVerified,
    };
    text(key, language)
}

/// The platforms the filter offers: those of the joined chats, of the
/// messages listed and of the filter itself, by name.
pub fn platform_choices(view: &ChatView, selected: &BTreeSet<PlatformId>) -> Vec<PlatformId> {
    let mut platforms: BTreeSet<PlatformId> = view
        .channels
        .iter()
        .map(|channel| channel.platform.clone())
        .chain(
            view.entries
                .iter()
                .map(|entry| entry.message().platform().clone()),
        )
        .collect();
    platforms.extend(selected.iter().cloned());
    let mut platforms: Vec<PlatformId> = platforms.into_iter().collect();
    platforms.sort_by_cached_key(platform_name);
    platforms
}

/// The platform filter after the chip of `platform` is pressed: added,
/// or taken away if it was there.
pub fn toggled(selected: &BTreeSet<PlatformId>, platform: &PlatformId) -> BTreeSet<PlatformId> {
    let mut next = selected.clone();
    if !next.remove(platform) {
        next.insert(platform.clone());
    }
    next
}

/// One target of the destination selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetRow {
    /// The destination.
    pub destination: DestinationId,
    /// Its platform.
    pub platform: PlatformId,
    /// Its channel.
    pub channel: String,
    /// Its platform's name and its channel, such as `Twitch · nova`.
    pub label: String,
    /// Whether messages go to it.
    pub selected: bool,
    /// Whether it can be chosen; a chat that cannot be written to is
    /// listed, said so, and never chosen.
    pub can_send: bool,
}

/// The rows of the destination selector.
pub fn target_rows(targets: &[TargetChoice]) -> Vec<TargetRow> {
    targets
        .iter()
        .map(|choice| TargetRow {
            destination: choice.target.destination,
            platform: choice.target.platform.clone(),
            channel: choice.target.channel.clone(),
            label: chat_name(&choice.target.platform, &choice.target.channel),
            selected: choice.selected,
            can_send: choice.target.can_send,
        })
        .collect()
}

/// Why one channel did not take a message, in `language`.
pub fn reason(error: &ChatError, language: Language) -> String {
    let key = match error {
        ChatError::InvalidChannel => Key::ChatReasonInvalidChannel,
        ChatError::NotJoined => Key::ChatReasonNotJoined,
        ChatError::ReadOnly => Key::ChatReasonReadOnly,
        ChatError::NotSignedIn => Key::ChatReasonNotSignedIn,
        ChatError::TooLong { max } => {
            return fill(
                Key::ChatReasonTooLong,
                language,
                &[("max", &max.to_string())],
            )
        }
        ChatError::RateLimited { retry_after } => {
            // Whole seconds, rounded up, never 0.
            let seconds = retry_after.as_millis().div_ceil(1000).max(1);
            return fill(
                Key::ChatReasonRateLimited,
                language,
                &[("seconds", &seconds.to_string())],
            );
        }
        ChatError::Network => Key::ChatReasonNetwork,
        ChatError::Tls => Key::ChatReasonTls,
        ChatError::Certificate => Key::ChatReasonCertificate,
        ChatError::Refused => Key::ChatReasonRefused,
        ChatError::Protocol => Key::ChatReasonProtocol,
        ChatError::Closed => Key::ChatReasonClosed,
        ChatError::QuotaUsed => Key::ChatReasonQuotaUsed,
    };
    text(key, language).to_owned()
}

/// Why a message was not sent at all, in `language`.
pub fn refusal(error: OutgoingError, language: Language) -> String {
    match error {
        OutgoingError::Empty => text(Key::ChatWriteFirst, language).to_owned(),
        OutgoingError::TooLong { max } => {
            fill(Key::ChatTooLong, language, &[("max", &max.to_string())])
        }
        OutgoingError::NoTarget => text(Key::ChatChooseTarget, language).to_owned(),
    }
}

/// What the panel says after a send: one line when every chosen channel
/// took the message, else one line per channel that did not, with why, and
/// whether the others did.
/// The second value tells whether every channel took it.
pub fn outcome(outcomes: &[SendOutcome], language: Language) -> (Vec<String>, bool) {
    let mut failed: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| {
            outcome.result.err().map(|error| {
                fill(
                    Key::ChatOutcome,
                    language,
                    &[
                        (
                            "channel",
                            &chat_name(&outcome.target.platform, &outcome.target.channel),
                        ),
                        ("reason", &reason(&error, language)),
                    ],
                )
            })
        })
        .collect();
    if failed.is_empty() {
        (vec![text(Key::ChatSent, language).to_owned()], true)
    } else {
        if failed.len() < outcomes.len() {
            failed.push(text(Key::ChatSentToOthers, language).to_owned());
        }
        (failed, false)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_application::services::chat::ChatService;
    use openrecord_domain::chat::{ChatAuthor, ChatMessage, ChatTarget};

    use super::*;

    fn message(platform: &str, at: i64, text: &str) -> ChatMessage {
        ChatMessage::new(
            PlatformId::new(platform),
            UnixMillis::from_millis(at),
            ChatAuthor::new("nova").with_color(0x00AB_CDEF),
            [
                Segment::Text(text.to_owned()),
                Segment::Emote {
                    code: "Kappa".into(),
                    image: None,
                },
            ],
        )
    }

    #[test]
    fn the_title_names_a_provider_only_when_it_is_the_one_selected() {
        let twitch = ChatTitle::Provider {
            platform: PlatformId::new("twitch"),
            name: "Twitch",
        };
        assert_eq!(title(&twitch, Language::English), "Twitch Chat");
        assert_eq!(title(&twitch, Language::French), "Chat Twitch");
        assert_eq!(title(&ChatTitle::Global, Language::English), "Chat Global");
        assert_eq!(title(&ChatTitle::Global, Language::French), "Chat global");
    }

    #[test]
    fn the_clock_reads_the_wall_time_or_says_utc() {
        // 2026-12-22 07:05:30 UTC.
        let at = UnixMillis::from_millis(1_797_923_130_000);
        assert_eq!(clock(at, Some(60), Language::English), "08:05");
        assert_eq!(clock(at, Some(-8 * 60), Language::English), "23:05");
        assert_eq!(clock(at, Some(0), Language::English), "07:05");
        assert_eq!(clock(at, None, Language::English), "07:05 UTC");
        // Before 1970 still reads a time of day.
        assert_eq!(
            clock(UnixMillis::from_millis(-60_000), Some(0), Language::English),
            "23:59"
        );
    }

    #[test]
    fn a_row_keeps_emotes_as_their_code_and_a_removed_message_says_so() {
        let chat = ChatService::default();
        chat.receive(message("twitch", 0, "hello"));
        let line = &chat.view(10).lines()[0];
        let row = row(line, Some(0), Language::English);
        assert_eq!(row.platform_name, "Twitch");
        assert_eq!(row.time, "00:00");
        assert_eq!(row.author, "nova");
        assert_eq!(row.author_rgb, Some(0x00AB_CDEF));
        assert_eq!(row.segments.len(), 2);
        assert_eq!(row.segments[1].as_text(), "Kappa");
        assert!(!row.removed);
        assert_eq!(row.label, "nova on Twitch at 00:00: helloKappa");

        let mut removed = line.clone();
        removed.deleted = true;
        removed.segments.clear();
        let row = super::row(&removed, None, Language::French);
        assert!(row.removed);
        assert_eq!(
            row.label,
            "nova sur Twitch à 00:00 UTC\u{a0}: Message supprimé."
        );
    }

    #[test]
    fn a_message_goes_on_with_the_one_above_of_the_same_author_soon_after() {
        let chat = ChatService::default();
        for (platform, at) in [
            ("twitch", 0),
            ("twitch", 119_000),
            ("youtube", 120_000),
            ("youtube", 241_000),
        ] {
            chat.receive(message(platform, at, "hello"));
        }
        let rows: Vec<ChatRow> = chat
            .view(10)
            .lines()
            .iter()
            .map(|line| row(line, Some(0), Language::English))
            .collect();
        let found: Vec<bool> = rows
            .windows(2)
            .map(|two| follows(&two[0], &two[1]))
            .collect();
        // Another platform, then more than two minutes.
        assert_eq!(found, [true, false, false]);
        assert!(!follows(&rows[1], &rows[0]), "never before it");
    }

    #[test]
    fn the_empty_list_says_why() {
        let chat = ChatService::default();
        let view = chat.view(MAX_SHOWN);
        assert_eq!(
            empty_state(&view, false, Language::English).map(|(title, _)| title),
            Some("No chat is connected")
        );
        assert_eq!(
            empty_state(&view, true, Language::English).map(|(title, _)| title),
            Some("No message matches the filters.")
        );
        let mut joined = view.clone();
        joined.channels.push(ChannelState {
            platform: PlatformId::new("twitch"),
            channel: "nova".into(),
            status: ChatStatus::Joined,
            readable: true,
            not_sent: None,
            signed_out: false,
        });
        assert_eq!(
            empty_state(&joined, false, Language::English).map(|(title, _)| title),
            Some("No messages yet")
        );
        chat.receive(message("twitch", 0, "hi"));
        assert_eq!(
            empty_state(&chat.view(MAX_SHOWN), false, Language::English),
            None
        );
    }

    #[test]
    fn a_chat_that_gave_up_says_why_and_what_to_do() {
        let mut view = ChatService::default().view(MAX_SHOWN);
        for (channel, status) in [
            ("nova", ChatStatus::Failed(ChatError::Certificate)),
            ("orion", ChatStatus::Joined),
            ("luna", ChatStatus::Joined),
            ("two words", ChatStatus::Failed(ChatError::InvalidChannel)),
            (
                "vega",
                ChatStatus::Reconnecting {
                    attempt: 1,
                    cause: ChatError::Network,
                },
            ),
        ] {
            view.channels.push(ChannelState {
                platform: PlatformId::new("twitch"),
                channel: channel.into(),
                status,
                readable: true,
                not_sent: None,
                signed_out: channel == "luna",
            });
        }
        assert_eq!(
            failures(&view, Language::English),
            [
                "Twitch · nova: The chat server’s certificate is not trusted. Press Try again.",
                "Twitch · luna: the sign-in of this account no longer works, so this chat can be read but not written to. Sign in again in Settings > Accounts, then press Try again.",
                "Twitch · two words: this channel name is not valid for this platform. Correct it in Settings > Destinations, then press Try again.",
            ]
        );
        assert_eq!(
            notes(&view, Language::English),
            ["Twitch · vega: not connected, Open Record keeps trying. The chat server could not be reached."]
        );
        for line in failures(&view, Language::French) {
            assert!(
                line.starts_with("Twitch · ") && line.contains("\u{a0}: "),
                "{line}"
            );
            assert!(line.contains("Réessayer"), "{line}");
        }
        assert!(can_retry(&view));
        view.channels.retain(|channel| channel.channel == "vega");
        assert!(!can_retry(&view), "it tries by itself");
    }

    #[test]
    fn a_message_not_sent_and_a_chat_that_cannot_be_read_are_told() {
        let mut view = ChatService::default().view(MAX_SHOWN);
        let mut add = |channel: &str, status, readable, not_sent| {
            view.channels.push(ChannelState {
                platform: PlatformId::new("kick"),
                channel: channel.into(),
                status,
                readable,
                not_sent,
                signed_out: false,
            });
        };
        add("nova", ChatStatus::Joined, false, Some(ChatError::Refused));
        add("orion", ChatStatus::NotLive, true, None);
        add(
            "vega",
            ChatStatus::Failed(ChatError::NotSignedIn),
            false,
            None,
        );
        add("luna", ChatStatus::Joined, true, None);
        assert_eq!(
            failures(&view, Language::English),
            [
                "Kick · nova: your last message was not sent. The platform refused it.",
                "Kick · vega: sign in under Settings > Accounts to use this chat, then press Try again.",
            ]
        );
        assert_eq!(
            notes(&view, Language::English),
            [
                "Kick · nova: Open Record can write in this chat, but the platform does not let it read it.",
                "Kick · orion: this chat opens with the live stream.",
            ]
        );
        for line in failures(&view, Language::French)
            .iter()
            .chain(&notes(&view, Language::French))
        {
            assert!(line.contains("\u{a0}:"), "{line}");
        }
    }

    #[test]
    fn an_authors_badges_are_drawn_and_said() {
        let chat = ChatService::default();
        chat.receive(ChatMessage::new(
            PlatformId::new("twitch"),
            UnixMillis::from_millis(0),
            ChatAuthor::new("nova").with_badges([AuthorBadge::Moderator, AuthorBadge::Vip]),
            [Segment::Text("hi".to_owned())],
        ));
        let line = chat.view(1).lines().remove(0);
        let english = row(&line, Some(0), Language::English);
        assert_eq!(english.badges, [AuthorBadge::Moderator, AuthorBadge::Vip]);
        assert_eq!(
            english.label,
            "nova (Moderator, VIP) on Twitch at 00:00: hi"
        );
        assert_eq!(
            row(&line, Some(0), Language::French).label,
            "nova (Modérateur, VIP) sur Twitch à 00:00\u{a0}: hi"
        );
    }

    #[test]
    fn the_platform_chips_list_every_platform_seen_by_name_and_toggle() {
        let chat = ChatService::default();
        chat.receive(message("youtube", 0, "a"));
        chat.receive(message("twitch", 0, "b"));
        chat.receive(message("youtube", 0, "c"));
        let selected: BTreeSet<PlatformId> = [PlatformId::new("kick")].into_iter().collect();
        let choices = platform_choices(&chat.view(MAX_SHOWN), &selected);
        let names: Vec<String> = choices.iter().map(platform_name).collect();
        assert_eq!(names, ["Kick", "Twitch", "YouTube"]);
        let twitch = PlatformId::new("twitch");
        let added = toggled(&selected, &twitch);
        assert_eq!(added.len(), 2);
        assert_eq!(toggled(&added, &twitch), selected);
    }

    #[test]
    fn targets_are_labelled_by_platform_and_channel() {
        let rows = target_rows(&[TargetChoice {
            target: ChatTarget {
                destination: DestinationId::from_raw(4),
                platform: PlatformId::new("twitch"),
                channel: "nova".into(),
                can_send: false,
            },
            selected: false,
        }]);
        assert_eq!(rows[0].label, "Twitch · nova");
        assert!(!rows[0].can_send);
    }

    #[test]
    fn every_reason_is_said_and_the_wait_is_rounded_up() {
        let errors = [
            ChatError::InvalidChannel,
            ChatError::NotJoined,
            ChatError::ReadOnly,
            ChatError::NotSignedIn,
            ChatError::TooLong { max: 500 },
            ChatError::RateLimited {
                retry_after: Duration::from_millis(1_200),
            },
            ChatError::Network,
            ChatError::Tls,
            ChatError::Certificate,
            ChatError::Refused,
            ChatError::Protocol,
            ChatError::Closed,
            ChatError::QuotaUsed,
        ];
        let said: BTreeSet<String> = errors
            .iter()
            .map(|error| reason(error, Language::English))
            .collect();
        assert_eq!(said.len(), errors.len(), "each reason has its own words");
        assert_eq!(
            reason(&errors[5], Language::English),
            "Too many messages: wait 2 s."
        );
        assert_eq!(
            reason(
                &ChatError::RateLimited {
                    retry_after: Duration::ZERO
                },
                Language::French
            ),
            "Trop de messages\u{a0}: attendez 1\u{a0}s."
        );
        assert_eq!(
            reason(&errors[4], Language::English),
            "This platform takes at most 500 characters."
        );
    }

    #[test]
    fn a_send_says_sent_or_each_channel_that_refused() {
        let target = |channel: &str| ChatTarget {
            destination: DestinationId::from_raw(1),
            platform: PlatformId::new("twitch"),
            channel: channel.into(),
            can_send: true,
        };
        let all_ok = [SendOutcome {
            target: target("a"),
            result: Ok(()),
        }];
        assert_eq!(
            outcome(&all_ok, Language::English),
            (vec!["Sent to every chosen channel.".to_owned()], true)
        );
        let one_refused = [
            SendOutcome {
                target: target("a"),
                result: Ok(()),
            },
            SendOutcome {
                target: target("b"),
                result: Err(ChatError::NotJoined),
            },
        ];
        assert_eq!(
            outcome(&one_refused, Language::English),
            (
                vec![
                    "Twitch · b: This chat is not connected.".to_owned(),
                    "Sent to the other chosen channels.".to_owned(),
                ],
                false
            )
        );
        assert_eq!(
            refusal(OutgoingError::TooLong { max: 500 }, Language::English),
            "The message is longer than 500 characters."
        );
        assert_eq!(
            refusal(OutgoingError::NoTarget, Language::French),
            "Choisissez une chaîne où envoyer le message."
        );
    }
}
