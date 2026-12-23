//! What an alert widget draws: the sentence of the alert and the viewer's
//! message, safe to show to the audience.
//!
//! Three steps, in this order, for each string a viewer wrote:
//!
//! 1. [`display_text`] without a cap: no control character, no
//!    bidirectional override, one line (ADR-0214).
//! 2. [`SecretMask::apply`]: a secret Open Record knows (a stream key the
//!    caller passes) and any word shaped like a key or a token is replaced
//!    by [`MASK`]. Masking comes before the cut, so a cut cannot leave half
//!    a secret on screen.
//! 3. [`display_text`] again with the cap of what is drawn.
//!
//! The name then goes in the widget's sentence ([`AlertPhrases`]) by one
//! pass over the sentence: a name holding `{count}` stays those
//! characters, it does not take the number.

use std::fmt;

use super::event::{AlertKind, AlertKindTag, AlertOrigin};
use super::queue::PlayingAlert;
use crate::chat::sanitize::display_text;
use crate::platform::PlatformId;

/// Most characters of a name drawn.
pub const MAX_SHOWN_NAME_CHARS: usize = 32;

/// Most characters of a message drawn.
pub const MAX_SHOWN_MESSAGE_CHARS: usize = 140;

/// What a masked secret is drawn as.
pub const MASK: &str = "\u{2022}\u{2022}\u{2022}";

/// Shortest secret [`SecretMask`] looks for: shorter strings would mask
/// ordinary words.
const MIN_SECRET_CHARS: usize = 8;

/// Shortest word taken for a key or a token on its shape alone.
const MIN_TOKEN_CHARS: usize = 20;

/// A large cap, for the first pass of [`display_text`], which only cleans.
const NO_CAP: usize = usize::MAX;

/// The secrets an alert must never show, and the rule that hides words
/// shaped like one.
///
/// A word is shaped like a key or a token when it has at least twenty
/// characters, all ASCII letters, digits, `_`, `-`, `.`, `+`, `/` or `=`,
/// with both a letter and a digit, once the punctuation around it is set
/// aside: `live_123456789_AbCdEf…`, base64. Long words of a language have
/// no digit; links have a `:` and stay.
#[derive(Clone, Default)]
pub struct SecretMask {
    secrets: Vec<String>,
}

impl SecretMask {
    /// A mask hiding `secrets` (stream keys, tokens) wherever they appear,
    /// as well as every word shaped like one. Secrets shorter than eight
    /// characters are left out.
    #[must_use]
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Self {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .filter(|secret| secret.chars().count() >= MIN_SECRET_CHARS)
            .collect();
        // Longest first, so that a secret holding another is hidden whole.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        Self { secrets }
    }

    /// `text` with every known secret and every word shaped like one
    /// replaced by [`MASK`].
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for secret in &self.secrets {
            if text.contains(secret.as_str()) {
                text = text.replace(secret.as_str(), MASK);
            }
        }
        let mut out = String::with_capacity(text.len());
        let mut word_start = None;
        for (at, c) in text.char_indices() {
            if c.is_whitespace() {
                if let Some(start) = word_start.take() {
                    push_word(&mut out, &text[start..at]);
                }
                out.push(c);
            } else if word_start.is_none() {
                word_start = Some(at);
            }
        }
        if let Some(start) = word_start {
            push_word(&mut out, &text[start..]);
        }
        out
    }
}

impl fmt::Debug for SecretMask {
    // Never the secrets themselves.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretMask")
            .field("secrets", &self.secrets.len())
            .finish()
    }
}

/// Punctuation around a word that is not part of it.
const AROUND: &[char] = &[
    ',', ';', ':', '!', '?', '(', ')', '[', ']', '{', '}', '<', '>', '"', '\'', '.',
];

/// `word`, with [`MASK`] in place of its core when that is shaped like a
/// key or a token; the punctuation around it stays.
fn push_word(out: &mut String, word: &str) {
    let core = word.trim_matches(AROUND);
    if core.is_empty() || !token_shaped(core) {
        out.push_str(word);
        return;
    }
    let start = word.len() - word.trim_start_matches(AROUND).len();
    out.push_str(&word[..start]);
    out.push_str(MASK);
    out.push_str(&word[start + core.len()..]);
}

