//! Chat providers (TASK.md section 10, ADR-0214).
//!
//! A [`ChatProvider`] joins one channel's chat on one platform and hands
//! what happens there to a [`ChatSink`] as [`ChatEvent`]s: messages, the
//! provider's deletions, and the state of the connection. The returned
//! [`ChatConnection`] sends messages, when the provider and the sign-in
//! allow it, and leaves the chat when dropped.
//!
//! # Threads
//!
//! [`ChatProvider::join`] returns at once: the adapter connects, reads and
//! reconnects on its own thread and reports progress with
//! [`ChatEvent::Status`]. [`ChatSink::deliver`] is called from that thread
//! and must not block. Dropping the connection stops the thread and waits
//! for it, so an adapter must notice a stop within a fraction of a second.
//! A connection may be dropped from its own adapter thread (when a sink
//! call releases the last reference to its owner); it must then stop
//! without waiting for itself.
//!
//! # Untrusted content
//!
//! Everything a provider sends is data written by strangers. Adapters
//! never log a message, an author, a channel name or a provider
//! identifier, and their errors never repeat one.

mod pictures;
mod sign_in;

use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::alert::AlertEvent;
use openrecord_domain::chat::{ChatMessage, ProviderId, RateLimit, Segment, UnixMillis};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{ChatLineLook, ChatWidget};
use openrecord_media_core::VideoFrame;
use thiserror::Error;

pub use pictures::{NoPictures, PictureFetchError, PictureFetcher};
pub use sign_in::{ChatSignIn, ChatSignIns, NoSignIns};

/// What a provider's chat allows Open Record to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChatCapabilities {
    /// Whether messages can be read.
    pub read: bool,
    /// Whether messages can be sent with the current sign-in.
    pub write: bool,
    /// Most characters the provider accepts in one message.
    pub max_outgoing_chars: usize,
    /// How often messages may be sent to one channel.
    pub rate_limit: RateLimit,
}

impl ChatCapabilities {
    /// Read only, with a limit that never matters since nothing is sent.
    #[must_use]
    pub const fn read_only() -> Self {
        Self {
            read: true,
            write: false,
            max_outgoing_chars: 0,
            rate_limit: RateLimit::new(NonZeroU32::MIN, Duration::from_secs(1)),
        }
    }
}

/// Why chat could not be joined, or a message not sent. The messages never
/// repeat a channel name or a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ChatError {
    /// The channel name is not one the provider could have.
    #[error("This channel name is not valid for this platform.")]
    InvalidChannel,
    /// No chat of this channel is joined.
    #[error("This channel's chat is not connected.")]
    NotJoined,
    /// The provider lets Open Record read this chat but not write to it.
    #[error("This chat can be read but not written to.")]
    ReadOnly,
    /// Writing needs a sign-in that is not there.
    #[error("Sign in to this platform to write in its chat.")]
    NotSignedIn,
    /// The message is longer than the provider accepts.
    #[error("The message is longer than {max} characters.")]
    TooLong {
        /// The provider's cap, in characters.
        max: usize,
    },
    /// Sending now would pass the provider's rate limit.
    #[error("Too many messages: wait {} s.", retry_after.as_secs().max(1))]
    RateLimited {
        /// How long to wait before the next message.
        retry_after: Duration,
    },
    /// The server could not be reached or the connection broke.
    #[error("The chat server could not be reached.")]
    Network,
    /// The secure connection failed.
    #[error("The secure connection to the chat server failed.")]
    Tls,
    /// The server's certificate was not trusted.
    #[error("The chat server's certificate is not trusted.")]
    Certificate,
    /// The server refused the sign-in or the channel.
    #[error("The chat server refused the connection.")]
    Refused,
    /// The server sent something the adapter does not understand.
    #[error("The chat server answered in an unexpected way.")]
    Protocol,
    /// The connection is closed.
    #[error("The chat connection is closed.")]
    Closed,
    /// The platform's daily allowance for this app is used up.
    #[error("The platform's daily limit for this chat is used up.")]
    QuotaUsed,
}

/// The state of one chat connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChatStatus {
    /// Connecting or joining for the first time.
    Connecting,
    /// Joined: messages arrive.
    Joined,
    /// The platform opens this chat with the live stream, which has not
    /// started: the adapter looks again now and then.
    NotLive,
    /// The connection was lost or the server asked to reconnect; the
    /// adapter is trying again.
    Reconnecting {
        /// Attempts made since the last time the chat was joined.
        attempt: u32,
        /// Why the connection was lost.
        cause: ChatError,
    },
    /// The adapter gave up and will not try again.
    Failed(ChatError),
}

/// What happened in a chat.
#[derive(Clone, PartialEq, Eq)]
pub enum ChatEvent {
    /// A message was written.
    Message(ChatMessage),
    /// A moderator deleted the message with this provider identifier.
    MessageDeleted(ProviderId),
    /// Every message of the user with this provider identifier was
    /// removed (a timeout or a ban).
    UserCleared(ProviderId),
    /// The whole chat was cleared.
    ChatCleared,
    /// Something an alert widget shows happened: a subscription, a raid, a
    /// cheer, a paid message (ADR-0305).
    Alert(AlertEvent),
    /// A message handed to [`ChatConnection::send`] did not reach the
    /// chat after all, and why.
    NotSent(ChatError),
    /// Whether the linked account's sign-in works: `false` once the
    /// platform refused it, or no token could be had, and the chat is only
    /// read; `true` when it works again after that. An adapter says so only
    /// for a chat it joined with an account.
    SignedIn(bool),
    /// The connection changed state.
    Status(ChatStatus),
}

