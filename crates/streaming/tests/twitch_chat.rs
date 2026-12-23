//! Twitch chat read anonymously and written to with an account, against an IRC server in this process on
//! the loopback interface, over TLS with a throw-away certificate
//! authority. No real Twitch server is contacted.

#[path = "support/certs.rs"]
mod certs;

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use openrecord_application::ports::chat::{
    ChatError, ChatEvent, ChatProvider, ChatSignIn, ChatSignIns, ChatSink, ChatStatus,
};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::services::chat::ChatService;
use openrecord_domain::alert::AlertKind;
use openrecord_domain::chat::{AuthorBadge, ImageRef, ProviderId, Segment};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Destination, Protocol};
use openrecord_streaming::chat::{TwitchChat, TwitchChatConfig};
use openrecord_streaming::TlsTrust;
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use certs::TestCa;

const WAIT: Duration = Duration::from_secs(10);

// --- A scripted IRC server ---------------------------------------------

/// One accepted connection, seen from the server.
struct Session {
    stream: StreamOwned<ServerConnection, TcpStream>,
    pending: Vec<u8>,
    received: Lines,
}

impl Session {
    /// The next line from the client, without CR LF.
    fn line(&mut self) -> io::Result<String> {
        loop {
            if let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
                let raw: Vec<u8> = self.pending.drain(..=end).collect();
                let line = String::from_utf8_lossy(&raw)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                self.received.lock().unwrap().push(line.clone());
                return Ok(line);
            }
            let mut buffer = [0u8; 4096];
            let read = self.stream.read(&mut buffer)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.pending.extend_from_slice(&buffer[..read]);
        }
    }

    /// Read lines until one starts with `prefix`, and return it.
    fn expect(&mut self, prefix: &str) -> String {
        loop {
            let line = self
                .line()
                .unwrap_or_else(|e| panic!("waiting for {prefix:?}: {e}"));
            if line.starts_with(prefix) {
                return line;
            }
        }
    }

    fn send(&mut self, line: &str) {
        self.send_raw(format!("{line}\r\n").as_bytes());
    }

    fn send_raw(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
        self.stream.flush().unwrap();
    }

    /// Log the client in as Twitch does and confirm its join; returns its
    /// nick.
    fn welcome(&mut self) -> String {
        self.expect("CAP REQ");
        let nick = self.expect("NICK ")["NICK ".len()..].to_owned();
        self.send(&format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!"));
        let join = self.expect("JOIN ");
        let channel = &join["JOIN ".len()..];
        self.send(&format!(
            ":{nick}!{nick}@{nick}.tmi.twitch.tv JOIN {channel}"
        ));
        nick
    }

    /// Keep the connection open until the client closes it.
    fn until_closed(&mut self) {
        while self.line().is_ok() {}
    }
}

type Script = Box<dyn FnOnce(&mut Session) + Send>;

/// The lines one connection received, shared with the test.
type Lines = Arc<Mutex<Vec<String>>>;

/// What the server saw of one connection.
#[derive(Debug, Default, Clone)]
struct Seen {
    first_byte: Option<u8>,
    tls_failed: bool,
    lines: Vec<String>,
}