/// Whether `word` looks like a key or a token, see [`SecretMask`].
fn token_shaped(word: &str) -> bool {
    word.len() >= MIN_TOKEN_CHARS
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.+/=".contains(&b))
        && word.bytes().any(|b| b.is_ascii_digit())
        && word.bytes().any(|b| b.is_ascii_alphabetic())
}

/// `text` safe to draw on one line, secrets masked, cut to `max`
/// characters.
fn shown(text: &str, mask: &SecretMask, max: usize) -> String {
    display_text(&mask.apply(&display_text(text, NO_CAP)), max)
}

/// The sentences of an alert widget, one per kind, in the language of the
/// widget. Each may hold fields in braces: `{name}` (the viewer or the
/// channel), `{count}`, `{months}`, `{viewers}`, `{bits}` and
/// `{amount}`. A field a kind does not have stays as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertPhrases {
    /// One follow: `{name}`.
    pub follow: String,
    /// Several follows told together: `{name}` (the first) and `{count}`.
    pub follows: String,
    /// Two follows told together: `{name}` (the first).
    pub follow_and_one: String,
    /// A new subscription: `{name}`.
    pub subscription: String,
    /// Another month of a subscription: `{name}` and `{months}`.
    pub resubscription: String,
    /// A subscription someone else paid for: `{name}` (who received it).
    pub gifted_subscription: String,
    /// Gifts of subscriptions: `{name}` (who gave) and `{count}`.
    pub gifted_subscriptions: String,
    /// One subscription given: `{name}` (who gave).
    pub one_subscription_given: String,
    /// A raid: `{name}` (the channel) and `{viewers}`.
    pub raid: String,
    /// A raid of one viewer: `{name}` (the channel).
    pub raid_of_one: String,
    /// A cheer: `{name}` and `{bits}`.
    pub cheer: String,
    /// A cheer of one bit: `{name}`.
    pub cheer_of_one: String,
    /// Money given: `{name}` and `{amount}`.
    pub donation: String,
    /// The name a test alert shows instead of a viewer's.
    pub test_name: String,
    /// The message a test alert of a kind that carries one shows.
    pub test_message: String,
}

impl AlertPhrases {
    /// The English sentences.
    #[must_use]
    pub fn english() -> Self {
        Self {
            follow: "{name} followed".into(),
            follows: "{name} and {count} others followed".into(),
            follow_and_one: "{name} and 1 other followed".into(),
            subscription: "{name} subscribed".into(),
            resubscription: "{name} subscribed for {months} months".into(),
            gifted_subscription: "{name} received a subscription".into(),
            gifted_subscriptions: "{name} gave {count} subscriptions".into(),
            one_subscription_given: "{name} gave 1 subscription".into(),
            raid: "{name} is raiding with {viewers} viewers".into(),
            raid_of_one: "{name} is raiding with 1 viewer".into(),
            cheer: "{name} cheered {bits} bits".into(),
            cheer_of_one: "{name} cheered 1 bit".into(),
            donation: "{name} gave {amount}".into(),
            test_name: "Test viewer".into(),
            test_message: "This is a test alert.".into(),
        }
    }
}

impl Default for AlertPhrases {
    fn default() -> Self {
        Self::english()
    }
}

/// What an alert widget draws for the alert shown.
#[derive(Clone, PartialEq, Eq)]
pub struct AlertCard {
    /// The platform, for its badge.
    pub platform: PlatformId,
    /// The kind, for its accent.
    pub kind: AlertKindTag,
    /// The sentence, with the name in it.
    pub headline: String,
    /// The viewer's message, when the alert has one and the widget shows
    /// it.
    pub message: Option<String>,
    /// Whether it is a test alert.
    pub test: bool,
}

