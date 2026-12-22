//! Chat as the app joins it (ADR-0255): the enabled Twitch destinations
//! joined through `ChatService::join_destinations` with the Twitch
//! adapter, against an IRC server in this process on the loopback
//! interface over TLS with a throw-away certificate authority. The
//! messages reach the panel's view and the chat widget's lines, and
//! turning the destination off leaves the chat. No real Twitch server is
//! contacted.

#[path = "support/certs.rs"]
mod certs;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::chat::{ChatProvider, ChatStatus};
use openrecord_application::services::chat::ChatService;
use openrecord_domain::chat::{Segment, UnixMillis};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::ChatWidget;
use openrecord_domain::stream::{Destination, Protocol};
use openrecord_streaming::chat::{TwitchChat, TwitchChatConfig};
use openrecord_streaming::TlsTrust;
use rustls::{ServerConnection, StreamOwned};

use certs::TestCa;

const WAIT: Duration = Duration::from_secs(10);

/// What the server tells the test.
enum Seen {
    /// The client asked to join this channel.
    Joined(String),
    /// The client closed the connection.
    Closed,
}

/// Accepts one TLS connection, logs the client in as Twitch does, sends
/// one message and waits for the client to leave.
fn serve(listener: TcpListener, ca: &TestCa, seen: mpsc::Sender<Seen>) -> thread::JoinHandle<()> {
    let config = ca.server(&["localhost", "127.0.0.1"]).server_config();
    thread::spawn(move || {
        let Ok((socket, _)) = listener.accept() else {
            return;
        };
        socket.set_read_timeout(Some(WAIT)).unwrap();
        let mut stream: Server = StreamOwned::new(ServerConnection::new(config).unwrap(), socket);
        let mut pending = Vec::new();
        let mut nick = String::new();
        let mut channel = String::new();
        while channel.is_empty() {
            let Some(received) = line(&mut stream, &mut pending) else {
                return;
            };
            if let Some(name) = received.strip_prefix("NICK ") {
                name.clone_into(&mut nick);
                send(
                    &mut stream,
                    &format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!"),
                );
            }
            if let Some(name) = received.strip_prefix("JOIN ") {
                name.clone_into(&mut channel);
            }
        }
        seen.send(Seen::Joined(channel.clone())).unwrap();
        send(
            &mut stream,
            &format!(":{nick}!{nick}@{nick}.tmi.twitch.tv JOIN {channel}"),
        );
        send(
            &mut stream,
            &format!(
                "@id=m-1;user-id=7;display-name=Viewer;tmi-sent-ts=1700000000000 \
                 :viewer!viewer@viewer.tmi.twitch.tv PRIVMSG {channel} :hello from the loopback"
            ),
        );
        // Only a close or a reset counts, never the read timeout.
        let mut buffer = [0u8; 4096];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return;
                }
                Err(_) => break,
            }
        }
        seen.send(Seen::Closed).unwrap();
    })
}

type Server = StreamOwned<ServerConnection, TcpStream>;

/// The next line from the client, without CR LF; `None` once it closed.
fn line(stream: &mut Server, pending: &mut Vec<u8>) -> Option<String> {
    loop {
        if let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=end).collect();
            return Some(
                String::from_utf8_lossy(&raw)
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
            );
        }
        let mut buffer = [0u8; 4096];
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return None,
            Ok(read) => pending.extend_from_slice(&buffer[..read]),
        }
    }
}

fn send(stream: &mut Server, line: &str) {
    stream.write_all(format!("{line}\r\n").as_bytes()).unwrap();
    stream.flush().unwrap();
}

fn twitch(id: u64, channel: &str, enabled: bool) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new("twitch"),
        channel: channel.to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: None,
        enabled,
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "waited for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_enabled_twitch_destination_is_joined_read_and_left() {
    let ca = TestCa::new("Open Record Test CA");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (seen_tx, seen) = mpsc::channel();
    let server = serve(listener, &ca, seen_tx);
    let providers: Vec<Arc<dyn ChatProvider>> = vec![Arc::new(TwitchChat::new(TwitchChatConfig {
        host: "127.0.0.1".to_owned(),
        port,
        trust: TlsTrust::Roots(ca.roots()),
        connect_timeout: Duration::from_secs(5),
        idle_timeout: Duration::from_secs(30),
        reconnect_delay: Duration::from_millis(10),
        max_reconnect_delay: Duration::from_millis(50),
    }))];
    let chat = Arc::new(ChatService::default());
    let destinations = [twitch(1, "Nova", true), twitch(2, "luna", false)];

    let report = chat.join_destinations(&providers, &destinations);
    assert_eq!((report.joined, report.refused, report.left), (1, 0, 0));
    match seen.recv_timeout(WAIT).expect("the client joined") {
        Seen::Joined(channel) => assert_eq!(channel, "#nova"),
        Seen::Closed => panic!("closed before joining"),
    }
    wait_for("the message", || chat.view(10).entries.len() == 1);
    let channels = chat.channels();
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0].status, ChatStatus::Joined);

    // The panel's rows and the widget's lines come from the same message.
    let lines = chat.view(10).lines();
    assert_eq!(lines[0].author, "Viewer");
    assert_eq!(
        lines[0].segments,
        [Segment::Text("hello from the loopback".to_owned())]
    );
    let widget = chat.widget_lines(
        &ChatWidget::default(),
        UnixMillis::from_millis(1_700_000_001_000),
    );
    assert_eq!(widget.lines.len(), 1);
    assert_eq!(widget.lines[0].author, "Viewer");
    assert_eq!(widget.revision, chat.revision());

    // Turned off: the chat is left and the server sees the client go.
    let report = chat.join_destinations(&providers, &[twitch(1, "Nova", false)]);
    assert_eq!(report.left, 1);
    assert!(matches!(seen.recv_timeout(WAIT), Ok(Seen::Closed)));
    assert_eq!(chat.channels().len(), 0);
    // The messages already read stay.
    assert_eq!(chat.view(10).entries.len(), 1);
    server.join().unwrap();
}
