//! The stream key and the server URL path never reach a log, an error or
//! `Debug` output, even when the server echoes the stream name in its
//! status descriptions (the fake server does, as real ones do).
//!
//! This test binary installs a global `tracing` subscriber at TRACE level
//! that records everything, so every event of every thread is checked.

mod support;

use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{AbortSignal, PublishTransport, StreamFailure};
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{
    Endpoint, RtmpTransport, SrtConfig, SrtTransport, TlsTrust, WhipConfig, WhipTransport,
};
use tracing_subscriber::fmt::MakeWriter;

use support::certs::TestCa;
use support::fake_rtmp::{Behavior, FakeRtmp};
use support::{annex_b_frame, closed_port, config, h264_layout, target, video, KEY};

/// A path segment that must stay private too: some services put a token
/// in the application path.
const PRIVATE_PATH: &str = "private-app-path";
/// The passphrase of an SRT server.
const PASSPHRASE: &str = "a-private-passphrase";

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Captured;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn logs() -> &'static Captured {
    static LOGS: OnceLock<Captured> = OnceLock::new();
    LOGS.get_or_init(|| {
        let captured = Captured::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(captured.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber).unwrap();
        captured
    })
}

fn captured_text() -> String {
    String::from_utf8_lossy(&logs().0.lock().unwrap()).into_owned()
}

fn assert_private(text: &str, what: &str) {
    assert!(!text.contains(KEY), "{what} shows the stream key: {text}");
    assert!(
        !text.contains(PRIVATE_PATH),
        "{what} shows the URL path: {text}"
    );
}

/// A full RTMP session to a private path; returns the server port.
fn plain_session(transport: &RtmpTransport, path: &str) -> u16 {
    let server = FakeRtmp::start(vec![Behavior {
        ping_after_publish: true,
        ..Behavior::default()
    }]);
    let url = server.url("rtmp", "127.0.0.1", path);
    let mut connection = transport
        .connect(
            &target(Protocol::Rtmp, &url, Some(KEY)),
            &h264_layout(true),
            &AbortSignal::new(),
        )
        .unwrap();
    let debug = format!("{connection:?}");
    assert_private(&debug, "the connection's Debug");
    assert!(debug.contains(&format!("rtmp://127.0.0.1:{}", server.port())));
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    connection.service().unwrap();
    connection.finish().unwrap();
    server.wait_until(Duration::from_secs(10), |s| s[0].ended);
    server.port()
}

