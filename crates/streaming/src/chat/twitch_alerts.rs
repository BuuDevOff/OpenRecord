//! Twitch chat lines as alerts (ADR-0305): what an alert widget shows.
//!
//! With the `twitch.tv/commands` capability, Twitch sends a `USERNOTICE`
//! for a subscription and a raid; its tag `msg-id` names what happened
//! and `msg-param-*` tags give the numbers. A cheer is a `PRIVMSG` with a
//! `bits` tag. A viewer who gives several subscriptions at once is one
//! `submysterygift` with their number, then one `subgift` for each viewer
//! who got one: those are left out ([`Gifts`]), so that the alert counts
//! them once.
//!
//! Twitch does not report a follow in chat: that needs a signed-in event
//! subscription, which is not implemented.
//!
//! These formats follow Twitch's IRC documentation as the author knew it;
//! the pages were not read for this change (see
//! `docs/accounts/chat-providers.md`).

use openrecord_domain::alert::{AlertEvent, AlertKind};
use openrecord_domain::chat::{ProviderId, UnixMillis};
use openrecord_domain::platform::PlatformId;

use super::irc::IrcMessage;
use super::twitch_events::TWITCH;

/// Most givers whose single gifts are still expected at once.
const MAX_GIVERS: usize = 32;

/// The gifts already told by one `submysterygift`, by giver.
#[derive(Debug, Default)]
pub(crate) struct Gifts {
    expected: Vec<(String, u32)>,
}

impl Gifts {
    /// `giver` gave `count` subscriptions at once: their single notices
    /// follow.
    fn expect(&mut self, giver: &str, count: u32) {
        if self.expected.len() == MAX_GIVERS {
            self.expected.remove(0);
        }
        self.expected.push((giver.to_owned(), count));
    }

    /// Whether a single gift of `giver` was already told.
    fn told(&mut self, giver: &str) -> bool {
        let Some(at) = self.expected.iter().position(|(name, _)| name == giver) else {
            return false;
        };
        self.expected[at].1 -= 1;
        if self.expected[at].1 == 0 {
            self.expected.remove(at);
        }
        true
    }
}

/// The alert `line` stands for, if any. `received_at` stamps one whose
/// `tmi-sent-ts` tag is missing or not a number.
pub(crate) fn alert_for(
    line: &IrcMessage<'_>,
    gifts: &mut Gifts,
    received_at: UnixMillis,
) -> Option<AlertEvent> {
    // In a chat shared by several channels, what happened in another one
    // is that channel's to celebrate.
    if let (Some(room), Some(source)) = (
        line.non_empty_tag("room-id"),
        line.non_empty_tag("source-room-id"),
    ) {
        if room != source {
            return None;
        }
    }
    let number = |tag: &str| line.tag(tag).and_then(|value| value.parse::<u32>().ok());
    let name = || {
        line.non_empty_tag("display-name")
            .or_else(|| line.non_empty_tag("login"))
            .or_else(|| line.nick())
            .unwrap_or_default()
            .trim()
    };
    let (kind, name) = match line.command {
        "PRIVMSG" => {
            let bits = number("bits").filter(|&bits| bits > 0)?;
            (AlertKind::Cheer { bits }, name())
        }
        "USERNOTICE" => match line.tag("msg-id")? {
            "sub" | "resub" => {
                let months = number("msg-param-cumulative-months").unwrap_or(1).max(1);
                let gifted = false;
                (AlertKind::Subscription { months, gifted }, name())
            }
            "submysterygift" => {
                let count = number("msg-param-mass-gift-count").filter(|&count| count > 0)?;
                gifts.expect(giver(line), count);
                (AlertKind::GiftedSubscriptions { count }, name())
            }
            "subgift" => {
                if gifts.told(giver(line)) {
                    return None;
                }
                (AlertKind::GiftedSubscriptions { count: 1 }, name())
            }
            "raid" => {
                let viewers = number("msg-param-viewerCount").unwrap_or(0);
                let from = line.non_empty_tag("msg-param-displayName");
                (AlertKind::Raid { viewers }, from.unwrap_or_else(name))
            }
            _ => return None,
        },
        _ => return None,
    };
    let at = line
        .tag("tmi-sent-ts")
        .and_then(|ts| ts.parse::<i64>().ok())
        .map_or(received_at, UnixMillis::from_millis);
    let id = |tag: &str| line.non_empty_tag(tag).and_then(ProviderId::new);
    let event = AlertEvent::new(PlatformId::new(TWITCH), kind, name, at)
        .with_ids(id("id"), id("user-id"));
    Some(if kind.tag().carries_message() {
        event.with_message(line.param(1).unwrap_or_default())
    } else {
        event
    })
}

