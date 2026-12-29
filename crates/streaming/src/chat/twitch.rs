//! Twitch chat over IRC with TLS: read anonymously, and written to once
//! an account is linked to the channel.
//!
//! Twitch documents that a client may read a channel's chat without a
//! sign-in by connecting to `irc.chat.twitch.tv` on port 6697 with TLS
//! and logging in with the nick `justinfan` followed by digits and no
//! password. The adapter then asks for the `twitch.tv/tags` and
//! `twitch.tv/commands` capabilities, joins `#channel`, answers each
//! `PING` with a `PONG`, and reconnects when the server sends
//! `RECONNECT` or the connection drops (waiting longer after each
//! failed attempt, up to a cap). A certificate the trust store refuses,
//! or a server that refuses the login or the channel, stops it for good;
//! there is never a fallback to plain IRC.
//!
//! Writing needs a sign-in ([`ChatSignIns`]) that asks for the
//! [`TWITCH_CHAT_SCOPES`]: the adapter then logs in with the account's
//! token as the password and the channel's name as the nick, and sends
//! each message as a `PRIVMSG`. Twitch does not send a client its own
//! messages back: the `USERSTATE` that follows one is what shows it was
//! taken, and the message is then delivered like any other. Without a
//! sign-in the chat is read-only ([`ChatCapabilities::read_only`]). A
//! token Twitch refuses is asked for afresh once; refused again, or when no
//! token can be had, the chat is read anonymously, which
//! [`ChatEvent::SignedIn`] says, and a message sent is reported as not sent.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSignIn, ChatSignIns,
    ChatSink, ChatStatus, NoSignIns,
};
use openrecord_application::ports::destinations::Secret;
use openrecord_domain::chat::{RateLimit, UnixMillis};
use openrecord_domain::platform::PlatformId;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use super::irc::{IrcMessage, LineReader};
use super::timed_read::TimedRead;
use super::twitch_alerts::{alert_for, Gifts};
use super::twitch_events::{event_for, sent_message, TWITCH};
use crate::tls::{self, TlsTrust};

/// Twitch's chat server.
pub const TWITCH_IRC_HOST: &str = "irc.chat.twitch.tv";

/// Twitch's port for IRC over TLS.
pub const TWITCH_IRC_TLS_PORT: u16 = 6697;

/// Most characters of a Twitch channel name (a login).
const MAX_CHANNEL_CHARS: usize = 25;

/// The scopes a sign-in must ask for to write to a chat.
pub const TWITCH_CHAT_SCOPES: [&str; 2] = ["chat:read", "chat:edit"];

/// Most characters of one message Twitch takes.
const MAX_MESSAGE_CHARS: usize = 500;

/// Most messages taken from the user and not sent yet.
const MAX_WAITING: usize = 8;

/// Longest wait for Twitch to describe the account in a chat just joined,
/// before the first message is sent.
const DESCRIBED_WITHIN: Duration = Duration::from_secs(2);

/// How often the adapter's thread looks at its stop flag while waiting.
const POLL: Duration = Duration::from_millis(100);

/// Where and how to connect.
#[derive(Debug, Clone)]
pub struct TwitchChatConfig {
    /// The server's host name, also checked against its certificate.
    pub host: String,
    /// The server's TLS port.
    pub port: u16,
    /// Which authorities the server's certificate must chain to.
    pub trust: TlsTrust,
    /// Longest wait for the TCP connection.
    pub connect_timeout: Duration,
    /// A connection that receives nothing for this long is taken as lost.
    /// Twitch sends a `PING` about every five minutes.
    pub idle_timeout: Duration,
    /// Wait before the first reconnection after a failure; doubled after
    /// each failed attempt.
    pub reconnect_delay: Duration,
    /// Longest wait between reconnections.
    pub max_reconnect_delay: Duration,
}

impl Default for TwitchChatConfig {
    fn default() -> Self {
        Self {
            host: TWITCH_IRC_HOST.to_owned(),
            port: TWITCH_IRC_TLS_PORT,
            trust: TlsTrust::Platform,
            connect_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_mins(6),
            reconnect_delay: Duration::from_secs(1),
            max_reconnect_delay: Duration::from_secs(60),
        }
    }
}

