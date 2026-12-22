//! A hostile RTMP server over loopback (`docs/security/fuzzing.md`): the
//! handshake bytes and the whole setup read end to end by the real
//! client, through `RtmpTransport::connect`.
//!
//! The seed is what a server answers a publishing client: S0, S1 and S2,
//! then Window Acknowledgement Size, Set Peer Bandwidth, the `connect`
//! and `createStream` results and `NetStream.Publish.Start`, written by
//! hand with chunks of 128 bytes. The cases are that answer cut at many
//! lengths (inside S0, S1, S2 and every message) and mutated: a wrong
//! version, a changed S1 echoed back, garbage after S2 that runs into the
//! chunk reader. For each case the server reads C0 and C1, sends the
//! case's bytes, closes its side and reads until the client leaves. The
//! client must connect or refuse without a panic or a hang, and its error
//! must never hold the stream key.

mod support;

#[path = "../../../tests/fuzz/harness.rs"]
mod harness;

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use openrecord_application::ports::streaming::{AbortSignal, PublishTransport};
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};
use support::{config, h264_layout, target, KEY};

/// Cases unless `OPENRECORD_FUZZ_ITERATIONS` says otherwise: each one is
/// a connection.
const ITERATIONS: usize = 300;

/// Size of S1 and S2.
const HANDSHAKE_SIZE: usize = 1536;

/// The chunk size of a session before any Set Chunk Size.
const CHUNK: usize = 128;

/// How long the server waits for the client's bytes before it gives up
/// on a case.
const SERVER_WAIT: Duration = Duration::from_secs(20);

// ---------------------------------------------------------------- AMF0

fn string(out: &mut Vec<u8>, value: &str) {
    out.push(0x02);
    out.extend_from_slice(&u16::try_from(value.len()).unwrap().to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn number(out: &mut Vec<u8>, value: f64) {
    out.push(0x00);
    out.extend_from_slice(&value.to_be_bytes());
}

fn null(out: &mut Vec<u8>) {
    out.push(0x05);
}

fn object(out: &mut Vec<u8>, properties: &[(&str, &str)]) {
    out.push(0x03);
    for (name, value) in properties {
        out.extend_from_slice(&u16::try_from(name.len()).unwrap().to_be_bytes());
        out.extend_from_slice(name.as_bytes());
        string(out, value);
    }
    out.extend_from_slice(&[0, 0, 0x09]);
}

// ---------------------------------------------------------------- chunks

/// One message in chunks of [`CHUNK`] bytes: a type 0 header, then type 3
/// headers.
fn chunked(out: &mut Vec<u8>, csid: u8, type_id: u8, stream_id: u32, payload: &[u8]) {
    out.push(csid);
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes()[1..]);
    out.push(type_id);
    out.extend_from_slice(&stream_id.to_le_bytes());
    for (index, piece) in payload.chunks(CHUNK).enumerate() {
        if index > 0 {
            out.push(0xC0 | csid);
        }
        out.extend_from_slice(piece);
    }
}

/// What a server answers a publishing client, from S0 to
/// `NetStream.Publish.Start`.
fn server_answer() -> Vec<u8> {
    let mut out = vec![3];
    let s1: Vec<u8> = (0..HANDSHAKE_SIZE)
        .map(|index| u8::try_from(index % 251).unwrap())
        .collect();
    out.extend_from_slice(&s1);
    // S2 echoes C1; the client does not check it.
    out.extend(std::iter::repeat_n(0x5A, HANDSHAKE_SIZE));

    chunked(&mut out, 2, 5, 0, &2_500_000_u32.to_be_bytes());
    chunked(&mut out, 2, 6, 0, &[0x00, 0x26, 0x25, 0xA0, 2]);

    let mut connected = Vec::new();
    string(&mut connected, "_result");
    number(&mut connected, 1.0);
    object(&mut connected, &[("fmsVer", "FMS/3,0,1,123")]);
    object(
        &mut connected,
        &[
            ("level", "status"),
            ("code", "NetConnection.Connect.Success"),
            ("description", "Connection succeeded."),
        ],
    );
    chunked(&mut out, 3, 20, 0, &connected);

    let mut created = Vec::new();
    string(&mut created, "_result");
    number(&mut created, 4.0);
    null(&mut created);
    number(&mut created, 1.0);
    chunked(&mut out, 3, 20, 0, &created);

    let mut started = Vec::new();
    string(&mut started, "onStatus");
    number(&mut started, 0.0);
    null(&mut started);
    object(
        &mut started,
        &[
            ("level", "status"),
            ("code", "NetStream.Publish.Start"),
            ("description", "Publishing live."),
        ],
    );
    chunked(&mut out, 5, 20, 1, &started);
    out
}

// ---------------------------------------------------------------- server

/// One case at a time: read C0 and C1, send the case, close the sending
/// side, read until the client leaves.
fn serve(listener: &TcpListener, answer: &[u8]) {
    let Ok((mut socket, _)) = listener.accept() else {
        return;
    };
    let _ = socket.set_read_timeout(Some(SERVER_WAIT));
    let mut c0_c1 = [0_u8; 1 + HANDSHAKE_SIZE];
    if socket.read_exact(&mut c0_c1).is_err() {
        return;
    }
    let _ = socket.write_all(answer);
    let _ = socket.shutdown(Shutdown::Write);
    drain(&mut socket);
}

fn drain(socket: &mut TcpStream) {
    let mut scratch = [0_u8; 4096];
    while matches!(socket.read(&mut scratch), Ok(read) if read > 0) {}
}

/// A server on its own thread that serves each answer it is sent, and
/// says when it is done with it.
struct HostileServer {
    port: u16,
    cases: mpsc::Sender<Vec<u8>>,
    done: mpsc::Receiver<()>,
}

impl HostileServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (cases, receive_case) = mpsc::channel::<Vec<u8>>();
        let (send_done, done) = mpsc::channel();
        thread::Builder::new()
            .name("hostile rtmp server".into())
            .spawn(move || {
                for answer in receive_case {
                    serve(&listener, &answer);
                    if send_done.send(()).is_err() {
                        return;
                    }
                }
            })
            .unwrap();
        Self { port, cases, done }
    }

    fn url(&self) -> String {
        format!("rtmp://127.0.0.1:{}/live", self.port)
    }
}

