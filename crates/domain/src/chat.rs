//! Chat Global core model (TASK.md section 10).
//!
//! Chat messages from several providers end up in one [`ChatHistory`]:
//!
//! - A [`ChatMessage`] carries the platform it came from (its badge), the
//!   provider's timestamp, an [`ChatAuthor`] and its content as
//!   [`Segment`]s: plain text and emotes.
//! - [`ChatHistory`] keeps at most a fixed number of messages and drops
//!   the oldest one when a new one arrives at capacity.
//! - [`ChatFilter`] picks messages by platform and by text without
//!   changing the history.
//! - [`ChatTitle`] names the chat after a provider only when exactly that
//!   provider is selected.
//! - [`OutgoingSelector`] holds the channels an outgoing message goes to,
//!   and [`OutgoingSelector::compose`] checks a message before an adapter
//!   sends it.
//!
//! # Untrusted content
//!
//! Everything in a message (text, author name, emote codes, image
//! references) comes from strangers on the internet. The model keeps it as
//! data and never interprets it: no markup, no format strings, no escape
//! sequences, no URL parsing, no fetching. Control characters and
//! bidirectional overrides are kept as received; whoever draws a message
//! must draw it as plain text. The only changes are the size caps of
//! [`limits`], applied on character boundaries, so a hostile provider
//! cannot make one message, or the history, grow without bound.
//!
//! The model is pure: no clock, no I/O. Timestamps are given by the
//! provider adapters as [`UnixMillis`]; message identifiers are allocated
//! by the history.

mod filter;
mod history;
pub mod limits;
mod message;
mod outgoing;
mod title;

pub use filter::ChatFilter;
pub use history::{ChatEntry, ChatHistory};
pub use message::{
    AuthorBadge, ChatAuthor, ChatMessage, ChatMessageId, ImageRef, Segment, UnixMillis,
};
pub use outgoing::{ChatTarget, OutgoingError, OutgoingMessage, OutgoingSelector, SelectError};
pub use title::{ChatTitle, GLOBAL_TITLE};
