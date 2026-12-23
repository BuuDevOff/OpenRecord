//! One alert, its kind and where it came from.

use std::fmt;

use crate::chat::{ProviderId, UnixMillis};
use crate::platform::PlatformId;

/// Most characters of a name an event keeps; the rest is dropped when the
/// event is made.
pub const MAX_ALERT_NAME_CHARS: usize = 100;

/// Most characters of a message an event keeps.
pub const MAX_ALERT_MESSAGE_CHARS: usize = 500;

/// Largest number of decimal places a currency may have.
const MAX_MONEY_EXPONENT: u8 = 4;

/// An amount of money in one currency, as a provider gives it: whole
/// minor units (cents, yen) and how many decimal places the currency has.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    minor_units: u64,
    exponent: u8,
    currency: [u8; 3],
}

/// Why an amount of money was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoneyProblem {
    /// The currency is not three ASCII capital letters (ISO 4217).
    Currency,
    /// The currency has more than four decimal places.
    Exponent,
}

impl Money {
    /// `minor_units` of a currency with `exponent` decimal places, such as
    /// `Money::new(1250, 2, "EUR")` for 12.50 EUR.
    ///
    /// # Errors
    ///
    /// The currency is not three ASCII capital letters, or the exponent is
    /// above four.
    pub fn new(minor_units: u64, exponent: u8, currency: &str) -> Result<Self, MoneyProblem> {
        let bytes: [u8; 3] = currency
            .as_bytes()
            .try_into()
            .map_err(|_| MoneyProblem::Currency)?;
        if !bytes.iter().all(u8::is_ascii_uppercase) {
            return Err(MoneyProblem::Currency);
        }
        if exponent > MAX_MONEY_EXPONENT {
            return Err(MoneyProblem::Exponent);
        }
        Ok(Self {
            minor_units,
            exponent,
            currency: bytes,
        })
    }

    /// The amount in minor units.
    #[must_use]
    pub const fn minor_units(self) -> u64 {
        self.minor_units
    }

    /// The currency's code, such as `EUR`.
    #[must_use]
    pub fn currency(&self) -> &str {
        // Checked as ASCII capitals when made.
        std::str::from_utf8(&self.currency).unwrap_or("XXX")
    }
}

impl fmt::Display for Money {
    /// The amount with its decimal places and its code: `12.50 EUR`,
    /// `500 JPY`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scale = 10u64.pow(u32::from(self.exponent));
        let whole = self.minor_units / scale;
        if self.exponent == 0 {
            write!(f, "{whole} {}", self.currency())
        } else {
            let fraction = self.minor_units % scale;
            let width = usize::from(self.exponent);
            write!(f, "{whole}.{fraction:0width$} {}", self.currency())
        }
    }
}

impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Money({self})")
    }
}

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertKind {
    /// Someone followed the channel.
    Follow,
    /// Someone subscribed, or subscribed again for another month.
    Subscription {
        /// Months subscribed in all, 1 for a new subscription.
        months: u32,
        /// Whether someone else paid for it.
        gifted: bool,
    },
    /// Someone gave subscriptions to other viewers.
    GiftedSubscriptions {
        /// How many.
        count: u32,
    },
    /// Another channel sent its viewers here at the end of its stream.
    Raid {
        /// How many viewers came.
        viewers: u32,
    },
    /// Someone cheered with a platform's virtual currency (Twitch bits).
    Cheer {
        /// How many.
        bits: u32,
    },
    /// Someone gave money: a paid message (YouTube Super Chat) or a
    /// donation.
    Donation {
        /// How much.
        amount: Money,
    },
}

/// A kind of alert without its numbers, for settings and menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AlertKindTag {
    /// [`AlertKind::Follow`].
    Follow,
    /// [`AlertKind::Subscription`].
    Subscription,
    /// [`AlertKind::GiftedSubscriptions`].
    GiftedSubscriptions,
    /// [`AlertKind::Raid`].
    Raid,
    /// [`AlertKind::Cheer`].
    Cheer,
    /// [`AlertKind::Donation`].
    Donation,
}

impl AlertKindTag {
    /// Every kind, in the order menus list them.
    pub const ALL: [Self; 6] = [
        Self::Follow,
        Self::Subscription,
        Self::GiftedSubscriptions,
        Self::Raid,
        Self::Cheer,
        Self::Donation,
    ];

