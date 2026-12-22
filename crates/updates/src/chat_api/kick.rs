//! Kick: writing to a channel's chat with the account linked to it
//! (to be checked by the owner against <https://docs.kick.com/apis/chat>
//! and <https://docs.kick.com/apis/channels>).
//!
//! `GET /public/v1/channels` without a parameter gives the signed-in
//! user's own channel, whose `broadcaster_user_id` a message names; then
//! `POST /public/v1/chat` with `{"broadcaster_user_id", "content",
//! "type": "user"}` sends one, and answers with its `message_id`. The
//! sign-in must ask for [`KICK_CHAT_SCOPES`].
//!
//! Kick hands an app the messages of a chat through webhooks, to a public
//! web server a desktop app does not have: the chat is not read, and a
//! message sent is shown once Kick took it.

use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSignIns, ChatSink,
    ChatStatus,
};
use openrecord_domain::chat::{
    AuthorBadge, ChatAuthor, ChatMessage, ProviderId, RateLimit, Segment,
};
use openrecord_domain::platform::PlatformId;
use serde_json::json;

use super::{backoff, now_millis, start, Api, Joining, Session, Trouble};

const PLATFORM: &str = "kick";

/// The scopes a sign-in must ask for: to find the channel and to write.
pub const KICK_CHAT_SCOPES: [&str; 2] = ["channel:read", "chat:write"];

/// Most characters of one message.
const MAX_CHARS: usize = 500;

/// Kick documents no rate for this; the app keeps to 20 in 30 seconds.
const WRITER: ChatCapabilities = ChatCapabilities {
    read: false,
    write: true,
    max_outgoing_chars: MAX_CHARS,
    rate_limit: RateLimit::new(
        match NonZeroU32::new(20) {
            Some(messages) => messages,
            None => NonZeroU32::MIN,
        },
        Duration::from_secs(30),
    ),
};

/// Kick's chat, written to with the linked account.
pub struct KickChat {
    api: Api,
    sign_ins: Arc<dyn ChatSignIns>,
    /// The wait after a first failure.
    retry: Duration,
}

impl fmt::Debug for KickChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KickChat")
    }
}

impl KickChat {
    /// Kick's chat with the accounts of `sign_ins`.
    #[must_use]
    pub fn new(sign_ins: Arc<dyn ChatSignIns>) -> Self {
        Self {
            api: Api::https("https://api.kick.com"),
            sign_ins,
            retry: Duration::from_secs(1),
        }
    }

    #[cfg(test)]
    pub(super) fn for_tests(base: String, sign_ins: Arc<dyn ChatSignIns>) -> Self {
        Self {
            api: Api::plain_http_for_tests(base),
            sign_ins,
            retry: Duration::from_millis(10),
        }
    }
}

impl ChatProvider for KickChat {
    fn platform(&self) -> PlatformId {
        PlatformId::new(PLATFORM)
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities {
            read: false,
            ..ChatCapabilities::read_only()
        }
    }

    fn capabilities_in(&self, channel: &str) -> ChatCapabilities {
        if self
            .sign_ins
            .linked(&self.platform(), channel, &KICK_CHAT_SCOPES)
        {
            WRITER
        } else {
            self.capabilities()
        }
    }

    fn join(
        &self,
        channel: &str,
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        if channel.trim().is_empty() {
            return Err(ChatError::InvalidChannel);
        }
        if !self.capabilities_in(channel).write {
            return Ok(super::signed_out(sink.as_ref()));
        }
        let retry = self.retry;
        start(
            Joining {
                api: &self.api,
                sign_ins: &self.sign_ins,
                platform: self.platform(),
                channel,
                sink,
                writes: Some(MAX_CHARS),
                name: "kick-chat",
            },
            move |session| run(session, retry),
        )
    }
}

fn run(session: &Session, retry: Duration) {
    session.status(ChatStatus::Connecting);
    let mut attempt = 0u32;
    let broadcaster = loop {
        match own_channel(session) {
            Ok(id) => break id,
            Err(trouble) if trouble.passes() => {
                attempt = attempt.saturating_add(1);
                let cause = trouble.error();
                session.status(ChatStatus::Reconnecting { attempt, cause });
                if !session.wait_refusing(backoff(retry, attempt), cause) {
                    return;
                }
            }
            Err(trouble) => {
                session.status(ChatStatus::Failed(trouble.error()));
                return;
            }
        }
    };
    session.status(ChatStatus::Joined);
    while session.wait(Duration::from_secs(60), |text| {
        let event = match send(session, broadcaster, text) {
            Ok(id) => ChatEvent::Message(own_message(&session.channel, text, id)),
            Err(trouble) => ChatEvent::NotSent(trouble.error()),
        };
        session.sink.deliver(event);
    }) {}
}

/// The identifier of the signed-in user's own channel.
fn own_channel(session: &Session) -> Result<u64, Trouble> {
    session.get("/public/v1/channels")?["data"][0]["broadcaster_user_id"]
        .as_u64()
        .ok_or(Trouble::Protocol)
}

/// Send `text`; the message's identifier, if Kick gives one.
fn send(session: &Session, broadcaster: u64, text: &str) -> Result<Option<ProviderId>, Trouble> {
    let answer = session.post(
        "/public/v1/chat",
        &json!({ "broadcaster_user_id": broadcaster, "content": text, "type": "user" }),
    )?;
    if answer["data"]["is_sent"].as_bool() == Some(false) {
        return Err(Trouble::Status(200, String::new()));
    }
    Ok(answer["data"]["message_id"]
        .as_str()
        .and_then(ProviderId::new))
}

/// The message just sent, as the chat shows it.
fn own_message(channel: &str, text: &str, id: Option<ProviderId>) -> ChatMessage {
    let message = ChatMessage::new(
        PlatformId::new(PLATFORM),
        now_millis(),
        ChatAuthor::new(channel.trim()).with_badges([AuthorBadge::Broadcaster]),
        [Segment::Text(text.to_owned())],
    );
    match id {
        Some(id) => message.with_provider_id(id),
        None => message,
    }
}