/// Twitch's chat: the [`ChatProvider`] for `twitch`.
#[derive(Clone)]
pub struct TwitchChat {
    config: TwitchChatConfig,
    sign_ins: Arc<dyn ChatSignIns>,
}

impl fmt::Debug for TwitchChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwitchChat")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl Default for TwitchChat {
    fn default() -> Self {
        Self::new(TwitchChatConfig::default())
    }
}

impl TwitchChat {
    /// The provider connecting as `config` says, reading anonymously.
    #[must_use]
    pub fn new(config: TwitchChatConfig) -> Self {
        Self {
            config,
            sign_ins: Arc::new(NoSignIns),
        }
    }

    /// The same provider, writing to the channels `sign_ins` has an
    /// account for.
    #[must_use]
    pub fn with_sign_ins(mut self, sign_ins: Arc<dyn ChatSignIns>) -> Self {
        self.sign_ins = sign_ins;
        self
    }

    /// Whether an account that may write is linked to `channel`.
    fn writes_in(&self, channel: &str) -> bool {
        self.sign_ins
            .linked(&self.platform(), channel, &TWITCH_CHAT_SCOPES)
    }
}

/// What an account may send to a channel: 20 messages in 30 seconds, the
/// rate Twitch documents for an account that is no moderator there (to be
/// checked, see `docs/accounts/chat-providers.md`).
const WRITER: ChatCapabilities = ChatCapabilities {
    read: true,
    write: true,
    max_outgoing_chars: MAX_MESSAGE_CHARS,
    rate_limit: RateLimit::new(
        match NonZeroU32::new(20) {
            Some(messages) => messages,
            None => NonZeroU32::MIN,
        },
        Duration::from_secs(30),
    ),
};

impl ChatProvider for TwitchChat {
    fn platform(&self) -> PlatformId {
        PlatformId::new(TWITCH)
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn capabilities_in(&self, channel: &str) -> ChatCapabilities {
        if self.writes_in(channel) {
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
        let name = channel_name(channel)?;
        let stop = Arc::new(AtomicBool::new(false));
        let writes = self.writes_in(channel);
        let (outgoing, waiting) = mpsc::sync_channel(MAX_WAITING);
        let worker = Worker {
            config: self.config.clone(),
            channel: name,
            listed_as: channel.to_owned(),
            nick: anonymous_nick(),
            sink,
            stop: Arc::clone(&stop),
            sign_ins: writes.then(|| Arc::clone(&self.sign_ins)),
            waiting,
        };
        let thread = thread::Builder::new()
            .name("twitch-chat".to_owned())
            .spawn(move || worker.run())
            .map_err(|_| ChatError::Closed)?;
        Ok(Box::new(TwitchConnection {
            stop,
            thread: Some(thread),
            outgoing: writes.then_some(outgoing),
        }))
    }
}

/// `channel` as Twitch names it: trimmed, without a leading `#`, in lower
/// case, 1 to 25 letters, digits or underscores. Anything else (spaces,
/// line breaks, commas) could smuggle a second IRC command and is refused.
fn channel_name(channel: &str) -> Result<String, ChatError> {
    let trimmed = channel.trim();
    let name = trimmed.strip_prefix('#').unwrap_or(trimmed).to_lowercase();
    let valid = !name.is_empty()
        && name.chars().count() <= MAX_CHANNEL_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if valid {
        Ok(name)
    } else {
        Err(ChatError::InvalidChannel)
    }
}

/// `justinfan` and five digits, from the clock: Twitch's anonymous login.
fn anonymous_nick() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    format!("justinfan{}", 10_000 + nanos % 90_000)
}

/// A joined Twitch chat. Dropping it stops the thread.
struct TwitchConnection {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Takes the messages to send; `None` for a chat read anonymously.
    outgoing: Option<SyncSender<String>>,
}

impl ChatConnection for TwitchConnection {
    fn send(&mut self, text: &str) -> Result<(), ChatError> {
        let outgoing = self.outgoing.as_ref().ok_or(ChatError::NotSignedIn)?;
        let line = one_line(text);
        if line.chars().count() > MAX_MESSAGE_CHARS {
            return Err(ChatError::TooLong {
                max: MAX_MESSAGE_CHARS,
            });
        }
        outgoing.try_send(line).map_err(|error| match error {
            // The connection has not taken the ones before.
            TrySendError::Full(_) => ChatError::Network,
            TrySendError::Disconnected(_) => ChatError::Closed,
        })
    }
}

/// `text` on one line: a line break would end the IRC command, and what
/// follows it would be another one.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Drop for TwitchConnection {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            // Dropped from its own thread (a sink call released the last
            // owner): the thread sees the flag and ends by itself.
            if thread.thread().id() != thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

/// How a session ended.
enum Ended {
    /// Stopped by the owner.
    Stopped,
    /// The server asked for a reconnection.
    Reconnect,
    /// The server refused the login.
    LoginRefused,
}

/// How a session logs in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Login {
    /// With the linked account, if there is one.
    Account,
    /// The same, after the token was refused and asked for afresh.
    AccountAgain,
    /// Anonymously.
    Anonymous,
}