impl fmt::Debug for ChatEvent {
    // Message content is kept out by `ChatMessage`'s own `Debug`;
    // identifiers by `ProviderId`'s.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message(message) => f.debug_tuple("Message").field(message).finish(),
            Self::MessageDeleted(id) => f.debug_tuple("MessageDeleted").field(id).finish(),
            Self::UserCleared(id) => f.debug_tuple("UserCleared").field(id).finish(),
            Self::ChatCleared => f.write_str("ChatCleared"),
            Self::Alert(alert) => f.debug_tuple("Alert").field(alert).finish(),
            Self::NotSent(error) => f.debug_tuple("NotSent").field(error).finish(),
            Self::SignedIn(works) => f.debug_tuple("SignedIn").field(works).finish(),
            Self::Status(status) => f.debug_tuple("Status").field(status).finish(),
        }
    }
}

/// Receives what happens in one joined chat.
pub trait ChatSink: Send + Sync {
    /// Take `event`. Called from the adapter's thread; never blocks.
    fn deliver(&self, event: ChatEvent);
}

/// A joined chat. Dropping it leaves the chat and stops the adapter's
/// thread.
pub trait ChatConnection: Send {
    /// Send `text` to the chat. The caller has checked it against
    /// [`ChatCapabilities`]; the adapter checks again and refuses what the
    /// provider would refuse. Returns at once: a message taken here that
    /// does not reach the chat is reported with [`ChatEvent::NotSent`].
    fn send(&mut self, text: &str) -> Result<(), ChatError>;
}

/// One platform's chat.
pub trait ChatProvider: Send + Sync {
    /// The platform.
    fn platform(&self) -> PlatformId;

    /// What the provider allows without knowing the channel.
    fn capabilities(&self) -> ChatCapabilities;

    /// What the provider allows in `channel`'s chat with the current
    /// sign-in. May read the credential store, never the network.
    fn capabilities_in(&self, channel: &str) -> ChatCapabilities {
        let _ = channel;
        self.capabilities()
    }

    /// Start joining `channel`'s chat, delivering its events to `sink`.
    /// Returns at once; fails only when `channel` cannot be a channel of
    /// this provider.
    fn join(
        &self,
        channel: &str,
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError>;
}

/// One message as a chat widget draws it (ADR-0232). Every string has
/// passed through [`openrecord_domain::chat::sanitize::display_text`]:
/// no control character, no bidirectional override, capped.
#[derive(Clone, PartialEq, Eq)]
pub struct WidgetLine {
    /// Its platform, for the badge.
    pub platform: PlatformId,
    /// The author's name.
    pub author: String,
    /// The author's name colour, `0xRRGGBB`, if the platform gives one.
    pub author_rgb: Option<u32>,
    /// The content: text, and emotes drawn as their code.
    pub segments: Vec<Segment>,
    /// How far it has come in or gone, at the moment drawn.
    pub look: ChatLineLook,
}

impl fmt::Debug for WidgetLine {
    // Untrusted content: sizes only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetLine")
            .field("platform", &self.platform)
            .field("author_chars", &self.author.chars().count())
            .field("segments", &self.segments.len())
            .finish_non_exhaustive()
    }
}

/// Draws chat widget sources (ADR-0232).
pub trait ChatWidgetRenderer: Send + Sync {
    /// Draw `lines` (oldest first) with `widget`'s look into an RGBA8
    /// frame with straight alpha, exactly `widget.size`. The newest line
    /// is at the bottom; lines that do not fit are left out from the top,
    /// and a line wider than the widget is cut at its right edge. Each line
    /// is drawn as its [`WidgetLine::look`] says.
    ///
    /// # Errors
    ///
    /// Why the widget cannot be drawn (no font), in one sentence for the
    /// user that never quotes a message.
    fn render(&self, widget: &ChatWidget, lines: &[WidgetLine]) -> Result<VideoFrame, String>;
}

/// The local time zone, for drawing chat timestamps as the clock on the
/// wall shows them.
pub trait LocalClock: Send + Sync {
    /// Minutes east of UTC at `at`, or `None` when the time zone is not
    /// known.
    fn utc_offset_minutes(&self, at: UnixMillis) -> Option<i32>;
}

/// A clock that knows no time zone: timestamps are drawn in UTC, and
/// said to be.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnknownLocalClock;

impl LocalClock for UnknownLocalClock {
    fn utc_offset_minutes(&self, _: UnixMillis) -> Option<i32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::chat::{ChatAuthor, Segment, UnixMillis};

    use super::*;

    #[test]
    fn errors_never_repeat_content() {
        let shown = ChatError::RateLimited {
            retry_after: Duration::from_millis(200),
        }
        .to_string();
        assert_eq!(shown, "Too many messages: wait 1 s.");
        assert_eq!(
            ChatError::TooLong { max: 500 }.to_string(),
            "The message is longer than 500 characters."
        );
    }

    #[test]
    fn debug_of_an_event_shows_no_content() {
        let message = ChatMessage::new(
            PlatformId::new("twitch"),
            UnixMillis::from_millis(0),
            ChatAuthor::new("secret-name"),
            [Segment::Text("secret-text".to_owned())],
        );
        let events = [
            ChatEvent::Message(message),
            ChatEvent::MessageDeleted(ProviderId::new("secret-id").expect("valid")),
            ChatEvent::UserCleared(ProviderId::new("secret-user").expect("valid")),
        ];
        for event in events {
            let debug = format!("{event:?}");
            assert!(!debug.contains("secret"), "{debug}");
        }
    }

    #[test]
    fn read_only_capabilities_write_nothing() {
        let capabilities = ChatCapabilities::read_only();
        assert!(capabilities.read);
        assert!(!capabilities.write);
        assert_eq!(capabilities.max_outgoing_chars, 0);
    }
}
