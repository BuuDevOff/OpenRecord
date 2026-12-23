//! Alerts: the follows, subscriptions, raids, cheers and donations a
//! stream receives, shown to the audience by an alert widget (TASK.md
//! 10.6, ADR-0239).
//!
//! - An [`AlertEvent`] is one thing that happened on one platform, from
//!   a provider ([`AlertOrigin::Provider`]) or made up on this computer to
//!   preview a widget ([`AlertOrigin::Test`], [`AlertEvent::test`]). A
//!   test event names no real viewer and reaches no platform.
//! - [`AlertQueue`] plays one alert at a time: each for a set time, a gap
//!   between two, at most a number of alerts in a window
//!   ([`RateLimit`](crate::chat::RateLimit)), a bounded backlog, and
//!   bursts coalesced (fifty follows become one alert that says fifty).
//! - [`AlertCard`] is what a widget draws: every string from a viewer made
//!   safe to draw ([`crate::chat::sanitize::display_text`]), cut to a few
//!   characters, and stripped of anything that looks like a secret
//!   ([`SecretMask`]), then put in the widget's sentence for the kind of
//!   alert ([`AlertPhrases`]) in one pass, so a name cannot add a field.
//!
//! # Untrusted content
//!
//! The name of whoever followed, subscribed or gave, and the message of a
//! donation or a cheer, come from strangers. They are kept as received
//! (capped) and never logged: `Debug` prints their sizes only. A widget is
//! seen by the audience, so whatever is drawn first goes through
//! [`AlertCard::new`].
//!
//! The model is pure: no clock, no I/O. Times are given by the caller.

mod card;
mod event;
mod queue;

pub use card::{
    AlertCard, AlertPhrases, SecretMask, MASK, MAX_SHOWN_MESSAGE_CHARS, MAX_SHOWN_NAME_CHARS,
};
pub use event::{
    AlertEvent, AlertKind, AlertKindTag, AlertOrigin, Moderated, Money, MoneyProblem,
    MAX_ALERT_MESSAGE_CHARS, MAX_ALERT_NAME_CHARS,
};
pub use queue::{AlertPacing, AlertQueue, PlayingAlert, Pushed, MAX_PENDING_ALERTS};