/// Accepts one connection per script, in order, and runs it.
struct FakeIrc {
    port: u16,
    seen: Arc<Mutex<Vec<Lines>>>,
    meta: Arc<(Mutex<Vec<Seen>>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl FakeIrc {
    fn start(config: Arc<ServerConfig>, scripts: Vec<Script>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<Lines>>> = Arc::default();
        let meta: Arc<(Mutex<Vec<Seen>>, Condvar)> = Arc::default();
        let thread = {
            let seen = Arc::clone(&seen);
            let meta = Arc::clone(&meta);
            thread::spawn(move || {
                for script in scripts {
                    let Ok((socket, _)) = listener.accept() else {
                        return;
                    };
                    socket.set_read_timeout(Some(WAIT)).unwrap();
                    let mut first = [0u8; 1];
                    let first_byte = socket
                        .peek(&mut first)
                        .ok()
                        .filter(|&n| n == 1)
                        .map(|_| first[0]);
                    let received: Lines = Arc::default();
                    seen.lock().unwrap().push(Arc::clone(&received));
                    let connection = ServerConnection::new(Arc::clone(&config)).unwrap();
                    let mut stream = StreamOwned::new(connection, socket);
                    let mut tls_failed = false;
                    while stream.conn.is_handshaking() {
                        if stream.conn.complete_io(&mut stream.sock).is_err() {
                            tls_failed = true;
                            break;
                        }
                    }
                    if !tls_failed {
                        let mut session = Session {
                            stream,
                            pending: Vec::new(),
                            received: Arc::clone(&received),
                        };
                        script(&mut session);
                    }
                    let (list, ready) = &*meta;
                    list.lock().unwrap().push(Seen {
                        first_byte,
                        tls_failed,
                        lines: received.lock().unwrap().clone(),
                    });
                    ready.notify_all();
                }
            })
        };
        Self {
            port,
            seen,
            meta,
            thread: Some(thread),
        }
    }

    /// The sessions ended so far, once `count` of them have.
    fn ended(&self, count: usize) -> Vec<Seen> {
        let (list, ready) = &*self.meta;
        let (list, timeout) = ready
            .wait_timeout_while(list.lock().unwrap(), WAIT, |list| list.len() < count)
            .unwrap();
        assert!(!timeout.timed_out(), "{} sessions ended", list.len());
        list.clone()
    }

    fn connections(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    fn config(&self, trust: TlsTrust) -> TwitchChatConfig {
        TwitchChatConfig {
            host: "127.0.0.1".to_owned(),
            port: self.port,
            trust,
            connect_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_secs(30),
            reconnect_delay: Duration::from_millis(10),
            max_reconnect_delay: Duration::from_millis(50),
        }
    }
}

impl Drop for FakeIrc {
    fn drop(&mut self) {
        // The accept loop ends once its scripts are used; a test that
        // expects fewer connections leaves it waiting, which is fine.
        if let Some(thread) = self.thread.take() {
            // A test already failing must end with its own message: a second
            // panic here would abort the program without one.
            if thread.is_finished() && !thread::panicking() {
                thread.join().unwrap();
            }
        }
    }
}

fn server(scripts: Vec<Script>) -> (FakeIrc, TestCa) {
    let ca = TestCa::new("Open Record Test CA");
    let config = ca.server(&["localhost", "127.0.0.1"]).server_config();
    (FakeIrc::start(config, scripts), ca)
}

// --- A sink that records -----------------------------------------------

#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<ChatEvent>>,
    changed: Condvar,
}

impl ChatSink for Recorder {
    fn deliver(&self, event: ChatEvent) {
        self.events.lock().unwrap().push(event);
        self.changed.notify_all();
    }
}

impl Recorder {
    /// The events, once `done` holds for them.
    fn wait(&self, done: impl Fn(&[ChatEvent]) -> bool) -> Vec<ChatEvent> {
        let (events, timeout) = self
            .changed
            .wait_timeout_while(self.events.lock().unwrap(), WAIT, |events| !done(events))
            .unwrap();
        assert!(!timeout.timed_out(), "events so far: {:?}", *events);
        events.clone()
    }

    fn statuses(events: &[ChatEvent]) -> Vec<ChatStatus> {
        events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::Status(status) => Some(*status),
                _ => None,
            })
            .collect()
    }
}

fn has(events: &[ChatEvent], wanted: &ChatEvent) -> bool {
    events.contains(wanted)
}

fn id(value: &str) -> ProviderId {
    ProviderId::new(value).unwrap()
}

// --- Tests -------------------------------------------------------------