impl AlertCard {
    /// The card of `alert` in `phrases`, its strings cleaned and masked by
    /// `mask`, with its message only when `with_message`.
    #[must_use]
    pub fn new(
        alert: &PlayingAlert,
        phrases: &AlertPhrases,
        mask: &SecretMask,
        with_message: bool,
    ) -> Self {
        let event = alert.event();
        let test = event.origin() == AlertOrigin::Test;
        let name = if test {
            shown(&phrases.test_name, mask, MAX_SHOWN_NAME_CHARS)
        } else {
            shown(event.name(), mask, MAX_SHOWN_NAME_CHARS)
        };
        let others = alert.count().saturating_sub(1);
        let (phrase, number) = match *event.kind() {
            AlertKind::Follow if others == 1 => (&phrases.follow_and_one, String::new()),
            AlertKind::Follow if others > 0 => (&phrases.follows, others.to_string()),
            AlertKind::Follow => (&phrases.follow, String::new()),
            AlertKind::Subscription { gifted: true, .. } => {
                (&phrases.gifted_subscription, String::new())
            }
            AlertKind::Subscription { months, .. } if months > 1 => {
                (&phrases.resubscription, months.to_string())
            }
            AlertKind::Subscription { .. } => (&phrases.subscription, String::new()),
            AlertKind::GiftedSubscriptions { count: 1 } => {
                (&phrases.one_subscription_given, String::new())
            }
            AlertKind::GiftedSubscriptions { count } => {
                (&phrases.gifted_subscriptions, count.to_string())
            }
            AlertKind::Raid { viewers: 1 } => (&phrases.raid_of_one, String::new()),
            AlertKind::Raid { viewers } => (&phrases.raid, viewers.to_string()),
            AlertKind::Cheer { bits: 1 } => (&phrases.cheer_of_one, String::new()),
            AlertKind::Cheer { bits } => (&phrases.cheer, bits.to_string()),
            AlertKind::Donation { amount } => (&phrases.donation, amount.to_string()),
        };
        let field = match *event.kind() {
            AlertKind::Follow | AlertKind::GiftedSubscriptions { .. } => "count",
            AlertKind::Subscription { .. } => "months",
            AlertKind::Raid { .. } => "viewers",
            AlertKind::Cheer { .. } => "bits",
            AlertKind::Donation { .. } => "amount",
        };
        let headline = fill(phrase, &[("name", &name), (field, &number)]);
        let tag = event.kind().tag();
        let message = if !with_message || !tag.carries_message() {
            None
        } else if test {
            Some(shown(&phrases.test_message, mask, MAX_SHOWN_MESSAGE_CHARS))
        } else {
            event
                .message()
                .map(|text| shown(text, mask, MAX_SHOWN_MESSAGE_CHARS))
                .filter(|text| !text.trim().is_empty())
        };
        Self {
            platform: event.platform().clone(),
            kind: tag,
            headline,
            message,
            test,
        }
    }
}

impl fmt::Debug for AlertCard {
    // Untrusted content: sizes only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlertCard")
            .field("platform", &self.platform)
            .field("kind", &self.kind)
            .field("headline_chars", &self.headline.chars().count())
            .field(
                "message_chars",
                &self.message.as_ref().map(|text| text.chars().count()),
            )
            .field("test", &self.test)
            .finish()
    }
}

