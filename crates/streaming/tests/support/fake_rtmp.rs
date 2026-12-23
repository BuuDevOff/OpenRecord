//! An in-process RTMP and RTMPS ingest server for tests.
//!
//! Its handshake, chunk parser and AMF0 code are written independently of
//! the crate, from RTMP 1.0 and AMF0, so a mistake in the client is not
//! mirrored here. It answers the publishing sequence the way FFmpeg's
//! listen mode and common ingest servers do, records every byte the client
//! sends, and can misbehave on purpose ([`Behavior`]).
//!
//! One flag per scenario, and a server loop that reads top to bottom like
//! the protocol, are clearer here than smaller pieces.
#![allow(clippy::struct_excessive_bools, clippy::too_many_lines)]

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use socket2::{Domain, Socket, Type};

pub const HANDSHAKE_SIZE: usize = 1536;

/// How the server answers one connection.
#[derive(Debug, Clone)]
pub struct Behavior {
    /// The id `createStream` returns.
    pub stream_id: u32,
    /// Answer `connect` with `_error` / `NetConnection.Connect.Rejected`.
    pub reject_connect: bool,
    /// Answer `publish` with `NetStream.Publish.BadName`.
    pub reject_publish: bool,
    /// Answer `releaseStream` with `_error`, as some servers do.
    pub error_on_release_stream: bool,
    /// Answer `FCPublish` with `_error` (level "error") late: after the
    /// `createStream` result.
    pub late_fc_publish_error: bool,
    /// Send that same `_error` again after `NetStream.Publish.Start`.
    pub fc_publish_error_when_live: bool,
    /// Send Set Chunk Size before the `connect` result, and chunk every
    /// later message with it.
    pub server_chunk_size: Option<u32>,
    /// Window Acknowledgement Size sent after `connect`.
    pub window_ack_size: u32,
    /// Set Peer Bandwidth window sent after `connect`.
    pub peer_bandwidth: u32,
    /// Bytes of padding in the `NetStream.Publish.Start` description.
    pub status_padding: usize,
    /// Repeat the stream name in status descriptions, as servers do.
    pub echo_name: bool,
    /// Send a PingRequest after `NetStream.Publish.Start`.
    pub ping_after_publish: bool,
    /// Half-close after this many audio and video messages.
    pub close_after_media: Option<usize>,
    /// Stop reading after `NetStream.Publish.Start` until released, then
    /// close the connection.
    pub stall_after_publish: bool,
    /// With `stall_after_publish`: read again once released instead of
    /// closing, as a slow link that recovers.
    pub resume_after_stall: bool,
    /// Complete the handshake, then never answer.
    pub silent_after_handshake: bool,
    /// S0 version byte.
    pub version: u8,
    /// Count audio and video messages instead of keeping them, so that a
    /// long run does not grow the test process ([`Session::discarded`]).
    pub discard_media: bool,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            stream_id: 1,
            reject_connect: false,
            reject_publish: false,
            error_on_release_stream: false,
            late_fc_publish_error: false,
            fc_publish_error_when_live: false,
            server_chunk_size: None,
            window_ack_size: 2_500_000,
            peer_bandwidth: 2_500_000,
            status_padding: 0,
            echo_name: true,
            ping_after_publish: false,
            close_after_media: None,
            stall_after_publish: false,
            resume_after_stall: false,
            silent_after_handshake: false,
            version: 3,
            discard_media: false,
        }
    }
}

/// One message the client sent.
#[derive(Debug, Clone)]
pub struct Message {
    pub csid: u32,
    pub timestamp: u32,
    pub type_id: u8,
    pub stream_id: u32,
    pub payload: Vec<u8>,
    /// Header format of the first chunk.
    pub first_format: u8,
    /// Chunks the message spanned.
    pub chunks: usize,
    /// Continuation chunks that repeated the extended timestamp.
    pub repeated_extended: usize,
}

impl Message {
    /// The AMF0 values of a command or data message.
    pub fn amf(&self) -> Vec<Amf> {
        decode_all(&self.payload)
    }

    /// The command or data name.
    pub fn name(&self) -> Option<String> {
        if self.type_id != 20 && self.type_id != 18 {
            return None;
        }
        self.amf().first().and_then(Amf::str).map(str::to_owned)
    }
}