#[test]
fn reads_messages_and_moderation_anonymously_over_tls() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.send(
            "@badge-info=subscriber/8;badges=moderator/1,subscriber/6;color=#1E90FF;\
             display-name=Nova\\sPlays;emotes=25:6-10;id=m-1;tmi-sent-ts=1700000000000;\
             user-id=1337 :novaplays!novaplays@novaplays.tmi.twitch.tv PRIVMSG #nova \
             :hello Kappa \u{e9}t\u{e9}",
        );
        session.send(
            "@id=m-2;user-id=7;display-name=Other;tmi-sent-ts=1700000000500 \
             :other!other@other.tmi.twitch.tv PRIVMSG #nova :second",
        );
        session.send(
            "@login=other;target-msg-id=m-2;tmi-sent-ts=1700000001000 \
             :tmi.twitch.tv CLEARMSG #nova :second",
        );
        session.send(
            "@ban-duration=600;target-user-id=1337;tmi-sent-ts=1700000002000 \
             :tmi.twitch.tv CLEARCHAT #nova :novaplays",
        );
        session.send("@tmi-sent-ts=1700000003000 :tmi.twitch.tv CLEARCHAT #nova");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let chat = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())));
    let connection = chat
        .join("#Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .expect("valid channel");
    let events = recorder.wait(|events| has(events, &ChatEvent::ChatCleared));
    drop(connection);

    assert_eq!(
        Recorder::statuses(&events),
        [ChatStatus::Connecting, ChatStatus::Joined]
    );
    let messages: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Message(message) => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(messages.len(), 2);
    let first = messages[0];
    assert_eq!(first.platform().as_str(), "twitch");
    assert_eq!(first.author().display_name(), "Nova Plays");
    assert_eq!(first.author().color(), Some(0x1E_90FF));
    assert_eq!(
        first.author().badges(),
        &[AuthorBadge::Moderator, AuthorBadge::Subscriber]
    );
    assert_eq!(first.provider_id(), Some(&id("m-1")));
    assert_eq!(first.author().id(), Some(&id("1337")));
    assert_eq!(
        first.segments(),
        &[
            Segment::Text("hello ".to_owned()),
            Segment::Emote {
                code: "Kappa".to_owned(),
                image: ImageRef::new(
                    "https://static-cdn.jtvnw.net/emoticons/v2/25/static/dark/1.0"
                )
            },
            Segment::Text(" \u{e9}t\u{e9}".to_owned()),
        ]
    );
    let moderation: Vec<_> = events
        .iter()
        .filter(|event| !matches!(event, ChatEvent::Message(_) | ChatEvent::Status(_)))
        .cloned()
        .collect();
    assert_eq!(
        moderation,
        [
            ChatEvent::MessageDeleted(id("m-2")),
            ChatEvent::UserCleared(id("1337")),
            ChatEvent::ChatCleared,
        ]
    );

    // What the client sent: no password, an anonymous nick, the
    // capabilities and the channel in lower case.
    let seen = server.ended(1);
    assert_eq!(seen[0].first_byte, Some(0x16), "a TLS handshake first");
    let lines = &seen[0].lines;
    assert!(
        lines.iter().all(|line| !line.starts_with("PASS")),
        "{lines:?}"
    );
    assert_eq!(lines[0], "CAP REQ :twitch.tv/tags twitch.tv/commands");
    let nick = lines[1]
        .strip_prefix("NICK justinfan")
        .expect("anonymous nick");
    assert!(nick.bytes().all(|b| b.is_ascii_digit()) && !nick.is_empty());
    assert_eq!(lines[2], "JOIN #nova");
}

#[test]
fn answers_ping_with_pong() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.send("PING :tmi.twitch.tv");
        session.expect("PONG");
        session.send(":a!a@a PRIVMSG #nova :after the pong");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    recorder.wait(|events| events.iter().any(|e| matches!(e, ChatEvent::Message(_))));
    drop(connection);
    let lines = &server.ended(1)[0].lines;
    assert!(
        lines.iter().any(|line| line == "PONG :tmi.twitch.tv"),
        "{lines:?}"
    );
}

