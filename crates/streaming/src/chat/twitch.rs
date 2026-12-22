//! Twitch chat read anonymously over IRC with TLS.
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
//! Writing needs a sign-in with a chat scope, which this adapter does not
//! have: it is read-only ([`ChatCapabilities::read_only`]).

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use openrecord_application::ports::chat::{
    ChatCapabilities, ChatConnection, ChatError, ChatEvent, ChatProvider, ChatSink, ChatStatus,
};
use openrecord_domain::chat::UnixMillis;
use openrecord_domain::platform::PlatformId;
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use super::irc::{IrcMessage, LineReader};
use super::twitch_events::{event_for, TWITCH};
use crate::tls::{self, TlsTrust};

/// Twitch's chat server.
pub const TWITCH_IRC_HOST: &str = "irc.chat.twitch.tv";

/// Twitch's port for IRC over TLS.
pub const TWITCH_IRC_TLS_PORT: u16 = 6697;

/// Most characters of a Twitch channel name (a login).
const MAX_CHANNEL_CHARS: usize = 25;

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

/// Twitch's chat, read anonymously: the [`ChatProvider`] for `twitch`.
#[derive(Debug, Clone, Default)]
pub struct TwitchChat {
    config: TwitchChatConfig,
}

impl TwitchChat {
    /// The provider connecting as `config` says.
    #[must_use]
    pub fn new(config: TwitchChatConfig) -> Self {
        Self { config }
    }
}

impl ChatProvider for TwitchChat {
    fn platform(&self) -> PlatformId {
        PlatformId::new(TWITCH)
    }

    fn capabilities(&self) -> ChatCapabilities {
        ChatCapabilities::read_only()
    }

    fn join(
        &self,
        channel: &str,
        sink: Arc<dyn ChatSink>,
    ) -> Result<Box<dyn ChatConnection>, ChatError> {
        let channel = channel_name(channel)?;
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            config: self.config.clone(),
            channel,
            nick: anonymous_nick(),
            sink,
            stop: Arc::clone(&stop),
        };
        let thread = thread::Builder::new()
            .name("twitch-chat".to_owned())
            .spawn(move || worker.run())
            .map_err(|_| ChatError::Closed)?;
        Ok(Box::new(TwitchConnection {
            stop,
            thread: Some(thread),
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
}

impl ChatConnection for TwitchConnection {
    fn send(&mut self, _text: &str) -> Result<(), ChatError> {
        Err(ChatError::NotSignedIn)
    }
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
}

/// The adapter's thread.
struct Worker {
    config: TwitchChatConfig,
    channel: String,
    nick: String,
    sink: Arc<dyn ChatSink>,
    stop: Arc<AtomicBool>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn run(self) {
        self.sink.deliver(ChatEvent::Status(ChatStatus::Connecting));
        let mut attempt = 0u32;
        loop {
            let cause = match self.session(&mut attempt) {
                Ok(Ended::Stopped) => return,
                Ok(Ended::Reconnect) => ChatError::Closed,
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
    /// chat is joined.
    fn session(&self, attempt: &mut u32) -> Result<Ended, ChatError> {
        let mut stream = self.connect()?;
        send_line(&mut stream, "CAP REQ :twitch.tv/tags twitch.tv/commands")?;
        send_line(&mut stream, &format!("NICK {}", self.nick))?;
        let mut reader = LineReader::default();
        let mut buffer = [0u8; 4096];
        let mut last_heard = Instant::now();
        let mut welcomed = false;
        let mut joined = false;
        loop {
            if self.stopped() {
                return Ok(Ended::Stopped);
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
                    "JOIN" | "ROOMSTATE" if !joined => {
                        if message.command == "ROOMSTATE"
                            || message.nick() == Some(self.nick.as_str())
                        {
                            joined = true;
                            *attempt = 0;
                            self.sink.deliver(ChatEvent::Status(ChatStatus::Joined));
                        }
                    }
                    "RECONNECT" => outcome = Some(Ok(Ended::Reconnect)),
                    "NOTICE" if refusal(&message, welcomed) => {
                        outcome = Some(Err(ChatError::Refused));
                    }
                    _ => {
                        if let Some(event) = event_for(&message, now_millis()) {
                            self.sink.deliver(event);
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

    fn connect(&self) -> Result<StreamOwned<ClientConnection, TcpStream>, ChatError> {
        let address = resolve(&self.config.host, self.config.port)?;
        let socket = TcpStream::connect_timeout(&address, self.config.connect_timeout)
            .map_err(|_| ChatError::Network)?;
        socket.set_nodelay(true).map_err(|_| ChatError::Network)?;
        // The handshake may take up to the connection timeout; reads then
        // wake every `POLL` to look at the stop flag.
        socket
            .set_read_timeout(Some(self.config.connect_timeout))
            .map_err(|_| ChatError::Network)?;
        socket
            .set_write_timeout(Some(self.config.connect_timeout))
            .map_err(|_| ChatError::Network)?;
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
        stream
            .sock
            .set_read_timeout(Some(POLL))
            .map_err(|_| ChatError::Network)?;
        Ok(stream)
    }
}

/// Whether a `NOTICE` refuses the login or the channel. Before the
/// welcome, any notice is a refused login; after it, the channel is
/// refused when the notice's `msg-id` says the channel is suspended or
/// the user banned.
fn refusal(message: &IrcMessage<'_>, welcomed: bool) -> bool {
    !welcomed
        || matches!(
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
            nick: anonymous_nick(),
            sink: Arc::new(NoSink),
            stop: Arc::default(),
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