/// What happened on one connection.
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// The first byte on the wire, before any TLS.
    pub first_byte: Option<u8>,
    /// Why the TLS handshake failed, if it did.
    pub tls_error: Option<String>,
    pub c0: Option<u8>,
    pub c1: Vec<u8>,
    pub s1: Vec<u8>,
    pub c2: Vec<u8>,
    pub messages: Vec<Message>,
    /// Chunk size the client announced.
    pub client_chunk_size: Option<u32>,
    /// The `publish` command arrived.
    pub publish_seen: bool,
    /// Continuation chunks whose extended timestamp did not match.
    pub extended_mismatches: usize,
    /// The client closed the connection (EOF).
    pub client_closed: bool,
    /// The server is done with this connection.
    pub ended: bool,
    /// With [`Behavior::discard_media`]: what the media messages were.
    pub discarded: DiscardedMedia,
}

/// Audio and video messages counted and dropped by a server that does not
/// keep them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiscardedMedia {
    /// Audio messages.
    pub audio: u64,
    /// Video messages carrying a frame (AVC packet type 1), not the
    /// sequence header.
    pub video_frames: u64,
    /// Of those, keyframes (FLV frame type 1).
    pub keyframes: u64,
    /// Timestamp of the last video frame.
    pub last_video_timestamp: Option<u32>,
    /// Video frames whose timestamp was below the previous one.
    pub video_out_of_order: u64,
}

impl DiscardedMedia {
    fn count(&mut self, message: &Message) {
        if message.type_id == 8 {
            self.audio += 1;
            return;
        }
        if message.payload.get(1) != Some(&1) {
            return;
        }
        self.video_frames += 1;
        if message.payload.first().is_some_and(|byte| byte >> 4 == 1) {
            self.keyframes += 1;
        }
        if self
            .last_video_timestamp
            .is_some_and(|last| message.timestamp < last)
        {
            self.video_out_of_order += 1;
        }
        self.last_video_timestamp = Some(message.timestamp);
    }
}

impl Session {
    /// Messages of `type_id`.
    pub fn of_type(&self, type_id: u8) -> Vec<&Message> {
        self.messages
            .iter()
            .filter(|message| message.type_id == type_id)
            .collect()
    }

    /// Names of the commands and data messages, in order.
    pub fn command_names(&self) -> Vec<String> {
        self.messages.iter().filter_map(Message::name).collect()
    }

    /// The first command or data message named `name`.
    pub fn command(&self, name: &str) -> Option<&Message> {
        self.messages
            .iter()
            .find(|message| message.name().as_deref() == Some(name))
    }

    /// Audio and video messages.
    pub fn media(&self) -> Vec<&Message> {
        self.messages
            .iter()
            .filter(|message| message.type_id == 8 || message.type_id == 9)
            .collect()
    }
}