/// Who gave: the account's identifier, or its login.
fn giver<'a>(line: &'a IrcMessage<'_>) -> &'a str {
    line.non_empty_tag("user-id")
        .or_else(|| line.non_empty_tag("login"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: UnixMillis = UnixMillis::from_millis(42);

    fn alerts(lines: &[&str]) -> Vec<AlertEvent> {
        let mut gifts = Gifts::default();
        lines
            .iter()
            .filter_map(|line| {
                let line = IrcMessage::parse(line).expect("parsed");
                alert_for(&line, &mut gifts, NOW)
            })
            .collect()
    }

    fn one(line: &str) -> AlertEvent {
        let mut alerts = alerts(&[line]);
        assert_eq!(alerts.len(), 1, "{line}");
        alerts.remove(0)
    }

    #[test]
    fn a_subscription_gives_its_months_and_its_message() {
        let first = one(
            "@display-name=Nova;login=nova;msg-id=sub;msg-param-cumulative-months=1;\
             tmi-sent-ts=1700000000000;user-id=1 :tmi.twitch.tv USERNOTICE #nova",
        );
        assert_eq!(first.platform().as_str(), "twitch");
        assert_eq!(first.name(), "Nova");
        assert_eq!(first.message(), None);
        assert_eq!(first.at(), UnixMillis::from_millis(1_700_000_000_000));
        let months = 1;
        assert_eq!(
            *first.kind(),
            AlertKind::Subscription {
                months,
                gifted: false
            }
        );
        let again = one(
            "@display-name=;login=nova;msg-id=resub;msg-param-cumulative-months=14;user-id=1 \
             :tmi.twitch.tv USERNOTICE #nova :Great stream",
        );
        assert_eq!(again.name(), "nova", "the login without a display name");
        assert_eq!(again.message(), Some("Great stream"));
        assert_eq!(again.at(), NOW);
        assert_eq!(
            *again.kind(),
            AlertKind::Subscription {
                months: 14,
                gifted: false
            }
        );
    }

    #[test]
    fn several_gifts_at_once_are_counted_once() {
        let single = "@display-name=Nova;msg-id=subgift;user-id=1 :tmi.twitch.tv USERNOTICE #c";
        let other = "@display-name=Luna;msg-id=subgift;user-id=2 :tmi.twitch.tv USERNOTICE #c";
        let kinds: Vec<(String, AlertKind)> = alerts(&[
            "@display-name=Nova;msg-id=submysterygift;msg-param-mass-gift-count=2;user-id=1 \
             :tmi.twitch.tv USERNOTICE #c",
            single,
            other,
            single,
            single,
        ])
        .iter()
        .map(|alert| (alert.name().to_owned(), *alert.kind()))
        .collect();
        let gift = |name: &str, count| (name.to_owned(), AlertKind::GiftedSubscriptions { count });
        assert_eq!(
            kinds,
            [gift("Nova", 2), gift("Luna", 1), gift("Nova", 1)],
            "the third gift of Nova is one of its own"
        );
    }

    #[test]
    fn a_raid_gives_the_channel_and_its_viewers() {
        let raid = one(
            "@display-name=Orion;msg-id=raid;msg-param-displayName=Orion;\
             msg-param-viewerCount=15 :tmi.twitch.tv USERNOTICE #nova",
        );
        assert_eq!(raid.name(), "Orion");
        assert_eq!(*raid.kind(), AlertKind::Raid { viewers: 15 });
    }

    #[test]
    fn a_cheer_gives_its_bits_and_a_message_without_none_is_no_alert() {
        let cheer = one(
            "@bits=100;display-name=Nova;id=x :nova!nova@nova PRIVMSG #c :Cheer100 well played",
        );
        assert_eq!(*cheer.kind(), AlertKind::Cheer { bits: 100 });
        assert_eq!(cheer.message(), Some("Cheer100 well played"));
        assert_eq!(
            alerts(&[
                "@display-name=Nova :nova!nova@nova PRIVMSG #c :hello",
                "@bits=0 :nova!nova@nova PRIVMSG #c :hello",
                "@bits=many :nova!nova@nova PRIVMSG #c :hello",
                "@msg-id=announcement :tmi.twitch.tv USERNOTICE #c :news",
                "@msg-id=submysterygift :tmi.twitch.tv USERNOTICE #c",
                ":tmi.twitch.tv USERNOTICE #c",
                "PING :x",
            ]),
            []
        );
    }

    #[test]
    fn what_happened_in_another_channel_of_a_shared_chat_is_left_out() {
        let cheer = |source: &str| {
            format!("@bits=5;room-id=1;source-room-id={source} :a!a@a PRIVMSG #c :Cheer5")
        };
        assert_eq!(alerts(&[&cheer("2")]), []);
        assert_eq!(alerts(&[&cheer("1")]).len(), 1);
    }

    #[test]
    fn gifts_expected_stay_bounded() {
        let mut gifts = Gifts::default();
        for giver in 0..100 {
            gifts.expect(&giver.to_string(), 5);
        }
        assert_eq!(gifts.expected.len(), MAX_GIVERS);
        assert!(!gifts.told("0"));
        assert!(gifts.told("99"));
    }
}
