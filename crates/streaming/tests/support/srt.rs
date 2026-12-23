//! An SRT server on loopback, made of the listener half of the
//! `srt-protocol` crate, and a small reader of the transport stream it
//! receives (ADR-0312).

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use srt_protocol::connection::{Connection, DuplexConnection};
use srt_protocol::options::{Passphrase, SocketOptions};
use srt_protocol::packet::{ControlTypes, Packet, RejectReason, ServerRejectReason, TimeStamp};
use srt_protocol::protocol::pending_connection::listen::Listen;
use srt_protocol::protocol::pending_connection::{
    AccessControlRequest, AccessControlResponse, ConnectionResult,
};
use srt_protocol::settings::{ConnInitSettings, KeySettings};

/// The time on the server's clock in its first answer.
const UPTIME_MICROS: u32 = 3_600_000_000;

/// How the server treats a caller.
#[derive(Debug, Clone, Default)]
pub struct Behavior {
    /// The passphrase the stream must be encrypted with.
    pub passphrase: Option<&'static str>,
    /// The only stream ID let in.
    pub stream_id: Option<&'static str>,
    /// Lose one datagram in this many, once connected.
    pub lose_one_in: Option<u32>,
    /// Stop answering, without a word, after this many bytes of media.
    pub silent_after: Option<usize>,
    /// Hang up after this many bytes of media.
    pub close_after: Option<usize>,
}

/// One caller, from its handshake to its end.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub stream_id: Option<String>,
    pub encrypted: bool,
    /// The latency both sides settled on.
    pub latency: Duration,
    /// The time the caller's second handshake packet carries. The media's
    /// times count from it.
    pub called_at: Duration,
    /// The media, in order, as the protocol delivered it.
    pub media: Vec<u8>,
    /// Datagrams the server pretended not to get.
    pub lost: u32,
    /// Whether the caller said it was done.
    pub goodbye: bool,
    /// Whether the connection is over, said or not.
    pub ended: bool,
}