/// `template` with each `{field}` of `values` replaced, in one pass over
/// the template: the values are never read for fields themselves.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let known = after.find('}').and_then(|close| {
            let field = &after[..close];
            values
                .iter()
                .find(|(name, value)| *name == field && !value.is_empty())
                .map(|(_, value)| (*value, close))
        });
        if let Some((value, close)) = known {
            out.push_str(value);
            rest = &after[close + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::alert::{AlertEvent, AlertPacing, AlertQueue, Money};
    use crate::chat::UnixMillis;

    fn twitch() -> PlatformId {
        PlatformId::new("twitch")
    }

    /// The card of the first alert of `events`, as a queue plays it.
    fn card_of(events: Vec<AlertEvent>, mask: &SecretMask) -> AlertCard {
        let mut queue = AlertQueue::new(AlertPacing::default());
        for event in events {
            queue.push(event);
        }
        let playing = queue.advance(Duration::ZERO).expect("an alert");
        AlertCard::new(playing, &AlertPhrases::english(), mask, true)
    }

    fn one(kind: AlertKind, name: &str) -> AlertCard {
        card_of(
            vec![AlertEvent::new(
                twitch(),
                kind,
                name,
                UnixMillis::from_millis(0),
            )],
            &SecretMask::default(),
        )
    }

    #[test]
    fn each_kind_has_its_sentence() {
        let cases = [
            (AlertKind::Follow, "ada followed"),
            (
                AlertKind::Subscription {
                    months: 1,
                    gifted: false,
                },
                "ada subscribed",
            ),
            (
                AlertKind::Subscription {
                    months: 7,
                    gifted: false,
                },
                "ada subscribed for 7 months",
            ),
            (
                AlertKind::Subscription {
                    months: 1,
                    gifted: true,
                },
                "ada received a subscription",
            ),
            (
                AlertKind::GiftedSubscriptions { count: 5 },
                "ada gave 5 subscriptions",
            ),
            (
                AlertKind::Raid { viewers: 42 },
                "ada is raiding with 42 viewers",
            ),
            (AlertKind::Cheer { bits: 100 }, "ada cheered 100 bits"),
            (
                AlertKind::GiftedSubscriptions { count: 1 },
                "ada gave 1 subscription",
            ),
            (
                AlertKind::Raid { viewers: 1 },
                "ada is raiding with 1 viewer",
            ),
            (AlertKind::Cheer { bits: 1 }, "ada cheered 1 bit"),
            (
                AlertKind::Donation {
                    amount: Money::new(1250, 2, "EUR").unwrap(),
                },
                "ada gave 12.50 EUR",
            ),
        ];
        for (kind, expected) in cases {
            assert_eq!(one(kind, "ada").headline, expected);
        }
    }

    #[test]
    fn coalesced_follows_say_how_many_others() {
        let follow = |name: &str| {
            AlertEvent::new(
                twitch(),
                AlertKind::Follow,
                name,
                UnixMillis::from_millis(0),
            )
        };
        let two = card_of(vec![follow("ada"), follow("bob")], &SecretMask::default());
        assert_eq!(two.headline, "ada and 1 other followed");
        let card = card_of(
            vec![follow("ada"), follow("bob"), follow("cy")],
            &SecretMask::default(),
        );
        assert_eq!(card.headline, "ada and 2 others followed");
    }

    #[test]
    fn a_name_cannot_fill_a_field() {
        let card = one(AlertKind::Raid { viewers: 3 }, "{viewers}{count}{name}{");
        assert_eq!(
            card.headline,
            "{viewers}{count}{name}{ is raiding with 3 viewers"
        );
        assert_eq!(fill("{unknown} {name}", &[("name", "x")]), "{unknown} x");
        assert_eq!(fill("{{name}}", &[("name", "x")]), "{x}");
        assert_eq!(fill("open {", &[]), "open {");
    }

    #[test]
    fn names_and_messages_are_cleaned_and_cut() {
        let name = format!("\u{202e}evil\nname{}", "x".repeat(100));
        let event = AlertEvent::new(
            twitch(),
            AlertKind::Cheer { bits: 1 },
            &name,
            UnixMillis::from_millis(0),
        )
        .with_message(&format!("line\r\nbreak \u{1b}[31m {}", "y ".repeat(200)));
        let card = card_of(vec![event], &SecretMask::default());
        let shown_name = card.headline.split(" cheered").next().unwrap();
        assert!(shown_name.starts_with("evil name"));
        assert_eq!(shown_name.chars().count(), MAX_SHOWN_NAME_CHARS);
        let message = card.message.unwrap();
        assert!(message.starts_with("line break [31m y y"));
        assert_eq!(message.chars().count(), MAX_SHOWN_MESSAGE_CHARS);
        assert!(!message.chars().any(char::is_control));
    }

    #[test]
    fn known_secrets_and_token_shaped_words_are_masked() {
        let key = "live_123456789_AbCdEfGhIjKlMnOp";
        let mask = SecretMask::new(["hunter2hunter2".to_owned(), "short".to_owned()]);
        assert_eq!(
            mask.apply(&format!("my key is {key}, ok")),
            format!("my key is {MASK}, ok")
        );
        assert_eq!(mask.apply(&format!("({key})")), format!("({MASK})"));
        // A known secret inside other text, even short of a word's shape.
        assert_eq!(mask.apply("pass=hunter2hunter2!"), format!("pass={MASK}!"));
        // Short secrets are not looked for; ordinary words stay.
        assert_eq!(mask.apply("short words"), "short words");
        for word in [
            "Donaudampfschifffahrtsgesellschaft",
            "https://example.invalid/a1b2c3d4e5f6g7h8",
            "12345678901234567890123",
            "thanks for the stream 2024!",
        ] {
            assert_eq!(mask.apply(word), word);
        }
        for token in [
            "oauth2_abcdefghij0123456789",
            "dGhpcyBpcyBhIHRva2VuMTIz==",
            "sk-proj-0123456789abcdefABCDEF",
        ] {
            assert_eq!(mask.apply(token), MASK, "{token}");
        }
        assert_eq!(format!("{mask:?}"), "SecretMask { secrets: 1 }");
    }

    #[test]
    fn masking_comes_before_the_cut() {
        let secret = "s3cr3t-value-0123456789";
        let mask = SecretMask::new([secret.to_owned()]);
        // The secret starts where the cut falls: none of it is drawn.
        let padding = "a ".repeat((MAX_SHOWN_MESSAGE_CHARS - 4) / 2);
        let event = AlertEvent::new(
            twitch(),
            AlertKind::Donation {
                amount: Money::new(1, 2, "EUR").unwrap(),
            },
            "ada",
            UnixMillis::from_millis(0),
        )
        .with_message(&format!("{padding}{secret}"));
        let message = card_of(vec![event], &mask).message.unwrap();
        assert!(!message.contains("s3c"), "{message}");
    }

    #[test]
    fn a_test_alert_shows_the_widgets_placeholders() {
        let mut queue = AlertQueue::new(AlertPacing::default());
        queue.push(AlertEvent::test(
            AlertKindTag::Donation,
            twitch(),
            UnixMillis::from_millis(0),
        ));
        let playing = queue.advance(Duration::ZERO).unwrap();
        let phrases = AlertPhrases {
            test_name: "Spectateur test".into(),
            test_message: "Ceci est une alerte de test.".into(),
            donation: "{name} a donné {amount}".into(),
            ..AlertPhrases::english()
        };
        let card = AlertCard::new(playing, &phrases, &SecretMask::default(), true);
        assert_eq!(card.headline, "Spectateur test a donné 5.00 USD");
        assert_eq!(
            card.message.as_deref(),
            Some("Ceci est une alerte de test.")
        );
        assert!(card.test);
        let without = AlertCard::new(playing, &phrases, &SecretMask::default(), false);
        assert_eq!(without.message, None);
    }

    #[test]
    fn kinds_without_a_message_never_show_one() {
        let event = AlertEvent::new(
            twitch(),
            AlertKind::Raid { viewers: 1 },
            "ada",
            UnixMillis::from_millis(0),
        )
        .with_message("hello");
        assert_eq!(card_of(vec![event], &SecretMask::default()).message, None);
        let blank = AlertEvent::new(
            twitch(),
            AlertKind::Cheer { bits: 1 },
            "ada",
            UnixMillis::from_millis(0),
        )
        .with_message("\u{202e}\n");
        assert_eq!(card_of(vec![blank], &SecretMask::default()).message, None);
    }

    #[test]
    fn debug_never_shows_the_text() {
        let card = one(AlertKind::Follow, "secret-viewer");
        let printed = format!("{card:?}");
        assert!(!printed.contains("secret-viewer"), "{printed}");
    }
}
