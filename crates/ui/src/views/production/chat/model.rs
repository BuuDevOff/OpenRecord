//! What the chat panel shows, as plain data (ADR-0232): its title, its
//! rows, the platforms it can filter on, the targets it can send to and
//! what became of a message sent. Pure functions of the chat service's
//! view and the language, tested without a window.

use std::collections::BTreeSet;

use openrecord_application::ports::chat::{ChatError, ChatStatus};
use openrecord_application::services::chat::{ChatLine, ChatView, SendOutcome, TargetChoice};
use openrecord_domain::chat::{ChatTitle, ImageRef, OutgoingError, Segment, UnixMillis};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::{self, PlatformId};

use crate::locale::{fill, text, Key, Language};

/// Most messages the panel lists: the newest ones the filter accepts.
/// The history keeps more; the list stays short enough to draw at once.
pub const MAX_SHOWN: usize = 200;

/// One message as the panel draws it.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatRow {
    /// The platform, for its badge.
    pub platform: PlatformId,
    /// The platform's name, for the badge's label.
    pub platform_name: String,
    /// When it was sent, as `HH:MM` (with ` UTC` when the time zone is
    /// unknown).
    pub time: String,
    /// The author's name, sanitized.
    pub author: String,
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
    let label = fill(
        Key::ChatMessageLabel,
        language,
        &[
            ("author", &line.author),
            ("platform", &platform_name),
            ("time", &time),
            ("text", &content),
        ],
    );
    ChatRow {
        platform: line.platform.clone(),
        platform_name,
        time,
        author: line.author.clone(),
        author_rgb: line.author_color,
        avatar: line.avatar.clone(),
        segments: line.segments.clone(),
        removed: line.deleted,
        label,
    }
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

/// One line for each joined chat whose adapter gave up, with why and what
/// to do: opening the chat again joins it anew.
pub fn failures(view: &ChatView, language: Language) -> Vec<String> {
    view.channels
        .iter()
        .filter_map(|channel| match &channel.status {
            ChatStatus::Failed(error) => Some(fill(
                Key::ChatFailed,
                language,
                &[
                    ("channel", &channel.channel),
                    ("reason", &reason(error, language)),
                ],
            )),
            ChatStatus::Connecting | ChatStatus::Joined | ChatStatus::Reconnecting { .. } => None,
        })
        .collect()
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
            label: format!(
                "{} · {}",
                platform_name(&choice.target.platform),
                choice.target.channel
            ),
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
/// took the message, else one line per channel that did not, with why.
/// The second value tells whether every channel took it.
pub fn outcome(outcomes: &[SendOutcome], language: Language) -> (Vec<String>, bool) {
    let failed: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| {
            outcome.result.err().map(|error| {
                fill(
                    Key::ChatOutcome,
                    language,
                    &[
                        ("channel", &outcome.target.channel),
                        ("reason", &reason(&error, language)),
                    ],
                )
            })
        })
        .collect();
    if failed.is_empty() {
        (vec![text(Key::ChatSent, language).to_owned()], true)
    } else {
        (failed, false)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openrecord_application::services::chat::{ChannelState, ChatService};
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
            });
        }
        assert_eq!(
            failures(&view, Language::English),
            ["nova: The chat server’s certificate is not trusted. Close the chat and open it again to retry."]
        );
        assert!(failures(&view, Language::French)[0].starts_with("nova\u{a0}:"));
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
            (vec!["b: This chat is not connected.".to_owned()], false)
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