#[test]
fn reconnects_when_the_server_asks() {
    let (server, ca) = server(vec![
        Box::new(|session: &mut Session| {
            session.welcome();
            session.send(":tmi.twitch.tv RECONNECT");
            session.until_closed();
        }),
        Box::new(|session: &mut Session| {
            session.welcome();
            session.send(":a!a@a PRIVMSG #nova :on the new connection");
            session.until_closed();
        }),
    ]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| events.iter().any(|e| matches!(e, ChatEvent::Message(_))));
    drop(connection);
    assert_eq!(
        Recorder::statuses(&events),
        [
            ChatStatus::Connecting,
            ChatStatus::Joined,
            ChatStatus::Reconnecting {
                attempt: 1,
                cause: ChatError::Closed
            },
            ChatStatus::Joined,
        ]
    );
    let seen = server.ended(2);
    assert!(seen[1].lines.iter().any(|line| line == "JOIN #nova"));
}

#[test]
fn reconnects_after_the_connection_drops() {
    let (server, ca) = server(vec![
        Box::new(|session: &mut Session| {
            session.expect("NICK ");
            // Returning closes the connection.
        }),
        Box::new(|session: &mut Session| {
            session.welcome();
            session.until_closed();
        }),
    ]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| Recorder::statuses(events).contains(&ChatStatus::Joined));
    drop(connection);
    let statuses = Recorder::statuses(&events);
    assert_eq!(statuses[0], ChatStatus::Connecting);
    assert!(
        matches!(
            statuses[1],
            ChatStatus::Reconnecting {
                attempt: 1,
                cause: ChatError::Network | ChatError::Tls
            }
        ),
        "{statuses:?}"
    );
    assert_eq!(statuses.last(), Some(&ChatStatus::Joined));
}

#[test]
fn an_untrusted_certificate_stops_for_good_without_plain_irc() {
    let (server, _ca) = server(vec![Box::new(|_: &mut Session| {})]);
    let other = TestCa::new("Some Other CA");
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(other.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| {
        Recorder::statuses(events)
            .iter()
            .any(|s| matches!(s, ChatStatus::Failed(_)))
    });
    assert_eq!(
        Recorder::statuses(&events),
        [
            ChatStatus::Connecting,
            ChatStatus::Failed(ChatError::Certificate)
        ]
    );
    let seen = server.ended(1);
    assert_eq!(seen[0].first_byte, Some(0x16));
    assert!(seen[0].tls_failed);
    assert_eq!(seen[0].lines.len(), 0, "nothing sent in the clear");
    // No second attempt.
    thread::sleep(Duration::from_millis(300));
    assert_eq!(server.connections(), 1);
    drop(connection);
}

#[test]
fn a_refused_login_stops_for_good() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.expect("NICK ");
        session.send(":tmi.twitch.tv NOTICE * :Login authentication failed");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| {
        Recorder::statuses(events)
            .iter()
            .any(|s| matches!(s, ChatStatus::Failed(_)))
    });
    assert_eq!(
        Recorder::statuses(&events).last(),
        Some(&ChatStatus::Failed(ChatError::Refused))
    );
    drop(connection);
    server.ended(1);
    assert_eq!(server.connections(), 1);
}

#[test]
fn an_overlong_line_is_skipped_and_reading_goes_on() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        let mut junk = b"@a=".to_vec();
        junk.extend(std::iter::repeat_n(b'x', 64 * 1024));
        junk.extend_from_slice(b" :a!a@a PRIVMSG #nova :hidden\r\n");
        session.send_raw(&junk);
        session.send(":a!a@a PRIVMSG #nova :visible");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| events.iter().any(|e| matches!(e, ChatEvent::Message(_))));
    drop(connection);
    let texts: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Message(message) => Some(message.plain_text()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["visible"]);
    server.ended(1);
}

#[test]
fn a_bad_channel_name_is_refused_before_connecting() {
    let (server, ca) = server(vec![]);
    let chat = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())));
    for bad in ["two words", "nova\r\nPRIVMSG #x :hi", ""] {
        let result = chat.join(bad, Arc::new(Recorder::default()));
        assert_eq!(result.err(), Some(ChatError::InvalidChannel));
    }
    thread::sleep(Duration::from_millis(100));
    assert_eq!(server.connections(), 0);
}

