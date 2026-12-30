//! Chat adapters of the platforms whose official chat API is HTTPS
//! (ADR-0305), here because this crate already has the HTTPS client, as
//! for the sign-in and the chat's pictures.
//!
//! - [`YouTubeChat`] reads a channel's live chat, polled, and writes to it.
//! - [`KickChat`] writes to a channel's chat; Kick lets an app read a chat
//!   only through a public web server, which a desktop app is not.
//!
//! Both need the account linked to the channel in Settings > Accounts
//! ([`ChatSignIns`]): its token is asked for before each request and sent
//! to the platform's own host only, over HTTPS verified with the operating
//! system's trust store, with no redirect followed. A token the platform
//! refuses is asked for afresh once.
//!
//! Each joined chat has one thread, which makes one request at a time. A
//! request given up by nobody would hold a chat being left, so leaving
//! waits a second at most: the thread then ends with its request, its
//! events going nowhere.
//!
//! **To be checked by the owner.** The endpoints, fields, scopes and limits
//! follow the platforms' API references as the author knew them; those
//! pages were not read for this change (see
//! `docs/accounts/chat-providers.md`). The tests talk to a server on the
//! loopback interface only.
//!
//! No token, message, author or channel name is logged, or repeated in an
//! error.

mod kick;
#[cfg(test)]
pub(crate) mod test_api;
#[cfg(test)]
mod tests;
mod youtube;

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::chat::{
    ChatConnection, ChatError, ChatEvent, ChatSignIn, ChatSignIns, ChatSink, ChatStatus,
};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::platform::PlatformId;
use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

pub use kick::{KickChat, KICK_CHAT_SCOPES};
pub use youtube::{YouTubeChat, YOUTUBE_CHAT_SCOPES, YOUTUBE_PICTURE_HOST};

/// The user agent: the program's name, not its version or the user.
const USER_AGENT: &str = "OpenRecord";

/// The largest answer read.
const MAX_BODY: u64 = 4 * 1024 * 1024;

/// Most messages taken from the user and not sent yet.
const MAX_WAITING: usize = 8;

/// How often a waiting thread looks at its stop flag and at the messages
/// to send.
const POLL: Duration = Duration::from_millis(100);

/// Longest a chat being left waits for its thread.
const LEAVE: Duration = Duration::from_secs(1);

/// A platform's API.
#[derive(Clone)]
pub(crate) struct Api {
    agent: Agent,
    /// The scheme and host, such as `https://api.kick.com`.
    base: String,
}

impl Api {
    /// The API at `base`, over HTTPS only.
    pub(crate) fn https(base: &str) -> Self {
        Self {
            agent: agent(true),
            base: base.to_owned(),
        }
    }

    /// The API of the tests' server on the loopback interface.
    #[cfg(test)]
    pub(crate) fn plain_http_for_tests(base: String) -> Self {
        Self {
            agent: agent(false),
            base,
        }
    }
}

/// Rustls with the *ring* provider and the platform verifier, as for the
/// sign-in (ADR-0189): no redirect, error statuses returned as answers.
#[allow(deprecated)]
fn agent(https_only: bool) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .https_only(https_only)
        .user_agent(USER_AGENT)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(20)))
        .build();
    Agent::new_with_config(config)
}

/// Why a request brought nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// No account is linked, or its token was refused twice.
    NotSignedIn,
    /// The platform answered with this error status, and the word it gives
    /// its reason, if any.
    Status(u16, String),
    /// The platform could not be reached.
    Network,
    /// The answer is not the JSON expected.
    Protocol,
}

impl Trouble {
    /// The same as the chat says it.
    fn error(&self) -> ChatError {
        match self {
            Self::NotSignedIn => ChatError::NotSignedIn,
            Self::Status(429 | 500.., _) | Self::Network => ChatError::Network,
            Self::Status(_, reason) if quota_used(reason) => ChatError::QuotaUsed,
            Self::Status(_, reason) if slow_down(reason) => ChatError::Network,
            Self::Status(..) => ChatError::Refused,
            Self::Protocol => ChatError::Protocol,
        }
    }

    /// Whether trying again later may help.
    fn passes(&self) -> bool {
        matches!(self.error(), ChatError::Network | ChatError::Protocol)
    }
}

/// Whether `reason` says the app's daily allowance is used up.
fn quota_used(reason: &str) -> bool {
    matches!(reason, "quotaExceeded" | "dailyLimitExceeded")
}