    /// A kind of this tag with the numbers a test alert shows.
    #[must_use]
    pub fn sample(self) -> AlertKind {
        match self {
            Self::Follow => AlertKind::Follow,
            Self::Subscription => AlertKind::Subscription {
                months: 3,
                gifted: false,
            },
            Self::GiftedSubscriptions => AlertKind::GiftedSubscriptions { count: 5 },
            Self::Raid => AlertKind::Raid { viewers: 42 },
            Self::Cheer => AlertKind::Cheer { bits: 100 },
            Self::Donation => AlertKind::Donation {
                // Valid: three capitals and two places.
                amount: Money {
                    minor_units: 500,
                    exponent: 2,
                    currency: *b"USD",
                },
            },
        }
    }

    /// Whether alerts of this kind may carry the viewer's message.
    #[must_use]
    pub const fn carries_message(self) -> bool {
        matches!(self, Self::Subscription | Self::Cheer | Self::Donation)
    }
}

impl AlertKind {
    /// The kind without its numbers.
    #[must_use]
    pub const fn tag(&self) -> AlertKindTag {
        match self {
            Self::Follow => AlertKindTag::Follow,
            Self::Subscription { .. } => AlertKindTag::Subscription,
            Self::GiftedSubscriptions { .. } => AlertKindTag::GiftedSubscriptions,
            Self::Raid { .. } => AlertKindTag::Raid,
            Self::Cheer { .. } => AlertKindTag::Cheer,
            Self::Donation { .. } => AlertKindTag::Donation,
        }
    }
}

/// Where an alert came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertOrigin {
    /// A platform reported it.
    Provider,
    /// Made on this computer to preview a widget: it names no viewer and
    /// is never sent anywhere.
    Test,
}

/// What a moderator removed from a platform's chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moderated<'a> {
    /// The message with this provider identifier: an alert it told loses
    /// the viewer's words, and stays.
    Message(&'a ProviderId),
    /// Everything of the user with this provider identifier, timed out or
    /// banned: their alerts go, name and words.
    Author(&'a ProviderId),
    /// The whole chat: every alert loses the viewer's words.
    Everything,
}

/// What [`AlertEvent::take_back`] took from an alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TakenBack {
    Nothing,
    /// The viewer's words are gone; the alert stays.
    Words,
    /// The alert must not be shown any more.
    Whole,
}

/// One alert from one platform.
#[derive(Clone, PartialEq, Eq)]
pub struct AlertEvent {
    platform: PlatformId,
    kind: AlertKind,
    name: String,
    message: Option<String>,
    at: UnixMillis,
    origin: AlertOrigin,
    /// The chat message that told it, and who wrote it, at the provider:
    /// what a moderator removes there is taken back here.
    message_id: Option<ProviderId>,
    author_id: Option<ProviderId>,
}

impl AlertEvent {
    /// A platform's alert: `name` is the viewer or channel it is about,
    /// kept to [`MAX_ALERT_NAME_CHARS`] characters, as received otherwise.
    #[must_use]
    pub fn new(platform: PlatformId, kind: AlertKind, name: &str, at: UnixMillis) -> Self {
        Self {
            platform,
            kind,
            name: capped(name, MAX_ALERT_NAME_CHARS),
            message: None,
            at,
            origin: AlertOrigin::Provider,
            message_id: None,
            author_id: None,
        }
    }

    /// A test alert of `tag` for `platform`: the sample numbers of
    /// [`AlertKindTag::sample`], no name and no message, so that a widget
    /// draws its own placeholder words for them.
    #[must_use]
    pub fn test(tag: AlertKindTag, platform: PlatformId, at: UnixMillis) -> Self {
        Self {
            platform,
            kind: tag.sample(),
            name: String::new(),
            message: None,
            at,
            origin: AlertOrigin::Test,
            message_id: None,
            author_id: None,
        }
    }

    /// The alert with the viewer's message, kept to
    /// [`MAX_ALERT_MESSAGE_CHARS`] characters; an empty message is none.
    #[must_use]
    pub fn with_message(mut self, message: &str) -> Self {
        self.message = (!message.is_empty()).then(|| capped(message, MAX_ALERT_MESSAGE_CHARS));
        self
    }

    /// The alert with the provider's identifiers of the chat message that
    /// told it and of its author, for [`AlertEvent::take_back`].
    #[must_use]
    pub fn with_ids(mut self, message: Option<ProviderId>, author: Option<ProviderId>) -> Self {
        self.message_id = message;
        self.author_id = author;
        self
    }