/// The adapter's thread.
struct Worker {
    config: TwitchChatConfig,
    channel: String,
    /// The channel as the destination names it, for its sign-in.
    listed_as: String,
    nick: String,
    sink: Arc<dyn ChatSink>,
    stop: Arc<AtomicBool>,
    /// Where the linked account's token comes from; `None` for a chat
    /// read anonymously.
    sign_ins: Option<Arc<dyn ChatSignIns>>,
    /// The messages to send.
    waiting: Receiver<String>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn run(self) {
        self.sink.deliver(ChatEvent::Status(ChatStatus::Connecting));
        let mut attempt = 0u32;
        let mut login = Login::Account;
        let mut signed_out = false;
        loop {
            let account = self.account(login);
            if account.is_none() && self.sign_ins.is_some() && !signed_out {
                signed_out = true;
                self.sink.deliver(ChatEvent::SignedIn(false));
            }
            let cause = match self.session(&mut attempt, account.as_ref(), &mut signed_out) {
                Ok(Ended::Stopped) => return,
                Ok(Ended::Reconnect) => ChatError::Closed,
                Ok(Ended::LoginRefused) if account.is_some() => {
                    login = self.refused(login);
                    continue;
                }
                Ok(Ended::LoginRefused) => {
                    self.sink
                        .deliver(ChatEvent::Status(ChatStatus::Failed(ChatError::Refused)));
                    return;
                }
                Err(error @ (ChatError::Certificate | ChatError::Refused)) => {
                    tracing::warn!(%error, "twitch chat: giving up");
                    self.sink
                        .deliver(ChatEvent::Status(ChatStatus::Failed(error)));
                    return;
                }
                Err(error) => error,
            };
            if self.stopped() {
                return;
            }
            self.not_sent(cause);
            attempt = attempt.saturating_add(1);
            tracing::info!(%cause, attempt, "twitch chat: reconnecting");
            self.sink
                .deliver(ChatEvent::Status(ChatStatus::Reconnecting {
                    attempt,
                    cause,
                }));
            // A reconnection the server asked for starts at once.
            let wait = if matches!(cause, ChatError::Closed) && attempt == 1 {
                Duration::ZERO
            } else {
                self.backoff(attempt)
            };
            if !self.sleep(wait) {
                return;
            }
        }
    }

    /// The linked account's sign-in, for a session logging in as `login`.
    fn account(&self, login: Login) -> Option<ChatSignIn> {
        if login == Login::Anonymous {
            return None;
        }
        self.sign_ins
            .as_ref()?
            .sign_in(&PlatformId::new(TWITCH), &self.listed_as)
    }

    /// The server refused the account's token at `login`: how to log in
    /// next.
    fn refused(&self, login: Login) -> Login {
        if let Some(sign_ins) = &self.sign_ins {
            sign_ins.refused(&PlatformId::new(TWITCH), &self.listed_as);
        }
        if login == Login::Account {
            return Login::AccountAgain;
        }
        tracing::warn!("twitch chat: the account's sign-in was refused, reading anonymously");
        Login::Anonymous
    }

