//! A WHIP endpoint and its media server on loopback, made of the
//! answering half of the `str0m` crate (ADR-0312).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use str0m::change::SdpOffer;
use str0m::format::Codec;
use str0m::media::KeyframeRequestKind;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};

/// How the endpoint treats an offer.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)] // each is a fault of its own
pub struct Behavior {
    /// Answer with this status and nothing else.
    pub status: Option<u16>,
    /// Send the client to `/moved` first.
    pub redirect: bool,
    /// Know no codec but Opus.
    pub audio_only: bool,
    /// Never bring the media server up.
    pub mute: bool,
    /// Ask for a keyframe with each of these pictures, by number.
    pub ask_keyframe_at: Vec<usize>,
    /// Hang up after this many pictures.
    pub close_after: Option<usize>,
    /// Send a datagram no network packet holds after this many pictures.
    pub huge_datagram_after: Option<usize>,
    /// Name another certificate in the answer than the one used.
    pub wrong_fingerprint: bool,
}

/// One HTTP request.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub head: String,
    pub body: String,
}

/// One picture or audio frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub codec: Codec,
    /// Media time, in ticks of the codec's clock.
    pub time: u64,
    pub data: Vec<u8>,
}

/// What the media server got from one client.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub frames: Vec<Frame>,
    /// Whether the client said goodbye.
    pub closed: bool,
}

#[derive(Default)]
struct Shared {
    requests: Mutex<Vec<Request>>,
    sessions: Mutex<Vec<Session>>,
    stop: AtomicBool,
}

/// The endpoint: one thread for HTTP, one per media session.
pub struct WhipServer {
    port: u16,
    tls: bool,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl WhipServer {
    /// Answer offers in order, each with the next of `behaviors`; the
    /// last one answers every offer after it. Over HTTPS with `tls`.
    pub fn start(behaviors: Vec<Behavior>, tls: Option<Arc<ServerConfig>>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared::default());
        let secure = tls.is_some();
        let thread = std::thread::spawn({
            let shared = Arc::clone(&shared);
            move || listen(&listener, &behaviors, tls.as_ref(), &shared)
        });
        Self {
            port,
            tls: secure,
            shared,
            thread: Some(thread),
        }
    }

    pub fn url(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        format!("{scheme}://127.0.0.1:{}/whip/room", self.port)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.shared.requests.lock().unwrap().clone()
    }

    pub fn sessions(&self) -> Vec<Session> {
        self.shared.sessions.lock().unwrap().clone()
    }

    /// The sessions once `done` accepts them; panics after `timeout`.
    pub fn wait_until(&self, timeout: Duration, done: impl Fn(&[Session]) -> bool) -> Vec<Session> {
        let deadline = Instant::now() + timeout;
        loop {
            let sessions = self.sessions();
            if done(&sessions) {
                return sessions;
            }
            let sizes: Vec<_> = sessions
                .iter()
                .map(|s| (s.frames.len(), s.closed))
                .collect();
            assert!(Instant::now() < deadline, "sessions so far: {sizes:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for WhipServer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    listener: &TcpListener,
    behaviors: &[Behavior],
    tls: Option<&Arc<ServerConfig>>,
    shared: &Arc<Shared>,
) {
    let mut offers = 0;
    let mut media = Vec::new();
    while !shared.stop.load(Ordering::SeqCst) {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut stream = Stream::new(stream, tls);
        let Some(request) = stream.request() else {
            continue;
        };
        shared.requests.lock().unwrap().push(request.clone());
        if request.method == "DELETE" {
            stream.answer("200 OK", "", "");
            continue;
        }
        let behavior = behaviors[offers.min(behaviors.len() - 1)].clone();
        if behavior.redirect && request.path != "/moved" {
            stream.answer("307 Temporary Redirect", "Location: /moved\r\n", "");
            continue;
        }
        offers += 1;
        if let Some(status) = behavior.status {
            stream.answer(&format!("{status} No"), "", "");
            continue;
        }
        let (rtc, socket, mut answer) = accept(&request.body, behavior.audio_only);
        if behavior.wrong_fingerprint {
            let at = answer.find("a=fingerprint:sha-256 ").unwrap() + 22;
            let other = if answer[at..].starts_with("00") {
                "11"
            } else {
                "00"
            };
            answer.replace_range(at..at + 2, other);
        }
        stream.answer(
            "201 Created",
            "Content-Type: application/sdp\r\nLocation: session/1\r\n",
            &answer,
        );
        if !behavior.mute {
            shared.sessions.lock().unwrap().push(Session::default());
            let index = shared.sessions.lock().unwrap().len() - 1;
            let shared = Arc::clone(shared);
            media.push(std::thread::spawn(move || {
                receive(rtc, &socket, &behavior, index, &shared);
            }));
        }
    }
    for thread in media {
        let _ = thread.join();
    }
}

/// A client's connection, plain or over TLS.
enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Stream {
    fn new(stream: TcpStream, tls: Option<&Arc<ServerConfig>>) -> Self {
        match tls {
            None => Self::Plain(stream),
            Some(config) => {
                let connection = ServerConnection::new(Arc::clone(config)).unwrap();
                Self::Tls(Box::new(StreamOwned::new(connection, stream)))
            }
        }
    }

    fn read(&mut self, buffer: &mut [u8]) -> usize {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Tls(stream) => stream.read(buffer),
        }
        .unwrap_or(0)
    }

    /// `None` when the client left, as one that does not trust the
    /// certificate does.
    fn request(&mut self) -> Option<Request> {
        let mut data = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let text = String::from_utf8_lossy(&data).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .map_or(0, |length| length.parse().unwrap());
                if body.len() >= length {
                    let mut words = head.split(' ');
                    return Some(Request {
                        method: words.next()?.to_owned(),
                        path: words.next()?.to_owned(),
                        head: head.to_owned(),
                        body: body.to_owned(),
                    });
                }
            }
            match self.read(&mut buffer) {
                0 => return None,
                read => data.extend_from_slice(&buffer[..read]),
            }
        }
    }