/// Whether `reason` says requests came too fast.
fn slow_down(reason: &str) -> bool {
    matches!(
        reason,
        "rateLimitExceeded" | "userRateLimitExceeded" | "userRequestsExceedRateLimit"
    )
}

/// What a joined chat's thread works with.
struct Session {
    api: Api,
    platform: PlatformId,
    /// The channel as the destination names it, for its sign-in.
    channel: String,
    sign_ins: Arc<dyn ChatSignIns>,
    sink: Arc<dyn ChatSink>,
    stop: Arc<AtomicBool>,
    /// The messages to send.
    waiting: Receiver<String>,
}

impl Session {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn status(&self, status: ChatStatus) {
        self.sink.deliver(ChatEvent::Status(status));
    }

    /// Wait `time`, giving each message to send to `send`; whether the chat
    /// was not left meanwhile.
    fn wait(&self, time: Duration, mut send: impl FnMut(&str)) -> bool {
        let until = Instant::now() + time;
        while !self.stopped() {
            let left = until.saturating_duration_since(Instant::now());
            match self.waiting.recv_timeout(left.min(POLL)) {
                Ok(text) => send(&text),
                Err(_) if left.is_zero() => return true,
                // Nothing to send, or nobody left to send: `stop` is next.
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(left.min(POLL));
                }
            }
        }
        false
    }

    /// Wait `time`, reporting each message to send as not sent for `why`.
    fn wait_refusing(&self, time: Duration, why: ChatError) -> bool {
        self.wait(time, |_| self.sink.deliver(ChatEvent::NotSent(why)))
    }

    /// `GET {base}{path}` as the linked account.
    fn get(&self, path: &str) -> Result<Value, Trouble> {
        self.request(
            |url, bearer| {
                self.api
                    .agent
                    .get(url)
                    .header("Authorization", bearer)
                    .header("Accept", "application/json")
                    .call()
            },
            path,
        )
    }

    /// `POST {base}{path}` with the JSON `body` as the linked account.
    fn post(&self, path: &str, body: &Value) -> Result<Value, Trouble> {
        let body = body.to_string();
        self.request(
            |url, bearer| {
                self.api
                    .agent
                    .post(url)
                    .header("Authorization", bearer)
                    .header("Accept", "application/json")
                    .content_type("application/json")
                    .send(&body)
            },
            path,
        )
    }

    /// Make a request with the account's token; a token refused (401) is
    /// asked for afresh once.
    fn request(
        &self,
        send: impl Fn(&str, &str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
        path: &str,
    ) -> Result<Value, Trouble> {
        signed(
            self.sign_ins.as_ref(),
            &self.platform,
            &self.channel,
            |account| {
                let url = format!("{}{path}", self.api.base);
                send(&url, bearer(account).expose())
            },
        )
    }
}

/// The `Authorization` header of `account`.
fn bearer(account: &ChatSignIn) -> Secret {
    Secret::new(format!("Bearer {}", account.token.expose()))
}

/// `GET {path}` of `api` as the account linked to `channel`, named to
/// platforms that ask for the app's identifier too, as Twitch does.
pub(crate) fn ask(
    api: &Api,
    sign_ins: &dyn ChatSignIns,
    platform: &PlatformId,
    channel: &str,
    path: &str,
) -> Result<Value, Trouble> {
    signed(sign_ins, platform, channel, |account| {
        let request = api.agent.get(format!("{}{path}", api.base));
        let request = request
            .header("Authorization", bearer(account).expose())
            .header("Accept", "application/json");
        if platform.as_str() == "twitch" {
            request.header("Client-Id", &account.client_id).call()
        } else {
            request.call()
        }
    })
}