    /// Report every message waiting as not sent.
    fn not_sent(&self, why: ChatError) {
        while self.waiting.try_recv().is_ok() {
            self.sink.deliver(ChatEvent::NotSent(why));
        }
    }

    fn backoff(&self, attempt: u32) -> Duration {
        let factor = 1u32 << attempt.saturating_sub(1).min(16);
        self.config
            .reconnect_delay
            .saturating_mul(factor)
            .min(self.config.max_reconnect_delay)
    }

    /// Sleep `wait` unless stopped; whether it was not stopped.
    fn sleep(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        while !self.stopped() {
            let now = Instant::now();
            if now >= until {
                return true;
            }
            thread::sleep((until - now).min(POLL));
        }
        false
    }

    /// One connection, from TCP to its end. `attempt` is reset once the
    /// chat is joined. With an `account`, messages are sent as it, and a
    /// chat `signed_out` before is not any more once joined.
    fn session(
        &self,
        attempt: &mut u32,
        account: Option<&ChatSignIn>,
        signed_out: &mut bool,
    ) -> Result<Ended, ChatError> {
        let mut stream = self.connect()?;
        send_line(&mut stream, "CAP REQ :twitch.tv/tags twitch.tv/commands")?;
        let nick = match account {
            Some(account) => {
                let pass = Secret::new(format!("PASS oauth:{}", account.token.expose()));
                send_line(&mut stream, pass.expose())?;
                &self.channel
            }
            None => &self.nick,
        };
        send_line(&mut stream, &format!("NICK {nick}"))?;
        let mut sent = Sent::default();
        let mut gifts = Gifts::default();
        let mut reader = LineReader::default();
        let mut buffer = [0u8; 4096];
        let mut last_heard = Instant::now();
        let mut welcomed = false;
        let mut joined: Option<Instant> = None;
        loop {
            if self.stopped() {
                return Ok(Ended::Stopped);
            }
            if joined.is_some_and(|at| account.is_none() || sent.may_start(at)) {
                self.send_waiting(&mut stream, account, &mut sent)?;
            }
            let read = match stream.read(&mut buffer) {
                Ok(0) => return Err(ChatError::Network),
                Ok(read) => read,
                Err(error) if timed_out(&error) => {
                    if last_heard.elapsed() >= self.config.idle_timeout {
                        return Err(ChatError::Network);
                    }
                    continue;
                }
                Err(error) => return Err(io_error(&error)),
            };
            last_heard = Instant::now();
            let mut outcome: Option<Result<Ended, ChatError>> = None;
            let mut replies: Vec<String> = Vec::new();
            reader.feed(&buffer[..read], |line| {
                if outcome.is_some() {
                    return;
                }
                let Some(message) = IrcMessage::parse(line) else {
                    return;
                };
                match message.command {
                    "PING" => replies.push(match message.param(0) {
                        Some(token) => format!("PONG :{token}"),
                        None => "PONG".to_owned(),
                    }),
                    "001" if !welcomed => {
                        welcomed = true;
                        replies.push(format!("JOIN #{}", self.channel));
                    }
                    "JOIN" | "ROOMSTATE" if joined.is_none() => {
                        if message.command == "ROOMSTATE" || message.nick() == Some(nick.as_str()) {
                            joined = Some(Instant::now());
                            *attempt = 0;
                            if account.is_some() && std::mem::take(signed_out) {
                                self.sink.deliver(ChatEvent::SignedIn(true));
                            }
                            self.sink.deliver(ChatEvent::Status(ChatStatus::Joined));
                        }
                    }
                    "RECONNECT" => outcome = Some(Ok(Ended::Reconnect)),
                    "NOTICE" if !welcomed => outcome = Some(Ok(Ended::LoginRefused)),
                    "NOTICE" if sent.refused(&message) => {
                        self.sink.deliver(ChatEvent::NotSent(ChatError::Refused));
                    }
                    "NOTICE" if channel_refused(&message) => {
                        outcome = Some(Err(ChatError::Refused));
                    }
                    "USERSTATE" => {
                        if let Some(text) = sent.taken() {
                            let own = sent_message(&message, &text, now_millis());
                            self.sink.deliver(ChatEvent::Message(own));
                        }
                    }
                    _ => {
                        let now = now_millis();
                        if let Some(event) = event_for(&message, now) {
                            self.sink.deliver(event);
                        }
                        if let Some(alert) = alert_for(&message, &mut gifts, now) {
                            self.sink.deliver(ChatEvent::Alert(alert));
                        }
                    }
                }
            });
            for reply in replies {
                send_line(&mut stream, &reply)?;
            }
            if let Some(outcome) = outcome {
                return outcome;
            }
        }
    }