/// A full RTMPS session to a Twitch-style "/app/" path; returns the
/// server port.
fn tls_session() -> u16 {
    let ca = TestCa::new("Open Record Test CA");
    let server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        ca.server(&["127.0.0.1"]).server_config(),
    );
    let transport = RtmpTransport::new(config(TlsTrust::Roots(ca.roots())));
    let url = server.url("rtmps", "127.0.0.1", "app/");
    let mut connection = transport
        .connect(
            &target(Protocol::Rtmps, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    let debug = format!("{connection:?} {transport:?}");
    assert_private(&debug, "the RTMPS connection's Debug");
    assert!(!debug.contains("/app"), "{debug}");
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    connection.finish().unwrap();
    server.wait_until(Duration::from_secs(10), |s| s[0].ended);
    server.port()
}

/// A rejected publish (the status description repeats the key), a
/// refused connection and an invalid URL, all carrying the key.
fn failures(transport: &RtmpTransport, path: &str) {
    let rejecting = FakeRtmp::start(vec![Behavior {
        reject_publish: true,
        ..Behavior::default()
    }]);
    let url = rejecting.url("rtmp", "127.0.0.1", path);
    let connect = |url: &str| {
        transport
            .connect(
                &target(Protocol::Rtmp, url, Some(KEY)),
                &h264_layout(false),
                &AbortSignal::new(),
            )
            .unwrap_err()
    };
    let error = connect(&url);
    assert_eq!(error.failure, StreamFailure::Rejected);
    assert_private(&format!("{error} {error:?}"), "a rejection");

    let (_closed, closed_port) = closed_port();
    let error = connect(&format!("rtmp://127.0.0.1:{closed_port}/{path}"));
    assert_eq!(error.failure, StreamFailure::ConnectionRefused);
    assert_private(&format!("{error} {error:?}"), "a refused connection");
    let error = connect(&format!(
        "rtmp://127.0.0.1:{closed_port}/{PRIVATE_PATH}//x/"
    ));
    assert_eq!(error.failure, StreamFailure::InvalidServerUrl);
    assert_private(&format!("{error} {error:?}"), "an invalid URL");
}

/// SRT and WHIP calls that nobody answers, with a key, a passphrase and a
/// private path: what they log, print and return says the server only.
fn other_protocols() {
    let (_closed, port) = closed_port();
    let whip = WhipTransport::new(WhipConfig::default());
    let url = format!("http://127.0.0.1:{port}/{PRIVATE_PATH}");
    let mut target_ = target(Protocol::Whip, &url, Some(KEY));
    let layout = h264_layout(false);
    let error = whip
        .connect(&target_, &layout, &AbortSignal::new())
        .unwrap_err();
    assert_private(&format!("{error} {error:?} {whip:?}"), "a WHIP refusal");

    // A socket nobody reads, so that the call goes out and waits.
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let srt = SrtTransport::new(SrtConfig {
        connect_timeout: Duration::from_millis(300),
        ..SrtConfig::default()
    });
    target_ = target(Protocol::Srt, &format!("srt://127.0.0.1:{port}"), Some(KEY));
    target_.srt_passphrase = Some(Secret::new(PASSPHRASE));
    let error = srt
        .connect(&target_, &layout, &AbortSignal::new())
        .unwrap_err();
    let shown = format!("{error} {error:?} {srt:?} {target_:?}");
    assert_private(&shown, "an SRT call without an answer");
    assert!(!shown.contains(PASSPHRASE), "{shown}");
}

#[test]
fn the_calls_over_srt_and_whip_log_no_key_passphrase_or_path() {
    let _ = logs();
    other_protocols();
    // The protocol crates' own events, which the app turns off, are not
    // looked at.
    let text: String = captured_text()
        .lines()
        .filter(|line| line.contains("openrecord_streaming"))
        .fold(String::new(), |all, line| all + line + "\n");
    assert!(text.contains("whip connecting"), "no WHIP event: {text}");
    assert!(text.contains("srt connecting"), "no SRT event: {text}");
    assert_private(&text, "the logs");
    assert!(!text.contains(PASSPHRASE), "{text}");
}

#[test]
fn nothing_shows_the_key_or_the_path() {
    let _ = logs();
    let transport = RtmpTransport::new(config(TlsTrust::Platform));
    let path = format!("{PRIVATE_PATH}/");

    let plain_port = plain_session(&transport, &path);
    let tls_port = tls_session();
    failures(&transport, &path);

    // Endpoint and transport Debug output.
    let endpoint = Endpoint::parse(
        Protocol::Rtmps,
        &format!("rtmps://ingest.example.net/{PRIVATE_PATH}"),
        Some(&Secret::new(KEY)),
    )
    .unwrap();
    assert_private(
        &format!("{endpoint:?} {}", endpoint.origin()),
        "the endpoint",
    );
    assert_private(&format!("{transport:?}"), "the transport");

    // The logs say where the client connected, and nothing more.
    let text = captured_text();
    assert!(
        text.contains("rtmp publishing")
            && text.contains(&format!("rtmp://127.0.0.1:{plain_port}")),
        "the marker event is missing: {text}"
    );
    assert!(
        text.contains(&format!("rtmps://127.0.0.1:{tls_port}")),
        "the RTMPS session is missing from the logs: {text}"
    );
    assert_private(&text, "the logs");
    assert!(!text.contains("/app"), "the logs show the URL path: {text}");
}