#[test]
fn the_chat_service_shows_twitch_messages_and_leaves_promptly() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.send(
            "@id=m-1;user-id=1;display-name=Viewer :viewer!viewer@viewer.tmi.twitch.tv \
             PRIVMSG #nova :\u{202e}hello",
        );
        session.until_closed();
    })]);
    let service = Arc::new(ChatService::default());
    service
        .join(
            &TwitchChat::new(server.config(TlsTrust::Roots(ca.roots()))),
            "Nova",
        )
        .unwrap();
    let deadline = Instant::now() + WAIT;
    while service.view(10).entries.is_empty() {
        assert!(Instant::now() < deadline, "no message arrived");
        thread::sleep(Duration::from_millis(10));
    }
    let view = service.view(10);
    assert_eq!(view.channels[0].status, ChatStatus::Joined);
    let lines = view.lines();
    assert_eq!(lines[0].author, "Viewer");
    assert_eq!(lines[0].segments, [Segment::Text("hello".to_owned())]);

    let started = Instant::now();
    service.leave(&PlatformId::new("twitch"), "nova");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(service.channels().len(), 0);
    server.ended(1);
}

// --- Writing with a linked account ---------------------------------------

/// An account linked to `Nova`, whose tokens are `token-0`, `token-1`,
/// one more each time the platform refused one.
#[derive(Default)]
struct Account {
    refused: Mutex<usize>,
}

impl ChatSignIns for Account {
    fn linked(&self, platform: &PlatformId, channel: &str, scopes: &[&str]) -> bool {
        platform.as_str() == "twitch" && channel == "Nova" && scopes.contains(&"chat:edit")
    }

    fn sign_in(&self, _: &PlatformId, channel: &str) -> Option<ChatSignIn> {
        assert_eq!(channel, "Nova", "asked as the destination names it");
        Some(ChatSignIn {
            token: Secret::new(format!("token-{}", self.refused.lock().unwrap())),
            client_id: "client".to_owned(),
        })
    }

    fn refused(&self, _: &PlatformId, _: &str) {
        *self.refused.lock().unwrap() += 1;
    }
}

/// A login refused, as Twitch says it.
fn refuse(session: &mut Session) {
    session.expect("NICK ");
    session.send(":tmi.twitch.tv NOTICE * :Login authentication failed");
    session.until_closed();
}

#[test]
fn a_linked_account_writes_and_sees_its_own_message() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        // Twitch describes the account at the join too, here after the
        // user wrote: that is not the message, taken.
        thread::sleep(Duration::from_millis(300));
        session.send("@display-name=Nova;id=join;mod=1 :tmi.twitch.tv USERSTATE #nova");
        session.expect("PRIVMSG");
        session.send(
            "@badges=broadcaster/1;color=#1E90FF;display-name=Nova;id=own-1 \
             :tmi.twitch.tv USERSTATE #nova",
        );
        session.expect("PRIVMSG");
        session.send("@msg-id=msg_duplicate :tmi.twitch.tv NOTICE #nova :identical");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let chat = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .with_sign_ins(Arc::new(Account::default()));
    assert!(!chat.capabilities_in("someone else").write);
    let capabilities = chat.capabilities_in("Nova");
    assert!(capabilities.read && capabilities.write);
    assert_eq!(capabilities.max_outgoing_chars, 500);
    let mut connection = chat
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    recorder.wait(|events| Recorder::statuses(events).contains(&ChatStatus::Joined));
    connection.send("hello\r\nPRIVMSG #other :x").unwrap();
    let events = recorder.wait(|events| events.iter().any(|e| matches!(e, ChatEvent::Message(_))));
    let own = events
        .iter()
        .find_map(|event| match event {
            ChatEvent::Message(message) => Some(message),
            _ => None,
        })
        .unwrap();
    assert_eq!(own.author().display_name(), "Nova");
    assert_eq!(own.author().badges(), &[AuthorBadge::Broadcaster]);
    assert_eq!(own.provider_id(), Some(&id("own-1")));
    assert_eq!(own.plain_text(), "hello  PRIVMSG #other :x");
    // Twitch refuses the next one.
    connection.send("again").unwrap();
    let events = recorder.wait(|events| has(events, &ChatEvent::NotSent(ChatError::Refused)));
    assert_eq!(
        connection.send(&"x".repeat(501)),
        Err(ChatError::TooLong { max: 500 })
    );
    drop(connection);
    assert_eq!(
        Recorder::statuses(&events),
        [ChatStatus::Connecting, ChatStatus::Joined]
    );
    let lines = &server.ended(1)[0].lines;
    assert_eq!(lines[1], "PASS oauth:token-0");
    assert_eq!(lines[2], "NICK nova");
    assert_eq!(
        lines[4..],
        [
            "PRIVMSG #nova :hello  PRIVMSG #other :x",
            "PRIVMSG #nova :again"
        ]
    );
}