    /// Apply what a moderator of `platform` did to its chat.
    pub(super) fn take_back(
        &mut self,
        platform: &PlatformId,
        moderated: Moderated<'_>,
    ) -> TakenBack {
        if self.origin != AlertOrigin::Provider || self.platform != *platform {
            return TakenBack::Nothing;
        }
        let words = match moderated {
            Moderated::Author(id) if self.author_id.as_ref() == Some(id) => {
                return TakenBack::Whole;
            }
            Moderated::Author(_) => false,
            Moderated::Message(id) => self.message_id.as_ref() == Some(id),
            Moderated::Everything => true,
        };
        if words && self.message.take().is_some() {
            TakenBack::Words
        } else {
            TakenBack::Nothing
        }
    }

    /// The platform it came from.
    #[must_use]
    pub fn platform(&self) -> &PlatformId {
        &self.platform
    }

    /// What happened.
    #[must_use]
    pub fn kind(&self) -> &AlertKind {
        &self.kind
    }

    /// The viewer or channel it is about, as received (untrusted); empty
    /// for a test alert.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The viewer's message, as received (untrusted).
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// When the platform says it happened.
    #[must_use]
    pub fn at(&self) -> UnixMillis {
        self.at
    }

    /// Where it came from.
    #[must_use]
    pub fn origin(&self) -> AlertOrigin {
        self.origin
    }

    /// Whether `other`, arriving while this one waits, is told by this one
    /// instead of an alert of its own: follows on one platform, and gifts
    /// of subscriptions by one viewer. Never across platforms, nor between
    /// a test alert and a platform's.
    #[must_use]
    pub(super) fn absorbs(&self, other: &Self) -> bool {
        if self.platform != other.platform || self.origin != other.origin {
            return false;
        }
        match (self.kind, other.kind) {
            (AlertKind::Follow, AlertKind::Follow) => true,
            (AlertKind::GiftedSubscriptions { .. }, AlertKind::GiftedSubscriptions { .. }) => {
                self.name == other.name
            }
            _ => false,
        }
    }

    /// Add `other`'s gifts to this one's, after [`AlertEvent::absorbs`].
    pub(super) fn absorb(&mut self, other: &Self) {
        if let (
            AlertKind::GiftedSubscriptions { count },
            AlertKind::GiftedSubscriptions { count: more },
        ) = (&mut self.kind, other.kind)
        {
            *count = count.saturating_add(more);
        }
    }
}

