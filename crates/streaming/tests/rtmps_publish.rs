//! RTMPS against the fake server with throw-away certificate authorities:
//! the certificate is always verified, and a failed verification never
//! falls back to plain RTMP.

mod support;

use std::time::Duration;

use openrecord_application::ports::streaming::{
    AbortSignal, PublishError, PublishTransport, StreamFailure,
};
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::certs::TestCa;
use support::fake_rtmp::{Behavior, FakeRtmp, Session};
use support::{annex_b_frame, config, expected_avc_body, h264_layout, target, video, KEY};

const WAIT: Duration = Duration::from_secs(10);

/// The first byte of a TLS handshake record.
const TLS_HANDSHAKE: u8 = 0x16;

fn ended(sessions: &[Session]) -> bool {
    sessions.first().is_some_and(|session| session.ended)
}

#[test]
fn publishes_over_tls_to_a_server_of_a_trusted_authority() {
    let ca = TestCa::new("Open Record Test CA");
    let server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        ca.server(&["127.0.0.1", "localhost"]).server_config(),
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
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 20_000, 5)))
        .unwrap();
    let sent = connection.bytes_sent();
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    assert_eq!(session.first_byte, Some(TLS_HANDSHAKE));
    assert_eq!(session.tls_error, None);
    assert_eq!(session.c0, Some(3));
    assert_eq!(
        session.command_names(),
        [
            "connect",
            "releaseStream",
            "FCPublish",
            "createStream",
            "publish",
            "@setDataFrame",
            "FCUnpublish",
            "deleteStream",
        ]
    );
    let connect = session.command("connect").unwrap().amf();
    assert_eq!(
        connect[2].get("tcUrl").and_then(|v| v.str()),
        Some(format!("rtmps://127.0.0.1:{}/app", server.port()).as_str())
    );
    let media = session.media();
    assert_eq!(media[1].payload, expected_avc_body(true, 0, 20_000, 5));
    // TLS records are not counted, the RTMP bytes are.
    assert!(sent > 20_000 && sent < 30_000, "{sent} bytes");
    // close_notify, then the TCP close.
    assert!(session.client_closed);
}

fn assert_rejected_before_any_rtmp_byte(server: &FakeRtmp, error: PublishError) {
    assert_eq!(error, PublishError::fatal(StreamFailure::Certificate));
    assert!(!error.is_retryable());
    let sessions = server.wait_until(WAIT, ended);
    assert_eq!(sessions.len(), 1, "no second, plain attempt");
    let session = &sessions[0];
    assert_eq!(session.first_byte, Some(TLS_HANDSHAKE));
    assert_eq!(session.c0, None);
    assert!(session.messages.is_empty());
    assert!(session.tls_error.is_some(), "{session:?}");
}

#[test]
fn a_server_of_another_authority_is_rejected() {
    let trusted = TestCa::new("Trusted CA");
    let other = TestCa::new("Other CA");
    let server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        other.server(&["127.0.0.1"]).server_config(),
    );
    let transport = RtmpTransport::new(config(TlsTrust::Roots(trusted.roots())));
    let url = server.url("rtmps", "127.0.0.1", "app");
    let error = transport
        .connect(
            &target(Protocol::Rtmps, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_rejected_before_any_rtmp_byte(&server, error);
}

#[test]
fn a_certificate_for_another_name_is_rejected() {
    let ca = TestCa::new("Open Record Test CA");
    let server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        ca.server(&["ingest.example.net"]).server_config(),
    );
    let transport = RtmpTransport::new(config(TlsTrust::Roots(ca.roots())));
    let url = server.url("rtmps", "127.0.0.1", "app");
    let error = transport
        .connect(
            &target(Protocol::Rtmps, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_rejected_before_any_rtmp_byte(&server, error);
}

/// The operating system's verifier does not trust a private authority.
/// Run on Linux only, where it reads the system bundle; on Windows and
/// macOS it would consult the system trust services.
#[cfg(target_os = "linux")]
#[test]
fn the_platform_verifier_rejects_a_private_authority() {
    let ca = TestCa::new("Open Record Test CA");
    let server = FakeRtmp::start_tls(
        vec![Behavior::default()],
        ca.server(&["127.0.0.1"]).server_config(),
    );
    let transport = RtmpTransport::new(config(TlsTrust::Platform));
    let url = server.url("rtmps", "127.0.0.1", "app");
    let error = transport
        .connect(
            &target(Protocol::Rtmps, &url, Some(KEY)),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_rejected_before_any_rtmp_byte(&server, error);
}