#[test]
fn a_refused_token_is_renewed_once_and_then_the_chat_is_read_anonymously() {
    let (server, ca) = server(vec![
        Box::new(refuse),
        Box::new(refuse),
        Box::new(|session: &mut Session| {
            session.welcome();
            session.until_closed();
        }),
    ]);
    let recorder = Arc::new(Recorder::default());
    let mut connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .with_sign_ins(Arc::new(Account::default()))
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    recorder.wait(|events| Recorder::statuses(events).contains(&ChatStatus::Joined));
    connection.send("hello").unwrap();
    let events = recorder.wait(|events| has(events, &ChatEvent::NotSent(ChatError::NotSignedIn)));
    drop(connection);
    // Said once, before the chat is joined without the account.
    let at = |wanted: &ChatEvent| events.iter().position(|event| event == wanted);
    let signed_out = at(&ChatEvent::SignedIn(false)).expect("the refusal is said");
    assert!(Some(signed_out) < at(&ChatEvent::Status(ChatStatus::Joined)));
    let seen = server.ended(3);
    assert_eq!(seen[0].lines[1], "PASS oauth:token-0");
    assert_eq!(seen[1].lines[1], "PASS oauth:token-1");
    assert!(seen[2].lines[1].starts_with("NICK justinfan"));
    assert!(seen[2].lines.iter().all(|line| !line.contains("PRIVMSG")));
}

/// An account whose token cannot be had at first, as during an outage.
#[derive(Default)]
struct Late(Mutex<usize>);

impl ChatSignIns for Late {
    fn linked(&self, _: &PlatformId, _: &str, _: &[&str]) -> bool {
        true
    }

    fn sign_in(&self, _: &PlatformId, _: &str) -> Option<ChatSignIn> {
        let mut asked = self.0.lock().unwrap();
        *asked += 1;
        (*asked > 1).then(|| ChatSignIn {
            token: Secret::new("token".to_owned()),
            client_id: "client".to_owned(),
        })
    }

    fn refused(&self, _: &PlatformId, _: &str) {}
}

#[test]
fn a_sign_in_that_works_again_after_a_reconnection_is_said() {
    let (server, ca) = server(vec![
        Box::new(|session: &mut Session| {
            session.welcome();
            session.send(":tmi.twitch.tv RECONNECT");
        }),
        Box::new(|session: &mut Session| {
            session.welcome();
            session.until_closed();
        }),
    ]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .with_sign_ins(Arc::new(Late::default()))
        .join("Nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let events = recorder.wait(|events| has(events, &ChatEvent::SignedIn(true)));
    drop(connection);
    let said: Vec<bool> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::SignedIn(works) => Some(*works),
            _ => None,
        })
        .collect();
    assert_eq!(said, [false, true]);
    assert!(server.ended(2)[0].lines[1].starts_with("NICK justinfan"));
}