/// Connect once to `url`; the error, if any, must not hold the key.
fn connect(transport: &RtmpTransport, url: &str) -> bool {
    let result = transport.connect(
        &target(Protocol::Rtmp, url, Some(KEY)),
        &h264_layout(true),
        &AbortSignal::new(),
    );
    match result {
        Ok(connection) => {
            let _ = connection.finish();
            true
        }
        Err(error) => {
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains(KEY), "an error holds the stream key");
            false
        }
    }
}

fn transport(setup: Duration) -> RtmpTransport {
    RtmpTransport::new(RtmpConfig {
        setup_timeout: setup,
        close_timeout: Duration::from_millis(500),
        ..config(TlsTrust::Platform)
    })
}

#[test]
fn the_seed_answer_lets_the_client_publish() {
    let server = HostileServer::start();
    server.cases.send(server_answer()).unwrap();
    assert!(connect(&transport(Duration::from_secs(10)), &server.url()));
    server.done.recv().unwrap();
}

#[test]
fn a_wrong_version_is_refused() {
    let server = HostileServer::start();
    let mut answer = server_answer();
    answer[0] = 6;
    server.cases.send(answer).unwrap();
    assert!(!connect(&transport(Duration::from_secs(10)), &server.url()));
    server.done.recv().unwrap();
}

#[test]
fn fuzz_rtmp_sessions() {
    let server = HostileServer::start();
    let url = server.url();
    let HostileServer { cases, done, .. } = server;
    // The setup limit only matters if a case leaves the socket open,
    // which the server never does: every case ends at the server's close.
    let transport = transport(Duration::from_secs(10));
    harness::check_with(
        "rtmp session",
        vec![server_answer()],
        160,
        ITERATIONS,
        harness::mutate,
        move |input| {
            cases.send(input.to_vec()).unwrap();
            connect(&transport, &url);
            done.recv().unwrap();
        },
    );
}

/// A server that completes nothing: the client gives up at its setup
/// limit with an error, whatever it was waiting for.
#[test]
fn a_server_that_never_answers_ends_in_an_error() {
    for answer in [
        Vec::new(),
        vec![3],
        server_answer()[..=HANDSHAKE_SIZE].to_vec(),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "rtmp://127.0.0.1:{}/live",
            listener.local_addr().unwrap().port()
        );
        let server = thread::spawn(move || {
            let Ok((mut socket, _)) = listener.accept() else {
                return;
            };
            let _ = socket.write_all(&answer);
            // Keep the socket open and silent until the client leaves.
            let _ = socket.set_read_timeout(Some(SERVER_WAIT));
            drain(&mut socket);
        });
        assert!(!connect(&transport(Duration::from_millis(300)), &url));
        server.join().unwrap();
    }
}