impl fmt::Debug for AlertEvent {
    // Untrusted content: sizes only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlertEvent")
            .field("platform", &self.platform)
            .field("kind", &self.kind)
            .field("name_chars", &self.name.chars().count())
            .field(
                "message_chars",
                &self.message.as_ref().map(|text| text.chars().count()),
            )
            .field("at", &self.at)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

/// `text` cut to `max` characters, on a character boundary.
fn capped(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn twitch() -> PlatformId {
        PlatformId::new("twitch")
    }

    #[test]
    fn money_is_written_with_its_places_and_code() {
        let euros = Money::new(1250, 2, "EUR").unwrap();
        assert_eq!(euros.to_string(), "12.50 EUR");
        assert_eq!(Money::new(5, 2, "USD").unwrap().to_string(), "0.05 USD");
        assert_eq!(Money::new(500, 0, "JPY").unwrap().to_string(), "500 JPY");
        assert_eq!(
            Money::new(12_345, 3, "KWD").unwrap().to_string(),
            "12.345 KWD"
        );
        assert_eq!(
            Money::new(u64::MAX, 4, "CLF").unwrap().to_string(),
            "1844674407370955.1615 CLF"
        );
        assert_eq!(euros.minor_units(), 1250);
        assert_eq!(euros.currency(), "EUR");
    }

    #[test]
    fn a_currency_must_be_three_capitals() {
        for code in ["eur", "EU", "EURO", "E1R", "", "€UR", "<b>"] {
            assert_eq!(
                Money::new(1, 2, code),
                Err(MoneyProblem::Currency),
                "{code}"
            );
        }
        assert_eq!(Money::new(1, 5, "EUR"), Err(MoneyProblem::Exponent));
    }

    #[test]
    fn names_and_messages_are_capped_on_characters() {
        let long = "é".repeat(MAX_ALERT_NAME_CHARS + 10);
        let event = AlertEvent::new(
            twitch(),
            AlertKind::Follow,
            &long,
            UnixMillis::from_millis(0),
        );
        assert_eq!(event.name().chars().count(), MAX_ALERT_NAME_CHARS);
        let message = "😀".repeat(MAX_ALERT_MESSAGE_CHARS + 1);
        let event = event.with_message(&message);
        assert_eq!(
            event.message().map(|text| text.chars().count()),
            Some(MAX_ALERT_MESSAGE_CHARS)
        );
        assert_eq!(event.clone().with_message("").message(), None);
        assert_eq!(event.origin(), AlertOrigin::Provider);
    }

    #[test]
    fn debug_never_shows_a_name_or_a_message() {
        let event = AlertEvent::new(
            twitch(),
            AlertKind::Cheer { bits: 10 },
            "secret-viewer",
            UnixMillis::from_millis(0),
        )
        .with_message("private words");
        let printed = format!("{event:?}");
        assert!(!printed.contains("secret-viewer"), "{printed}");
        assert!(!printed.contains("private"), "{printed}");
        assert!(printed.contains("name_chars: 13"), "{printed}");
    }

    #[test]
    fn a_test_alert_names_nobody_and_says_so() {
        for tag in AlertKindTag::ALL {
            let event = AlertEvent::test(tag, twitch(), UnixMillis::from_millis(7));
            assert_eq!(event.kind().tag(), tag);
            assert_eq!(event.origin(), AlertOrigin::Test);
            assert_eq!(event.name(), "");
            assert_eq!(event.message(), None);
        }
        assert_eq!(
            AlertKindTag::Donation.sample(),
            AlertKind::Donation {
                amount: Money::new(500, 2, "USD").unwrap()
            }
        );
    }

    #[test]
    fn follows_and_one_viewers_gifts_are_told_together() {
        let at = UnixMillis::from_millis(0);
        let follow = |name| AlertEvent::new(twitch(), AlertKind::Follow, name, at);
        assert!(follow("a").absorbs(&follow("b")));
        let elsewhere = AlertEvent::new(PlatformId::new("youtube"), AlertKind::Follow, "b", at);
        assert!(!follow("a").absorbs(&elsewhere));
        assert!(!follow("a").absorbs(&AlertEvent::test(AlertKindTag::Follow, twitch(), at)));

        let gifts = |name, count| {
            AlertEvent::new(twitch(), AlertKind::GiftedSubscriptions { count }, name, at)
        };
        let mut first = gifts("gifter", 5);
        assert!(first.absorbs(&gifts("gifter", 1)));
        assert!(!first.absorbs(&gifts("other", 1)));
        first.absorb(&gifts("gifter", 3));
        assert_eq!(first.kind(), &AlertKind::GiftedSubscriptions { count: 8 });

        let raid = AlertEvent::new(twitch(), AlertKind::Raid { viewers: 3 }, "x", at);
        assert!(!raid.absorbs(&raid.clone()));
    }

    #[test]
    fn what_a_moderator_removed_is_taken_back() {
        let id = |value: &str| ProviderId::new(value).unwrap();
        let cheer = || {
            let at = UnixMillis::from_millis(0);
            AlertEvent::new(twitch(), AlertKind::Cheer { bits: 5 }, "ada", at)
                .with_message("rude words")
                .with_ids(Some(id("m-1")), Some(id("u-1")))
        };
        let mut other = cheer();
        for (platform, moderated) in [
            (twitch(), Moderated::Message(&id("m-2"))),
            (twitch(), Moderated::Author(&id("m-1"))),
            (PlatformId::new("youtube"), Moderated::Message(&id("m-1"))),
            (PlatformId::new("youtube"), Moderated::Everything),
        ] {
            assert_eq!(other.take_back(&platform, moderated), TakenBack::Nothing);
        }
        assert_eq!(other, cheer());
        for moderated in [Moderated::Message(&id("m-1")), Moderated::Everything] {
            let mut event = cheer();
            assert_eq!(event.take_back(&twitch(), moderated), TakenBack::Words);
            assert_eq!((event.name(), event.message()), ("ada", None));
            assert_eq!(event.take_back(&twitch(), moderated), TakenBack::Nothing);
        }
        assert_eq!(
            cheer().take_back(&twitch(), Moderated::Author(&id("u-1"))),
            TakenBack::Whole
        );
        let mut test = AlertEvent::test(AlertKindTag::Cheer, twitch(), UnixMillis::from_millis(0));
        assert_eq!(
            test.take_back(&twitch(), Moderated::Everything),
            TakenBack::Nothing
        );
    }

    #[test]
    fn only_some_kinds_carry_a_message() {
        let carrying: Vec<AlertKindTag> = AlertKindTag::ALL
            .into_iter()
            .filter(|tag| tag.carries_message())
            .collect();
        assert_eq!(
            carrying,
            [
                AlertKindTag::Subscription,
                AlertKindTag::Cheer,
                AlertKindTag::Donation
            ]
        );
    }
}
