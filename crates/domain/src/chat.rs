//! Chat Global core model (TASK.md section 10).
//!
//! Chat messages from several providers end up in one [`ChatHistory`]:
//!
//! - A [`ChatMessage`] carries the platform it came from (its badge), the
//!   provider's timestamp, an [`ChatAuthor`] and its content as
//!   [`Segment`]s: plain text and emotes.
//! - [`ChatHistory`] keeps at most a fixed number of messages and drops
//!   the oldest one when a new one arrives at capacity.
//! - [`ChatFilter`] picks messages by platform, text, user and links
//!   without changing the history.
//! - [`ChatHistory::delete_message`], [`ChatHistory::delete_by_author`]
//!   and [`ChatHistory::delete_platform`] apply a provider's moderation:
//!   the messages stay in place, marked deleted, without content.
//! - [`ChatTitle`] names the chat after a provider only when exactly that
//!   provider is selected.
//! - [`OutgoingSelector`] holds the channels an outgoing message goes to,
//!   and [`OutgoingSelector::compose`] checks a message before an adapter
//!   sends it; a [`RateLimiter`] per chat keeps sending under the
//!   provider's cap.
//!
//! # Untrusted content
//!
//! Everything in a message (text, author name, emote codes, image
//! references) comes from strangers on the internet. The model keeps it as
//! data and never interprets it: no markup, no format strings, no escape
//! sequences, no URL parsing (the links filter only looks for `http://`,
//! `https://` and `www.`, see [`contains_link`]), no fetching. Control
//! characters and bidirectional overrides are kept as received in the
//! history; whoever draws a message draws [`sanitize::display_text`] of
//! it, as plain text (ADR-0214). The only changes to stored content are
//! the size caps of [`limits`], applied on character boundaries, so a
//! hostile provider cannot make one message, or the history, grow
//! without bound, and the removal of a deleted message's content.
//!
//! The model is pure: no clock, no I/O. Timestamps are given by the
//! provider adapters as [`UnixMillis`]; message identifiers are allocated
//! by the history.

mod filter;
mod history;
pub mod limits;
mod links;
mod message;
mod outgoing;
mod rate_limit;
pub mod sanitize;
mod title;

pub use filter::{ChatFilter, LinkFilter};
pub use history::{ChatEntry, ChatHistory};
pub use links::contains_link;
pub use message::{
    AuthorBadge, ChatAuthor, ChatMessage, ChatMessageId, ImageRef, ProviderId, Segment, UnixMillis,
};
pub use outgoing::{ChatTarget, OutgoingError, OutgoingMessage, OutgoingSelector, SelectError};
pub use rate_limit::{RateLimit, RateLimiter};
pub use title::{ChatTitle, GLOBAL_TITLE};
