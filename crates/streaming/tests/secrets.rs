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

use openrecord_application::ports::streaming::{AbortSignal, PublishTransport, StreamFailure};
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{Endpoint, RtmpTransport, TlsTrust};
use tracing_subscriber::fmt::MakeWriter;

use support::certs::TestCa;
use support::fake_rtmp::{Behavior, FakeRtmp};
use support::{annex_b_frame, config, h264_layout, target, video, KEY};

/// A path segment that must stay private too: some services put a token
/// in the application path.
const PRIVATE_PATH: &str = "private-app-path";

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

#[test]
fn nothing_shows_the_key_or_the_path() {
    let _ = logs();
    let transport = RtmpTransport::new(config(TlsTrust::Platform));
    let path = format!("{PRIVATE_PATH}/");

    // A full session.
    let server = FakeRtmp::start(vec![Behavior {
        ping_after_publish: true,
        ..Behavior::default()
    }]);
    let url = server.url("rtmp", "127.0.0.1", &path);
    let target_with_key = target(Protocol::Rtmp, &url, Some(KEY));
    let mut connection = transport
        .connect(&target_with_key, &h264_layout(true), &AbortSignal::new())
        .unwrap();
    assert_private(&format!("{connection:?}"), "the connection's Debug");
    assert!(format!("{connection:?}").contains(&format!("rtmp://127.0.0.1:{}", server.port())));
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    std::thread::sleep(Duration::from_millis(50));
    connection.service().unwrap();
    connection.finish().unwrap();
    server.wait_until(Duration::from_secs(10), |s| s[0].ended);

    // A full RTMPS session to a Twitch-style "/app/" path.
    let ca = TestCa::new("Open Record Test CA");
    let tls_server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        ca.server(&["127.0.0.1"]).server_config(),
    );
    let tls_transport = RtmpTransport::new(config(TlsTrust::Roots(ca.roots())));
    let url = tls_server.url("rtmps", "127.0.0.1", "app/");
    let mut connection = tls_transport
        .connect(
            &target(Protocol::Rtmps, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    let debug = format!("{connection:?} {tls_transport:?}");
    assert_private(&debug, "the RTMPS connection's Debug");
    assert!(!debug.contains("/app"), "{debug}");
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    connection.finish().unwrap();
    tls_server.wait_until(Duration::from_secs(10), |s| s[0].ended);

    // A rejected publish: the status description repeats the key.
    let rejecting = FakeRtmp::start(vec![Behavior {
        reject_publish: true,
        ..Behavior::default()
    }]);
    let url = rejecting.url("rtmp", "127.0.0.1", &path);
    let error = transport
        .connect(
            &target(Protocol::Rtmp, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_eq!(error.failure, StreamFailure::Rejected);
    assert_private(&format!("{error} {error:?}"), "a rejection");

    // A refused connection and an invalid URL, both carrying the key.
    let closed_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let refused_url = format!("rtmp://127.0.0.1:{closed_port}/{path}");
    let error = transport
        .connect(
            &target(Protocol::Rtmp, &refused_url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_private(&format!("{error} {error:?}"), "a refused connection");
    let invalid_url = format!("rtmp://127.0.0.1:{closed_port}/{PRIVATE_PATH}//x/");
    let error = transport
        .connect(
            &target(Protocol::Rtmp, &invalid_url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_eq!(error.failure, StreamFailure::InvalidServerUrl);
    assert_private(&format!("{error} {error:?}"), "an invalid URL");

    // Endpoint and transport Debug output.
    let endpoint = Endpoint::parse(
        Protocol::Rtmps,
        &format!("rtmps://ingest.example.net/{PRIVATE_PATH}"),
        Some(&openrecord_application::ports::destinations::Secret::new(
            KEY,
        )),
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
            && text.contains(&format!("rtmp://127.0.0.1:{}", server.port())),
        "the marker event is missing: {text}"
    );
    assert!(
        text.contains(&format!("rtmps://127.0.0.1:{}", tls_server.port())),
        "the RTMPS session is missing from the logs: {text}"
    );
    assert_private(&text, "the logs");
    assert!(!text.contains("/app"), "the logs show the URL path: {text}");
}