    fn answer(&mut self, status: &str, headers: &str, body: &str) {
        let answer = format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        match self {
            Self::Plain(stream) => {
                let _ = stream.write_all(answer.as_bytes());
            }
            Self::Tls(stream) => {
                let _ = stream.write_all(answer.as_bytes());
                stream.conn.send_close_notify();
                let _ = stream.flush();
            }
        }
    }
}

fn accept(offer: &str, audio_only: bool) -> (Rtc, UdpSocket, String) {
    let mut rtc = Rtc::builder()
        .clear_codecs()
        .enable_opus(true, false)
        .enable_h264(!audio_only)
        .build(Instant::now());
    let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    // Never a read with a time limit: Windows loses the datagram that comes
    // as the limit runs out.
    socket.set_nonblocking(true).unwrap();
    rtc.add_local_candidate(Candidate::host(socket.local_addr().unwrap(), "udp").unwrap());
    let offer = SdpOffer::from_sdp_string(offer).expect("a readable offer");
    let answer = rtc.sdp_api().accept_offer(offer).expect("an answer");
    (rtc, socket, answer.to_sdp_string())
}

fn receive(mut rtc: Rtc, socket: &UdpSocket, behavior: &Behavior, index: usize, shared: &Shared) {
    let local: SocketAddr = socket.local_addr().unwrap();
    let mut buffer = [0; 2048];
    let mut pictures = 0;
    let mut client = None;
    while !shared.stop.load(Ordering::SeqCst) && rtc.is_alive() {
        loop {
            match rtc.poll_output().unwrap() {
                Output::Timeout(_) => break,
                Output::Transmit(transmit) => {
                    let _ = socket.send_to(&transmit.contents, transmit.destination);
                }
                Output::Event(Event::MediaData(media)) => {
                    let codec = media.params.spec().codec;
                    shared.sessions.lock().unwrap()[index].frames.push(Frame {
                        codec,
                        time: media.time.numer(),
                        data: media.data.to_vec(),
                    });
                    if codec == Codec::H264 {
                        pictures += 1;
                        if behavior.ask_keyframe_at.contains(&pictures) {
                            let mut writer = rtc.writer(media.mid).unwrap();
                            writer
                                .request_keyframe(None, KeyframeRequestKind::Pli)
                                .unwrap();
                        }
                        if behavior.huge_datagram_after == Some(pictures) {
                            let client = client.expect("a client that sent");
                            // Several times what a packet holds; macOS sends
                            // nothing over 9216 bytes in one datagram.
                            socket.send_to(&vec![0xFF; 9_000], client).unwrap();
                        }
                        if behavior.close_after == Some(pictures) {
                            rtc.close().unwrap();
                        }
                    }
                }
                Output::Event(_) => {}
            }
        }
        if let Ok((len, from)) = socket.recv_from(&mut buffer) {
            client = Some(from);
            if let Ok(receive) = Receive::new(Protocol::Udp, from, local, &buffer[..len]) {
                rtc.handle_input(Input::Receive(Instant::now(), receive))
                    .unwrap();
                continue;
            }
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
        rtc.handle_input(Input::Timeout(Instant::now())).unwrap();
    }
    if !rtc.is_alive() {
        shared.sessions.lock().unwrap()[index].closed = true;
    }
}