    /// Send the messages waiting, or say that the account cannot.
    fn send_waiting(
        &self,
        stream: &mut impl Write,
        account: Option<&ChatSignIn>,
        sent: &mut Sent,
    ) -> Result<(), ChatError> {
        if account.is_none() {
            self.not_sent(ChatError::NotSignedIn);
            return Ok(());
        }
        while let Ok(text) = self.waiting.try_recv() {
            let line = format!("PRIVMSG #{} :{text}", self.channel);
            if let Err(error) = send_line(stream, &line) {
                self.sink.deliver(ChatEvent::NotSent(error));
                return Err(error);
            }
            sent.waiting.push_back(text);
        }
        Ok(())
    }

    fn connect(&self) -> Result<StreamOwned<ClientConnection, TimedRead>, ChatError> {
        let address = resolve(&self.config.host, self.config.port)?;
        let socket = TcpStream::connect_timeout(&address, self.config.connect_timeout)
            .map_err(|_| ChatError::Network)?;
        socket.set_nodelay(true).map_err(|_| ChatError::Network)?;
        // The handshake may take up to the connection timeout; reads then
        // wake every `POLL` to look at the stop flag.
        socket
            .set_write_timeout(Some(self.config.connect_timeout))
            .map_err(|_| ChatError::Network)?;
        let socket = TimedRead::new(socket, self.config.connect_timeout);
        let config = tls::client_config(&self.config.trust).map_err(|_| ChatError::Tls)?;
        let name = ServerName::try_from(self.config.host.clone()).map_err(|_| ChatError::Tls)?;
        let connection = ClientConnection::new(config, name).map_err(|e| tls_error(&e))?;
        let mut stream = StreamOwned::new(connection, socket);
        while stream.conn.is_handshaking() {
            stream
                .conn
                .complete_io(&mut stream.sock)
                .map_err(|e| io_error(&e))?;
        }
        stream.sock.set_limit(POLL);
        stream.sock.rest();
        Ok(stream)
    }
}

/// The messages written to the connection, until Twitch says what became
/// of each: a `USERSTATE` for one it took, a `NOTICE` whose `msg-id`
/// starts with `msg_` for one it refused, in the order they were sent.
#[derive(Default)]
struct Sent {
    waiting: VecDeque<String>,
    /// Whether the `USERSTATE` of the join, which answers no message, came
    /// or is waited for no more.
    described: bool,
}

impl Sent {
    /// Whether messages may be sent to the chat joined at `joined`: once
    /// the `USERSTATE` of the join is told apart from those that follow, or
    /// after a moment without it.
    fn may_start(&mut self, joined: Instant) -> bool {
        self.described |= joined.elapsed() >= DESCRIBED_WITHIN;
        self.described
    }

    /// A `USERSTATE` came: the oldest message, taken. `None` for the one
    /// of the join.
    fn taken(&mut self) -> Option<String> {
        if !std::mem::replace(&mut self.described, true) {
            return None;
        }
        self.waiting.pop_front()
    }

    /// Whether `notice` refuses the oldest message.
    fn refused(&mut self, notice: &IrcMessage<'_>) -> bool {
        notice
            .tag("msg-id")
            .is_some_and(|id| id.starts_with("msg_"))
            && self.waiting.pop_front().is_some()
    }
}

/// Whether a `NOTICE` after the welcome refuses the channel: its `msg-id`
/// says the channel is suspended or the user banned.
fn channel_refused(message: &IrcMessage<'_>) -> bool {
    matches!(
        message.tag("msg-id"),
        Some("msg_channel_suspended" | "msg_banned" | "msg_channel_blocked")
    )
}