#[test]
fn a_chat_without_an_account_takes_no_message() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let mut connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    recorder.wait(|events| Recorder::statuses(events).contains(&ChatStatus::Joined));
    assert_eq!(connection.send("hello"), Err(ChatError::NotSignedIn));
    drop(connection);
}

#[test]
fn subscriptions_raids_and_cheers_are_alerts() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.send(
            "@display-name=Nova;login=nova;msg-id=resub;msg-param-cumulative-months=3;\
             user-id=1 :tmi.twitch.tv USERNOTICE #nova :still here",
        );
        session.send(
            "@login=orion;msg-id=raid;msg-param-displayName=Orion;msg-param-viewerCount=15 \
             :tmi.twitch.tv USERNOTICE #nova",
        );
        session.send("@bits=50;display-name=Luna :luna!luna@luna PRIVMSG #nova :Cheer50 gg");
        session.until_closed();
    })]);
    let recorder = Arc::new(Recorder::default());
    let connection = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .join("nova", Arc::clone(&recorder) as Arc<dyn ChatSink>)
        .unwrap();
    let alerts = |events: &[ChatEvent]| -> Vec<(String, AlertKind)> {
        events
            .iter()
            .filter_map(|event| match event {
                ChatEvent::Alert(alert) => Some((alert.name().to_owned(), *alert.kind())),
                _ => None,
            })
            .collect()
    };
    let events = recorder.wait(|events| alerts(events).len() == 3);
    drop(connection);
    let months = 3;
    assert_eq!(
        alerts(&events),
        [
            (
                "Nova".to_owned(),
                AlertKind::Subscription {
                    months,
                    gifted: false
                }
            ),
            ("Orion".to_owned(), AlertKind::Raid { viewers: 15 }),
            ("Luna".to_owned(), AlertKind::Cheer { bits: 50 }),
        ]
    );
    // What the subscriber and the one who cheered wrote is in the chat.
    let texts: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::Message(message) => Some(message.plain_text()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["still here", "Cheer50 gg"]);
}

/// The destination selector's way: the chat of an enabled destination with
/// a linked account can be chosen, and what is sent there is in the
/// history once Twitch took it.
#[test]
fn a_message_sent_to_a_chosen_destination_reaches_its_chat_and_the_history() {
    let (server, ca) = server(vec![Box::new(|session: &mut Session| {
        session.welcome();
        session.expect("PRIVMSG");
        session.send("@display-name=Nova;id=own-1 :tmi.twitch.tv USERSTATE #nova");
        session.until_closed();
    })]);
    let chat = Arc::new(ChatService::default());
    let provider = TwitchChat::new(server.config(TlsTrust::Roots(ca.roots())))
        .with_sign_ins(Arc::new(Account::default()));
    let destination = |id: u64, channel: &str| Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: channel.to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled: id == 1,
    };
    let destinations = [destination(1, "Nova"), destination(2, "luna")];
    let providers: [Arc<dyn ChatProvider>; 1] = [Arc::new(provider)];
    assert_eq!(chat.join_destinations(&providers, &destinations).joined, 1);
    chat.sync_joined_destinations(&destinations);
    assert!(chat.select_target(DestinationId::from_raw(2)).is_err());
    chat.select_target(DestinationId::from_raw(1)).unwrap();
    let outcomes = chat.send("hello from the panel").unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].result, Ok(()));
    let deadline = Instant::now() + WAIT;
    while chat.view(10).entries.is_empty() {
        assert!(Instant::now() < deadline, "the message did not come back");
        thread::sleep(Duration::from_millis(10));
    }
    let lines = chat.view(10).lines();
    assert_eq!(lines[0].author, "Nova");
    assert_eq!(
        lines[0].segments,
        [Segment::Text("hello from the panel".to_owned())]
    );
    chat.leave_all();
    let sent = &server.ended(1)[0].lines;
    assert_eq!(sent.last().unwrap(), "PRIVMSG #nova :hello from the panel");
}
