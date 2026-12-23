//! The joined chats: one connection, its provider's capabilities and an
//! outgoing rate limiter per channel, and the sink that brings the
//! channel's events back to the service.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use openrecord_domain::chat::RateLimiter;
use openrecord_domain::platform::PlatformId;

use super::ChatService;
use crate::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatSink, ChatStatus,
};

/// A channel's chat on a platform. Channel names are compared trimmed and
/// in lower case: providers treat them without case.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ChannelKey {
    pub(super) platform: PlatformId,
    pub(super) channel: String,
}

impl ChannelKey {
    pub(super) fn new(platform: PlatformId, channel: &str) -> Self {
        Self {
            platform,
            channel: channel.trim().to_lowercase(),
        }
    }
}

impl fmt::Debug for ChannelKey {
    // A channel name can identify a person: keep it out of logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChannelKey")
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

/// What the service knows of a joined chat's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ChannelStatus {
    pub(super) status: ChatStatus,
    pub(super) readable: bool,
    pub(super) not_sent: Option<ChatError>,
    pub(super) signed_out: bool,
}

/// A joined chat.
pub(super) struct Joined {
    pub(super) connection: Box<dyn ChatConnection>,
    pub(super) capabilities: ChatCapabilities,
    pub(super) limiter: RateLimiter,
    pub(super) active: Arc<AtomicBool>,
}

impl Joined {
    /// Stop taking the channel's events, then leave it (dropping the
    /// connection waits for the adapter's thread).
    pub(super) fn close(self) {
        self.active.store(false, Ordering::Release);
        drop(self.connection);
    }
}

/// One joined channel's chat and its state.
#[derive(Clone, PartialEq, Eq)]
pub struct ChannelState {
    /// The platform.
    pub platform: PlatformId,
    /// The channel name, trimmed and in lower case.
    pub channel: String,
    /// The connection's state.
    pub status: ChatStatus,
    /// Whether its messages can be read: some platforms let an app write
    /// to a chat and not read it.
    pub readable: bool,
    /// Why the last message sent did not reach the chat, if it did not.
    pub not_sent: Option<ChatError>,
    /// Whether the linked account's sign-in stopped working: the chat is
    /// read, not written to, until it is joined anew.
    pub signed_out: bool,
}

impl fmt::Debug for ChannelState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChannelState")
            .field("platform", &self.platform)
            .field("status", &self.status)
            .field("readable", &self.readable)
            .field("not_sent", &self.not_sent)
            .field("signed_out", &self.signed_out)
            .finish_non_exhaustive()
    }
}

/// Brings one channel's events to the service while the channel is
/// joined. Holds the service weakly, so a forgotten adapter thread never
/// keeps it alive.
pub(super) struct ChannelSink {
    pub(super) service: Weak<ChatService>,
    pub(super) key: ChannelKey,
    pub(super) active: Arc<AtomicBool>,
}

impl ChatSink for ChannelSink {
    fn deliver(&self, event: ChatEvent) {
        if !self.active.load(Ordering::Acquire) {
            return;
        }
        if let Some(service) = self.service.upgrade() {
            service.apply(&self.key, event);
        }
    }
}