/// The server. Dropping it stops it.
pub struct FakeRtmp {
    addr: SocketAddr,
    sessions: Arc<Mutex<Vec<Session>>>,
    stop: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl FakeRtmp {
    /// A plain RTMP server; connection `n` uses `behaviors[n]`, or the
    /// last behavior.
    pub fn start(behaviors: Vec<Behavior>) -> Self {
        Self::start_with(behaviors, None)
    }

    /// An RTMPS server presenting `config`'s certificate.
    pub fn start_tls(behaviors: Vec<Behavior>, config: Arc<ServerConfig>) -> Self {
        Self::start_with(behaviors, Some(config))
    }

    fn start_with(behaviors: Vec<Behavior>, tls: Option<Arc<ServerConfig>>) -> Self {
        assert!(!behaviors.is_empty());
        let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        if behaviors
            .iter()
            .any(|behavior| behavior.stall_after_publish)
        {
            // Accepted sockets inherit a small receive buffer, so a server
            // that stops reading pushes back quickly.
            socket.set_recv_buffer_size(8 * 1024).unwrap();
        }
        // A loaded Windows may have no buffer or port left for a moment.
        let deadline = Instant::now() + Duration::from_secs(30);
        while let Err(error) = socket.bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into()) {
            assert!(
                error.raw_os_error() == Some(NO_BUFFER_SPACE) && Instant::now() < deadline,
                "{error}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        socket.listen(16).unwrap();
        let listener: TcpListener = socket.into();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let sessions = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let accept = {
            let sessions = Arc::clone(&sessions);
            let stop = Arc::clone(&stop);
            let release = Arc::clone(&release);
            std::thread::spawn(move || {
                let mut handlers = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    // Drop the handlers that are done: each held its
                    // thread's handle, one more per ended connection.
                    handlers.retain(|handler: &JoinHandle<()>| !handler.is_finished());
                    match listener.accept() {
                        Ok((tcp, _)) => {
                            let index = {
                                let mut sessions = sessions.lock().unwrap();
                                sessions.push(Session::default());
                                sessions.len() - 1
                            };
                            let behavior = behaviors
                                .get(index)
                                .unwrap_or_else(|| behaviors.last().unwrap())
                                .clone();
                            let shared = Shared {
                                sessions: Arc::clone(&sessions),
                                index,
                                stop: Arc::clone(&stop),
                                release: Arc::clone(&release),
                            };
                            let tls = tls.clone();
                            handlers.push(std::thread::spawn(move || {
                                serve(tcp, tls, &behavior, &shared);
                                shared.update(|session| session.ended = true);
                            }));
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
                for handler in handlers {
                    let _ = handler.join();
                }
            })
        };
        Self {
            addr,
            sessions,
            stop,
            release,
            accept: Some(accept),
        }
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// `scheme://host:port/path`.
    pub fn url(&self, scheme: &str, host: &str, path: &str) -> String {
        format!("{scheme}://{host}:{}/{path}", self.port())
    }

    /// Every connection so far.
    pub fn sessions(&self) -> Vec<Session> {
        self.sessions.lock().unwrap().clone()
    }

    /// Wait until `done` holds for the sessions, at most `timeout`.
    pub fn wait_until(&self, timeout: Duration, done: impl Fn(&[Session]) -> bool) -> Vec<Session> {
        let deadline = Instant::now() + timeout;
        loop {
            let sessions = self.sessions();
            if done(&sessions) {
                return sessions;
            }
            assert!(
                Instant::now() < deadline,
                "the fake server did not reach the expected state: {sessions:#?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Let stalled connections read again.
    pub fn release(&self) {
        self.release.store(true, Ordering::SeqCst);
    }
}

impl Drop for FakeRtmp {
    fn drop(&mut self) {
        self.release.store(true, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

struct Shared {
    sessions: Arc<Mutex<Vec<Session>>>,
    index: usize,
    stop: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Shared {
    fn update(&self, change: impl FnOnce(&mut Session)) {
        let mut sessions = self.sessions.lock().unwrap();
        change(&mut sessions[self.index]);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------
// Connection
// ---------------------------------------------------------------------------

/// Between two looks at a connection that has nothing. Never a read with a
/// time limit: Windows loses what comes as the limit runs out.
const NAP: Duration = Duration::from_millis(2);

/// `WSAENOBUFS`.
const NO_BUFFER_SPACE: i32 = 10055;

enum Io {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Io {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.tcp().set_nonblocking(true)?;
        let read = match self {
            Self::Plain(tcp) => tcp.read(buf),
            Self::Tls(tls) => tls.read(buf),
        };
        self.tcp().set_nonblocking(false)?;
        if matches!(&read, Err(error) if error.kind() == ErrorKind::WouldBlock) {
            std::thread::sleep(NAP);
        }
        read
    }

    fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Self::Plain(tcp) => tcp.write_all(data),
            Self::Tls(tls) => {
                tls.write_all(data)?;
                tls.flush()
            }
        }
    }

    fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(tcp) => tcp,
            Self::Tls(tls) => &tls.sock,
        }
    }

    fn close_write(&mut self) {
        if let Self::Tls(tls) = self {
            tls.conn.send_close_notify();
            let _ = tls.flush();
        }
        let _ = self.tcp().shutdown(Shutdown::Write);
    }
}

#[derive(Debug)]
enum End {
    Eof,
    Stopped,
    Failed(String),
}

struct InStream {
    timestamp: u32,
    delta: u32,
    length: usize,
    type_id: u8,
    stream_id: u32,
    extended: bool,
    extended_value: u32,
    payload: Vec<u8>,
    first_format: u8,
    chunks: usize,
    repeated_extended: usize,
    in_progress: bool,
}

struct Conn<'a> {
    io: Io,
    buf: Vec<u8>,
    shared: &'a Shared,
    in_chunk_size: usize,
    out_chunk_size: usize,
    streams: HashMap<u32, InStream>,
}

impl Conn<'_> {
    fn fill(&mut self, n: usize) -> Result<(), End> {
        let mut scratch = [0_u8; 16 * 1024];
        while self.buf.len() < n {
            if self.shared.stopped() {
                return Err(End::Stopped);
            }
            match self.io.read(&mut scratch) {
                Ok(0) => return Err(End::Eof),
                Ok(read) => self.buf.extend_from_slice(&scratch[..read]),
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(End::Failed(error.to_string())),
            }
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<Vec<u8>, End> {
        self.fill(n)?;
        Ok(self.buf.drain(..n).collect())
    }

    fn send(&mut self, data: &[u8]) -> Result<(), End> {
        self.io
            .write_all(data)
            .map_err(|error| End::Failed(error.to_string()))
    }

    /// Send one message: a type 0 chunk, then type 3 chunks.
    fn send_message(
        &mut self,
        csid: u8,
        type_id: u8,
        stream_id: u32,
        payload: &[u8],
    ) -> Result<(), End> {
        assert!((2..64).contains(&csid));
        let mut out = vec![csid];
        out.extend_from_slice(&[0, 0, 0]);
        let length = u32::try_from(payload.len()).unwrap().to_be_bytes();
        out.extend_from_slice(&length[1..]);
        out.push(type_id);
        out.extend_from_slice(&stream_id.to_le_bytes());
        for (index, chunk) in payload.chunks(self.out_chunk_size).enumerate() {
            if index > 0 {
                out.push(0xC0 | csid);
            }
            out.extend_from_slice(chunk);
        }
        self.send(&out)
    }

    fn send_command(&mut self, csid: u8, stream_id: u32, values: &[Amf]) -> Result<(), End> {
        let mut payload = Vec::new();
        for value in values {
            encode(value, &mut payload);
        }
        self.send_message(csid, 20, stream_id, &payload)
    }

    /// `_error` answering the client's `FCPublish`, at level "error".
    fn send_fc_publish_error(&mut self, txn: Option<f64>) -> Result<(), End> {
        let txn = txn.expect("the client sent FCPublish");
        self.send_command(
            3,
            0,
            &[
                Amf::Str("_error".into()),
                Amf::Num(txn),
                Amf::Null,
                status("error", "NetConnection.Call.Failed", "FCPublish failed"),
            ],
        )
    }

    /// Read one complete message.
    fn read_message(&mut self) -> Result<Message, End> {
        loop {
            let b0 = self.take(1)?[0];
            let format = b0 >> 6;
            let csid = match b0 & 0x3F {
                0 => 64 + u32::from(self.take(1)?[0]),
                1 => {
                    let b = self.take(2)?;
                    64 + u32::from(b[0]) + 256 * u32::from(b[1])
                }
                low => u32::from(low),
            };
            let be24 = |b: &[u8]| u32::from_be_bytes([0, b[0], b[1], b[2]]);
            let be32 = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            let header_len = [11, 7, 3, 0][usize::from(format)];
            let header = self.take(header_len)?;
            let previous = self.streams.remove(&csid);
            let mut stream = match (format, previous) {
                (0, previous) => {
                    if previous.as_ref().is_some_and(|p| p.in_progress) {
                        return Err(End::Failed("type 0 chunk inside a message".into()));
                    }
                    let mut timestamp = be24(&header[0..3]);
                    let extended = timestamp == 0xFF_FFFF;
                    if extended {
                        timestamp = be32(&self.take(4)?);
                    }
                    InStream {
                        timestamp,
                        delta: 0,
                        length: be24(&header[3..6]) as usize,
                        type_id: header[6],
                        stream_id: u32::from_le_bytes([
                            header[7], header[8], header[9], header[10],
                        ]),
                        extended,
                        extended_value: timestamp,
                        payload: Vec::new(),
                        first_format: 0,
                        chunks: 0,
                        repeated_extended: 0,
                        in_progress: false,
                    }
                }
                (1 | 2, Some(mut p)) => {
                    let mut delta = be24(&header[0..3]);
                    p.extended = delta == 0xFF_FFFF;
                    if p.extended {
                        delta = be32(&self.take(4)?);
                    }
                    p.extended_value = delta;
                    p.delta = delta;
                    p.timestamp = p.timestamp.wrapping_add(delta);
                    if format == 1 {
                        p.length = be24(&header[3..6]) as usize;
                        p.type_id = header[6];
                    }
                    p.first_format = format;
                    p.payload.clear();
                    p.chunks = 0;
                    p.repeated_extended = 0;
                    p
                }
                (3, Some(mut p)) => {
                    if p.extended {
                        let value = be32(&self.take(4)?);
                        if p.in_progress {
                            if value == p.extended_value {
                                p.repeated_extended += 1;
                            } else {
                                self.shared.update(|s| s.extended_mismatches += 1);
                            }
                        }
                    }
                    if !p.in_progress {
                        p.timestamp = p.timestamp.wrapping_add(p.delta);
                        p.first_format = 3;
                        p.payload.clear();
                        p.chunks = 0;
                        p.repeated_extended = 0;
                    }
                    p
                }
                _ => {
                    return Err(End::Failed(format!(
                        "format {format} without a previous header"
                    )))
                }
            };
            let remaining = stream.length - stream.payload.len();
            let take = remaining.min(self.in_chunk_size);
            let data = self.take(take)?;
            stream.payload.extend_from_slice(&data);
            stream.chunks += 1;
            if stream.payload.len() == stream.length {
                stream.in_progress = false;
                let message = Message {
                    csid,
                    timestamp: stream.timestamp,
                    type_id: stream.type_id,
                    stream_id: stream.stream_id,
                    payload: std::mem::take(&mut stream.payload),
                    first_format: stream.first_format,
                    chunks: stream.chunks,
                    repeated_extended: stream.repeated_extended,
                };
                self.streams.insert(csid, stream);
                return Ok(message);
            }
            stream.in_progress = true;
            self.streams.insert(csid, stream);
        }
    }

    /// Half-close, then read until the client closes.
    fn close_politely(&mut self) {
        self.io.close_write();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut scratch = [0_u8; 16 * 1024];
        while Instant::now() < deadline && !self.shared.stopped() {
            match self.io.read(&mut scratch) {
                Ok(0) => {
                    self.shared.update(|s| s.client_closed = true);
                    return;
                }
                Ok(_) => {}
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
        }
    }
}

fn serve(tcp: TcpStream, tls: Option<Arc<ServerConfig>>, behavior: &Behavior, shared: &Shared) {
    tcp.set_nonblocking(true).unwrap();
    tcp.set_nodelay(true).unwrap();
    // The first byte, before TLS: 0x16 for a TLS handshake, 3 for RTMP.
    let mut first = [0_u8; 1];
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match tcp.peek(&mut first) {
            Ok(1) => {
                shared.update(|s| s.first_byte = Some(first[0]));
                break;
            }
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if shared.stopped() || Instant::now() > deadline {
                    return;
                }
                std::thread::sleep(NAP);
            }
            _ => return,
        }
    }
    tcp.set_nonblocking(false).unwrap();
    let io = match tls {
        None => Io::Plain(tcp),
        Some(config) => {
            let connection = ServerConnection::new(config).unwrap();
            Io::Tls(Box::new(StreamOwned::new(connection, tcp)))
        }
    };
    let mut conn = Conn {
        io,
        buf: Vec::new(),
        shared,
        in_chunk_size: 128,
        out_chunk_size: 128,
        streams: HashMap::new(),
    };
    match run(&mut conn, behavior) {
        Ok(()) | Err(End::Stopped) => {}
        Err(End::Eof) => shared.update(|s| s.client_closed = true),
        Err(End::Failed(reason)) => {
            let tls = matches!(conn.io, Io::Tls(ref tls) if tls.conn.is_handshaking());
            if tls {
                shared.update(|s| s.tls_error = Some(reason));
            }
        }
    }
}

fn run(conn: &mut Conn<'_>, behavior: &Behavior) -> Result<(), End> {
    // Handshake: C0+C1, then S0+S1+S2, then C2.
    let c0_c1 = conn.take(1 + HANDSHAKE_SIZE)?;
    let mut s1 = vec![0_u8; HANDSHAKE_SIZE];
    let mut state = 0x2545_F491_u32;
    for byte in &mut s1[8..] {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        *byte = state.to_le_bytes()[0];
    }
    let mut reply = vec![behavior.version];
    reply.extend_from_slice(&s1);
    reply.extend_from_slice(&c0_c1[1..]);
    conn.shared.update(|s| {
        s.c0 = Some(c0_c1[0]);
        s.c1 = c0_c1[1..].to_vec();
        s.s1.clone_from(&s1);
    });
    conn.send(&reply)?;
    if behavior.version != 3 {
        conn.close_politely();
        return Ok(());
    }
    let c2 = conn.take(HANDSHAKE_SIZE)?;
    conn.shared.update(|s| s.c2 = c2);

    let mut media = 0_usize;
    let mut publishing = false;
    // Transaction id of the client's `FCPublish`, for a late `_error`.
    let mut fc_publish_txn = None;
    let mut stalled = false;
    loop {
        if publishing && behavior.stall_after_publish && !stalled {
            while !conn.shared.release.load(Ordering::SeqCst) && !conn.shared.stopped() {
                std::thread::sleep(Duration::from_millis(10));
            }
            if !behavior.resume_after_stall {
                conn.close_politely();
                return Ok(());
            }
            stalled = true;
        }
        let message = conn.read_message()?;
        if behavior.discard_media && matches!(message.type_id, 8 | 9) {
            conn.shared.update(|s| s.discarded.count(&message));
        } else {
            conn.shared.update(|s| s.messages.push(message.clone()));
        }
        if behavior.silent_after_handshake {
            continue;
        }
        match message.type_id {
            1 => {
                let size =
                    u32::from_be_bytes(message.payload[..4].try_into().unwrap()) & 0x7FFF_FFFF;
                conn.in_chunk_size = size as usize;
                conn.shared.update(|s| s.client_chunk_size = Some(size));
            }
            8 | 9 => {
                media += 1;
                if behavior.close_after_media == Some(media) {
                    conn.close_politely();
                    return Ok(());
                }
            }
            20 => {
                let values = message.amf();
                let name = values
                    .first()
                    .and_then(Amf::str)
                    .unwrap_or_default()
                    .to_owned();
                let txn = values.get(1).and_then(Amf::num).unwrap_or_default();
                match name.as_str() {
                    "connect" => {
                        if behavior.reject_connect {
                            conn.send_command(
                                3,
                                0,
                                &[
                                    Amf::Str("_error".into()),
                                    Amf::Num(txn),
                                    Amf::Null,
                                    status("error", "NetConnection.Connect.Rejected", "rejected"),
                                ],
                            )?;
                            conn.close_politely();
                            return Ok(());
                        }
                        conn.send_message(2, 5, 0, &behavior.window_ack_size.to_be_bytes())?;
                        let mut bandwidth = behavior.peer_bandwidth.to_be_bytes().to_vec();
                        bandwidth.push(2);
                        conn.send_message(2, 6, 0, &bandwidth)?;
                        if let Some(size) = behavior.server_chunk_size {
                            conn.send_message(2, 1, 0, &size.to_be_bytes())?;
                            conn.out_chunk_size = size as usize;
                        }
                        conn.send_command(
                            3,
                            0,
                            &[
                                Amf::Str("_result".into()),
                                Amf::Num(txn),
                                Amf::Obj(vec![
                                    ("fmsVer".into(), Amf::Str("FMS/3,0,1,123".into())),
                                    ("capabilities".into(), Amf::Num(31.0)),
                                ]),
                                Amf::Obj(vec![
                                    ("level".into(), Amf::Str("status".into())),
                                    (
                                        "code".into(),
                                        Amf::Str("NetConnection.Connect.Success".into()),
                                    ),
                                    (
                                        "description".into(),
                                        Amf::Str("Connection succeeded.".into()),
                                    ),
                                    ("objectEncoding".into(), Amf::Num(0.0)),
                                ]),
                            ],
                        )?;
                        conn.send_command(
                            3,
                            0,
                            &[Amf::Str("onBWDone".into()), Amf::Num(0.0), Amf::Null],
                        )?;
                    }
                    "releaseStream" => {
                        let reply = if behavior.error_on_release_stream {
                            vec![
                                Amf::Str("_error".into()),
                                Amf::Num(txn),
                                Amf::Null,
                                status("error", "NetConnection.Call.Failed", "unknown stream"),
                            ]
                        } else {
                            vec![
                                Amf::Str("_result".into()),
                                Amf::Num(txn),
                                Amf::Null,
                                Amf::Undefined,
                            ]
                        };
                        conn.send_command(3, 0, &reply)?;
                    }
                    "FCPublish" => {
                        fc_publish_txn = Some(txn);
                        if behavior.late_fc_publish_error {
                            continue;
                        }
                        let stream = values.get(3).and_then(Amf::str).unwrap_or_default();
                        let description = if behavior.echo_name {
                            stream
                        } else {
                            "FCPublish"
                        };
                        conn.send_command(
                            3,
                            0,
                            &[
                                Amf::Str("onFCPublish".into()),
                                Amf::Num(0.0),
                                Amf::Null,
                                status("status", "NetStream.Publish.Start", description),
                            ],
                        )?;
                    }
                    "createStream" => {
                        conn.send_command(
                            3,
                            0,
                            &[
                                Amf::Str("_result".into()),
                                Amf::Num(txn),
                                Amf::Null,
                                Amf::Num(f64::from(behavior.stream_id)),
                            ],
                        )?;
                        if behavior.late_fc_publish_error {
                            conn.send_fc_publish_error(fc_publish_txn)?;
                        }
                    }
                    "publish" => {
                        conn.shared.update(|s| s.publish_seen = true);
                        let stream = values.get(3).and_then(Amf::str).unwrap_or_default();
                        let mut description = if behavior.echo_name {
                            format!("{stream} is now published.")
                        } else {
                            "Publishing.".to_owned()
                        };
                        description.push_str(&"-".repeat(behavior.status_padding));
                        let stream_id = message.stream_id;
                        if behavior.reject_publish {
                            conn.send_command(
                                5,
                                stream_id,
                                &[
                                    Amf::Str("onStatus".into()),
                                    Amf::Num(0.0),
                                    Amf::Null,
                                    status("error", "NetStream.Publish.BadName", &description),
                                ],
                            )?;
                            conn.close_politely();
                            return Ok(());
                        }
                        let mut begin = vec![0, 0];
                        begin.extend_from_slice(&stream_id.to_be_bytes());
                        conn.send_message(2, 4, 0, &begin)?;
                        conn.send_command(
                            5,
                            stream_id,
                            &[
                                Amf::Str("onStatus".into()),
                                Amf::Num(0.0),
                                Amf::Null,
                                status("status", "NetStream.Publish.Start", &description),
                            ],
                        )?;
                        if behavior.ping_after_publish {
                            conn.send_message(2, 4, 0, &[0, 6, 1, 2, 3, 4])?;
                        }
                        if behavior.fc_publish_error_when_live {
                            conn.send_fc_publish_error(fc_publish_txn)?;
                        }
                        publishing = true;
                    }
                    "FCUnpublish" => {
                        conn.send_command(
                            3,
                            0,
                            &[
                                Amf::Str("onFCUnpublish".into()),
                                Amf::Num(0.0),
                                Amf::Null,
                                status("status", "NetStream.Unpublish.Success", "stopped"),
                            ],
                        )?;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn status(level: &str, code: &str, description: &str) -> Amf {
    Amf::Obj(vec![
        ("level".into(), Amf::Str(level.into())),
        ("code".into(), Amf::Str(code.into())),
        ("description".into(), Amf::Str(description.into())),
    ])
}

// ---------------------------------------------------------------------------
// AMF0
// ---------------------------------------------------------------------------

/// An AMF0 value.
#[derive(Debug, Clone, PartialEq)]
pub enum Amf {
    Num(f64),
    Bool(bool),
    Str(String),
    Obj(Vec<(String, Amf)>),
    Null,
    Undefined,
    Ecma(Vec<(String, Amf)>),
    Array(Vec<Amf>),
}

impl Amf {
    pub fn str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn num(&self) -> Option<f64> {
        match self {
            Self::Num(value) => Some(*value),
            _ => None,
        }
    }

    /// A property of an object or ECMA array.
    pub fn get(&self, key: &str) -> Option<&Amf> {
        match self {
            Self::Obj(properties) | Self::Ecma(properties) => properties
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Property names, in order.
    pub fn keys(&self) -> Vec<&str> {
        match self {
            Self::Obj(properties) | Self::Ecma(properties) => {
                properties.iter().map(|(name, _)| name.as_str()).collect()
            }
            _ => Vec::new(),
        }
    }
}

fn encode_name(name: &str, out: &mut Vec<u8>) {
    out.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
    out.extend_from_slice(name.as_bytes());
}

fn encode(value: &Amf, out: &mut Vec<u8>) {
    match value {
        Amf::Num(number) => {
            out.push(0);
            out.extend_from_slice(&number.to_be_bytes());
        }
        Amf::Bool(flag) => out.extend_from_slice(&[1, u8::from(*flag)]),
        Amf::Str(text) => {
            out.push(2);
            encode_name(text, out);
        }
        Amf::Obj(properties) => {
            out.push(3);
            for (name, value) in properties {
                encode_name(name, out);
                encode(value, out);
            }
            out.extend_from_slice(&[0, 0, 9]);
        }
        Amf::Null => out.push(5),
        Amf::Undefined => out.push(6),
        Amf::Ecma(properties) => {
            out.push(8);
            out.extend_from_slice(&u32::try_from(properties.len()).unwrap().to_be_bytes());
            for (name, value) in properties {
                encode_name(name, out);
                encode(value, out);
            }
            out.extend_from_slice(&[0, 0, 9]);
        }
        Amf::Array(items) => {
            out.push(0x0A);
            out.extend_from_slice(&u32::try_from(items.len()).unwrap().to_be_bytes());
            for item in items {
                encode(item, out);
            }
        }
    }
}

/// Decode every value of `data`; panics on malformed data, which in a
/// test means the client wrote it wrong.
pub fn decode_all(data: &[u8]) -> Vec<Amf> {
    let mut at = 0;
    let mut values = Vec::new();
    while at < data.len() {
        values.push(decode(data, &mut at));
    }
    values
}

fn take<'a>(data: &'a [u8], at: &mut usize, n: usize) -> &'a [u8] {
    let slice = &data[*at..*at + n];
    *at += n;
    slice
}

fn decode_name(data: &[u8], at: &mut usize) -> String {
    let len = u16::from_be_bytes(take(data, at, 2).try_into().unwrap());
    String::from_utf8(take(data, at, usize::from(len)).to_vec()).unwrap()
}

fn decode_properties(data: &[u8], at: &mut usize) -> Vec<(String, Amf)> {
    let mut properties = Vec::new();
    loop {
        if data[*at..].starts_with(&[0, 0, 9]) {
            *at += 3;
            return properties;
        }
        let name = decode_name(data, at);
        let value = decode(data, at);
        properties.push((name, value));
    }
}

fn decode(data: &[u8], at: &mut usize) -> Amf {
    let marker = take(data, at, 1)[0];
    match marker {
        0 => Amf::Num(f64::from_be_bytes(take(data, at, 8).try_into().unwrap())),
        1 => Amf::Bool(take(data, at, 1)[0] != 0),
        2 => Amf::Str(decode_name(data, at)),
        3 => Amf::Obj(decode_properties(data, at)),
        5 => Amf::Null,
        6 => Amf::Undefined,
        8 => {
            take(data, at, 4);
            Amf::Ecma(decode_properties(data, at))
        }
        0x0A => {
            let count = u32::from_be_bytes(take(data, at, 4).try_into().unwrap());
            Amf::Array((0..count).map(|_| decode(data, at)).collect())
        }
        0x0C => {
            let len = u32::from_be_bytes(take(data, at, 4).try_into().unwrap()) as usize;
            Amf::Str(String::from_utf8(take(data, at, len).to_vec()).unwrap())
        }
        other => panic!("unexpected AMF0 marker {other:#04x}"),
    }
}