fn resolve(host: &str, port: u16) -> Result<SocketAddr, ChatError> {
    (host, port)
        .to_socket_addrs()
        .map_err(|_| ChatError::Network)?
        .next()
        .ok_or(ChatError::Network)
}

fn send_line(stream: &mut impl Write, line: &str) -> Result<(), ChatError> {
    let mut bytes = Vec::with_capacity(line.len() + 2);
    bytes.extend_from_slice(line.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    loop {
        match stream.write_all(&bytes).and_then(|()| stream.flush()) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(io_error(&error)),
        }
    }
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

/// The failure behind an I/O error, telling TLS failures apart.
fn io_error(error: &io::Error) -> ChatError {
    match error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        Some(tls) => tls_error(tls),
        None => ChatError::Network,
    }
}

fn tls_error(error: &rustls::Error) -> ChatError {
    match error {
        rustls::Error::InvalidCertificate(_)
        | rustls::Error::InvalidCertRevocationList(_)
        | rustls::Error::NoCertificatesPresented => ChatError::Certificate,
        _ => ChatError::Tls,
    }
}

fn now_millis() -> UnixMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    UnixMillis::from_millis(i64::try_from(millis).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_are_checked_and_normalised() {
        assert_eq!(channel_name("Nova_Plays").as_deref(), Ok("nova_plays"));
        assert_eq!(channel_name("  #nova42 ").as_deref(), Ok("nova42"));
        for bad in [
            "",
            "#",
            "two words",
            "nova\r\nPRIVMSG #x :hi",
            "a,b",
            "n\u{f6}va",
            "abcdefghijklmnopqrstuvwxyz",
            "##nova",
        ] {
            assert_eq!(channel_name(bad), Err(ChatError::InvalidChannel), "{bad:?}");
        }
    }

    #[test]
    fn the_anonymous_nick_is_justinfan_and_digits() {
        let nick = anonymous_nick();
        let digits = nick.strip_prefix("justinfan").expect("prefix");
        assert_eq!(digits.len(), 5);
        assert!(digits.bytes().all(|b| b.is_ascii_digit()));
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let worker = Worker {
            config: TwitchChatConfig {
                reconnect_delay: Duration::from_secs(1),
                max_reconnect_delay: Duration::from_secs(10),
                ..TwitchChatConfig::default()
            },
            channel: "nova".to_owned(),
            listed_as: "nova".to_owned(),
            nick: anonymous_nick(),
            sink: Arc::new(NoSink),
            stop: Arc::default(),
            sign_ins: None,
            waiting: mpsc::sync_channel(1).1,
        };
        let waits: Vec<u64> = (1..=6).map(|n| worker.backoff(n).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 10, 10]);
        assert_eq!(worker.backoff(u32::MAX).as_secs(), 10);
    }

    #[test]
    fn the_defaults_name_twitch_over_tls() {
        let config = TwitchChatConfig::default();
        assert_eq!(config.host, "irc.chat.twitch.tv");
        assert_eq!(config.port, 6697);
        assert!(matches!(config.trust, TlsTrust::Platform));
        let chat = TwitchChat::default();
        assert_eq!(chat.platform().as_str(), "twitch");
        assert!(!chat.capabilities().write);
    }

    #[test]
    fn an_outgoing_text_stays_on_one_line() {
        assert_eq!(one_line("gg"), "gg");
        assert_eq!(
            one_line(" a\r\nPRIVMSG #other :b\u{1}\t"),
            "a  PRIVMSG #other :b"
        );
    }

    #[test]
    fn certificate_failures_are_told_apart() {
        assert_eq!(
            tls_error(&rustls::Error::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer
            )),
            ChatError::Certificate
        );
        assert_eq!(tls_error(&rustls::Error::DecryptError), ChatError::Tls);
        let wrapped = io::Error::new(
            io::ErrorKind::InvalidData,
            rustls::Error::NoCertificatesPresented,
        );
        assert_eq!(io_error(&wrapped), ChatError::Certificate);
        assert_eq!(
            io_error(&io::Error::from(io::ErrorKind::ConnectionReset)),
            ChatError::Network
        );
    }

    struct NoSink;

    impl ChatSink for NoSink {
        fn deliver(&self, _event: ChatEvent) {}
    }
}