/// Make a request as the account linked to `channel`; a token refused (401)
/// is asked for afresh once.
fn signed(
    sign_ins: &dyn ChatSignIns,
    platform: &PlatformId,
    channel: &str,
    send: impl Fn(&ChatSignIn) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<Value, Trouble> {
    for _ in 0..2 {
        let account = sign_ins
            .sign_in(platform, channel)
            .ok_or(Trouble::NotSignedIn)?;
        let mut response = send(&account).map_err(|_| Trouble::Network)?;
        let status = response.status().as_u16();
        if status == 401 {
            sign_ins.refused(platform, channel);
            continue;
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|_| Trouble::Network)?;
        if !(200..300).contains(&status) {
            return Err(Trouble::Status(status, reason(&body)));
        }
        if body.is_empty() {
            return Ok(Value::Null);
        }
        return serde_json::from_slice(&body).map_err(|_| Trouble::Protocol);
    }
    Err(Trouble::NotSignedIn)
}

/// The word an error answer gives its reason with, as Google's APIs do
/// (`error.errors[0].reason`); empty without one.
fn reason(body: &[u8]) -> String {
    let answer: Value = serde_json::from_slice(body).unwrap_or_default();
    answer["error"]["errors"][0]["reason"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect()
}

/// The wait before the attempt after `attempt` failed ones: a second,
/// doubled each time, at most a minute.
fn backoff(first: Duration, attempt: u32) -> Duration {
    first
        .saturating_mul(1 << attempt.saturating_sub(1).min(16))
        .min(first.saturating_mul(60))
}

/// A joined chat. Dropping it leaves the chat.
struct ApiConnection {
    stop: Arc<AtomicBool>,
    /// Takes the messages to send; `None` for a chat that cannot be
    /// written to.
    outgoing: Option<SyncSender<String>>,
    max_chars: usize,
    thread: Option<JoinHandle<()>>,
}

impl ChatConnection for ApiConnection {
    fn send(&mut self, text: &str) -> Result<(), ChatError> {
        let outgoing = self.outgoing.as_ref().ok_or(ChatError::NotSignedIn)?;
        if text.chars().count() > self.max_chars {
            return Err(ChatError::TooLong {
                max: self.max_chars,
            });
        }
        outgoing
            .try_send(text.to_owned())
            .map_err(|error| match error {
                TrySendError::Full(_) => ChatError::Network,
                TrySendError::Disconnected(_) => ChatError::Closed,
            })
    }
}

impl Drop for ApiConnection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        if thread.thread().id() == std::thread::current().id() {
            return;
        }
        let until = Instant::now() + LEAVE;
        while !thread.is_finished() {
            if Instant::now() >= until {
                // In a request, which ends by itself: not waited for.
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = thread.join();
    }
}

/// How a chat is joined.
struct Joining<'a> {
    api: &'a Api,
    sign_ins: &'a Arc<dyn ChatSignIns>,
    platform: PlatformId,
    channel: &'a str,
    sink: Arc<dyn ChatSink>,
    /// The most characters of a message, for a chat that can be written
    /// to.
    writes: Option<usize>,
    /// The thread's name.
    name: &'static str,
}

/// Start `run` on the thread of a chat being joined.
fn start(
    joining: Joining<'_>,
    run: impl FnOnce(&Session) + Send + 'static,
) -> Result<Box<dyn ChatConnection>, ChatError> {
    let stop = Arc::new(AtomicBool::new(false));
    let (outgoing, waiting) = mpsc::sync_channel(MAX_WAITING);
    let session = Session {
        api: joining.api.clone(),
        platform: joining.platform,
        channel: joining.channel.to_owned(),
        sign_ins: Arc::clone(joining.sign_ins),
        sink: joining.sink,
        stop: Arc::clone(&stop),
        waiting,
    };
    let thread = std::thread::Builder::new()
        .name(joining.name.to_owned())
        .spawn(move || run(&session))
        .map_err(|_| ChatError::Closed)?;
    Ok(Box::new(ApiConnection {
        stop,
        max_chars: joining.writes.unwrap_or(0),
        outgoing: joining.writes.map(|_| outgoing),
        thread: Some(thread),
    }))
}

/// A connection to a chat no account is linked for: the sink is told why,
/// and nothing runs.
fn signed_out(sink: &dyn ChatSink) -> Box<dyn ChatConnection> {
    sink.deliver(ChatEvent::Status(ChatStatus::Failed(
        ChatError::NotSignedIn,
    )));
    Box::new(ApiConnection {
        stop: Arc::default(),
        outgoing: None,
        max_chars: 0,
        thread: None,
    })
}

/// `value` as a query value: everything but unreserved characters
/// percent-encoded (RFC 3986 section 2.1).
pub(crate) fn encoded(value: &str) -> String {
    use fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn now_millis() -> UnixMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    UnixMillis::from_millis(i64::try_from(millis).unwrap_or(i64::MAX))
}