/// The server: one thread, one caller at a time.
pub struct SrtServer {
    port: u16,
    sessions: Arc<Mutex<Vec<Session>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SrtServer {
    /// Serve callers in order, each with the next of `behaviors`; the
    /// last one serves every caller after it.
    pub fn start(behaviors: Vec<Behavior>) -> Self {
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        // Never a read with a time limit: Windows loses the datagram that
        // comes as the limit runs out.
        socket.set_nonblocking(true).unwrap();
        let sessions = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (sessions, stop) = (Arc::clone(&sessions), Arc::clone(&stop));
            move || {
                let mut next = 0;
                while !stop.load(Ordering::SeqCst) {
                    let behavior = &behaviors[next.min(behaviors.len() - 1)];
                    if serve(&socket, behavior, &sessions, &stop) {
                        next += 1;
                    }
                }
            }
        });
        Self {
            port,
            sessions,
            stop,
            thread: Some(thread),
        }
    }

    pub fn url(&self) -> String {
        format!("srt://127.0.0.1:{}", self.port)
    }

    pub fn sessions(&self) -> Vec<Session> {
        self.sessions.lock().unwrap().clone()
    }

    /// The sessions once `done` accepts them; panics after `timeout`.
    pub fn wait_until(&self, timeout: Duration, done: impl Fn(&[Session]) -> bool) -> Vec<Session> {
        let deadline = Instant::now() + timeout;
        loop {
            let sessions = self.sessions();
            if done(&sessions) {
                return sessions;
            }
            let sizes: Vec<_> = sessions.iter().map(|s| (s.media.len(), s.ended)).collect();
            assert!(Instant::now() < deadline, "sessions so far: {sizes:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for SrtServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn send(socket: &UdpSocket, packet: &Packet, to: SocketAddr) {
    let mut out = Vec::new();
    packet.serialize(&mut out);
    let _ = socket.send_to(&out, to);
}

/// What has arrived, if it is SRT; `None` after a millisecond or so when
/// nothing has.
fn receive(socket: &UdpSocket) -> Option<(Packet, SocketAddr)> {
    let mut buffer = [0; 2048];
    let Ok((len, from)) = socket.recv_from(&mut buffer) else {
        std::thread::sleep(Duration::from_millis(1));
        return None;
    };
    Some((Packet::parse(&mut &buffer[..len], false).ok()?, from))
}

/// Wait for a caller and serve it to its end. `false` when none was let
/// in before the server stopped.
fn serve(
    socket: &UdpSocket,
    behavior: &Behavior,
    sessions: &Mutex<Vec<Session>>,
    stop: &AtomicBool,
) -> bool {
    let settings: ConnInitSettings = SocketOptions::default().into();
    let mut listen = Listen::new(settings, true);
    let mut stream_id = None;
    let mut called_at = Duration::ZERO;
    while !stop.load(Ordering::SeqCst) {
        let Some((packet, from)) = receive(socket) else {
            continue;
        };
        let now = Instant::now();
        if let Packet::Control(control) = &packet {
            called_at = Duration::from_micros(control.timestamp.as_micros().into());
        }
        let mut result = listen.handle_packet(now, Ok((packet, from)));
        if let ConnectionResult::RequestAccess(request) = &result {
            stream_id = request.stream_id.as_ref().map(ToString::to_string);
            let answer = admit(behavior, request);
            result = listen.handle_access_control_response(now, answer);
        }
        match result {
            ConnectionResult::SendPacket((mut packet, to)) => {
                // As a server that has been up for a while answers.
                if let Packet::Control(control) = &mut packet {
                    control.timestamp = TimeStamp::from_micros(UPTIME_MICROS);
                }
                send(socket, &packet, to);
            }
            ConnectionResult::Reject(Some((packet, to)), _) => send(socket, &packet, to),
            ConnectionResult::Connected(answer, connection) => {
                if let Some((packet, to)) = answer {
                    send(socket, &packet, to);
                }
                sessions.lock().unwrap().push(Session {
                    stream_id,
                    encrypted: connection.settings.cipher.is_some(),
                    latency: connection.settings.recv_tsbpd_latency,
                    called_at,
                    ..Session::default()
                });
                watch(socket, behavior, connection, sessions, stop);
                return true;
            }
            _ => {}
        }
    }
    false
}

fn admit(behavior: &Behavior, request: &AccessControlRequest) -> AccessControlResponse {
    let known = behavior.stream_id.is_none_or(|id| {
        request
            .stream_id
            .as_ref()
            .is_some_and(|given| **given == id)
    });
    if known {
        AccessControlResponse::Accepted(behavior.passphrase.map(|passphrase| KeySettings {
            key_size: request.key_size,
            passphrase: Passphrase::from(passphrase),
        }))
    } else {
        AccessControlResponse::Rejected(RejectReason::Server(ServerRejectReason::Unauthorized))
    }
}

/// Receive the stream of one caller into the last of `sessions`.
fn watch(
    socket: &UdpSocket,
    behavior: &Behavior,
    connection: Connection,
    sessions: &Mutex<Vec<Session>>,
    stop: &AtomicBool,
) {
    let mut connection = DuplexConnection::new(connection);
    let session = |change: &dyn Fn(&mut Session)| {
        change(sessions.lock().unwrap().last_mut().unwrap());
    };
    let mut datagrams = 0_u32;
    let mut media = 0;
    while !stop.load(Ordering::SeqCst) {
        let packet = receive(socket);
        let now = Instant::now();
        if let Some(packet) = packet {
            datagrams += 1;
            if let Packet::Control(control) = &packet.0 {
                if control.control_type == ControlTypes::Shutdown {
                    session(&|session| session.goodbye = true);
                }
            }
            if behavior
                .lose_one_in
                .is_some_and(|n| datagrams.is_multiple_of(n))
            {
                session(&|session| session.lost += 1);
            } else {
                connection.handle_packet_input(now, Ok(packet));
            }
        }
        if connection.should_close(now) {
            session(&|session| session.ended = true);
            return;
        }
        while let Some((_, data)) = connection.next_data(now) {
            media += data.len();
            session(&|session| session.media.extend_from_slice(&data));
        }
        if behavior.close_after.is_some_and(|limit| media >= limit) {
            connection.on_peer_idle_timeout(now);
        }
        while let Some((packet, to)) = connection.next_packet(now) {
            send(socket, &packet, to);
        }
        if behavior.close_after.is_some_and(|limit| media >= limit) {
            return;
        }
        if behavior.silent_after.is_some_and(|limit| media >= limit) {
            while !stop.load(Ordering::SeqCst) {
                let _ = receive(socket);
            }
        }
    }
}

/// One access unit or audio frame taken out of a transport stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub pid: u16,
    /// Presentation time in ticks of 90 kHz.
    pub pts: u64,
    /// Whether a decoder may start here.
    pub random_access: bool,
    pub data: Vec<u8>,
}

/// The elementary streams of `stream`, checking the continuity counters.
pub fn units(stream: &[u8]) -> Vec<Unit> {
    assert_eq!(stream.len() % 188, 0, "whole transport packets");
    let mut units: Vec<Unit> = Vec::new();
    let mut counters = std::collections::HashMap::new();
    for packet in stream.chunks(188) {
        assert_eq!(packet[0], 0x47);
        let pid = u16::from_be_bytes([packet[1] & 0x1F, packet[2]]);
        let counter = packet[3] & 0x0F;
        if let Some(last) = counters.insert(pid, counter) {
            assert_eq!(counter, (last + 1) % 16, "a packet of {pid:#x} is missing");
        }
        let (mut at, mut random_access) = (4, false);
        if packet[3] & 0x20 != 0 {
            random_access = packet[4] > 0 && packet[5] & 0x40 != 0;
            at += 1 + usize::from(packet[4]);
        }
        let payload = &packet[at..];
        if !(0x100..0x1000).contains(&pid) {
            continue;
        }
        if packet[1] & 0x40 == 0 {
            let unit = units.iter_mut().rfind(|unit| unit.pid == pid).unwrap();
            unit.data.extend_from_slice(payload);
            continue;
        }
        let part = |at: usize| u64::from(payload[at]);
        units.push(Unit {
            pid,
            pts: (part(9) >> 1 & 7) << 30
                | part(10) << 22
                | (part(11) >> 1) << 15
                | part(12) << 7
                | part(13) >> 1,
            random_access,
            data: payload[9 + usize::from(payload[8])..].to_vec(),
        });
    }
    units
}
