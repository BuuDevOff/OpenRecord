//! SRT and WHIP as the composition root wires them (ADR-0312): a
//! destination saved through the destination service of the app, streamed
//! by the app's streaming service, reaches a server on loopback in its own
//! protocol. What a whole stream looks like there is tested with the
//! transports, in `openrecord-streaming`.

use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::time::Instant;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::streaming::{
    AudioTrackInfo, LinkStatus, NalFraming, StreamFailure, StreamLayout, VideoTrackInfo,
};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_application::services::streaming::StreamSession;
use openrecord_domain::platform::{PlatformId, PLUGIN};
use openrecord_domain::stream::Protocol;
use openrecord_media_core::FrameRate;

use super::*;

const KEY: &str = "test-key-SECRET";

fn layout(audio: AudioCodec) -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 640,
            height: 360,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: Some(1_000),
            decoder_config: vec![1, 0x42, 0xC0, 0x1E, 0xFF, 0xE0, 0].into(),
            nal_framing: NalFraming::AnnexB,
        },
        audio: vec![AudioTrackInfo {
            codec: audio,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
            decoder_config: vec![0x11, 0x90].into(),
        }],
    }
}

/// Go live, as the app does, on one custom server, or one plugin, saved in
/// Settings.
fn live_on(
    service: &StreamingService,
    protocol: Protocol,
    url: String,
    audio: AudioCodec,
) -> StreamSession {
    let services = UiServices::in_memory().with_destination_service();
    services
        .destination_service
        .add(
            &DestinationDraft {
                platform: if protocol == Protocol::Plugin {
                    PLUGIN.platform_id()
                } else {
                    PlatformId::custom()
                },
                channel: "test".to_owned(),
                protocol,
                ingest_url: Some(url),
                enabled: true,
            },
            Some(Secret::new(KEY)),
        )
        .expect("saved");
    let resolved = services
        .destination_service
        .resolve_enabled()
        .expect("resolved");
    service.start(resolved, layout(audio)).expect("started")
}

#[test]
fn an_srt_destination_is_called_over_srt() {
    let server = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let url = format!("srt://{}?latency=300", server.local_addr().unwrap());
    let service = stream_service();
    let session = live_on(&service, Protocol::Srt, url, AudioCodec::Aac);
    let mut packet = [0; 1500];
    let (len, _) = server.recv_from(&mut packet).expect("a call");
    // A handshake control packet, version 4, induction (type 1): how
    // every SRT caller starts.
    assert!(len >= 64, "{len} bytes");
    assert_eq!(packet[..4], [0x80, 0, 0, 0]);
    assert_eq!(packet[16..20], [0, 0, 0, 4]);
    assert_eq!(packet[36..40], [0, 0, 0, 1]);
    session.abort();
}

#[test]
fn a_whip_destination_gets_an_offer_with_its_token() {
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("http://{}/whip", server.local_addr().unwrap());
    let service = stream_service();
    let session = live_on(&service, Protocol::Whip, url, AudioCodec::Opus);
    let (mut client, _) = server.accept().expect("a request");
    client
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    let complete = |request: &[u8]| {
        let text = String::from_utf8_lossy(request);
        text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            head.lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .is_some_and(|length| body.len() == length.parse::<usize>().unwrap())
        })
    };
    while !complete(&request) {
        let read = client.read(&mut buffer).expect("the rest of the request");
        assert!(read > 0, "the client left");
        request.extend_from_slice(&buffer[..read]);
    }
    let request = String::from_utf8(request).unwrap();
    assert!(request.starts_with("POST /whip HTTP/1.1\r\n"));
    assert!(request.contains(&format!("Authorization: Bearer {KEY}\r\n")));
    assert!(request.contains("H264/90000") && request.contains("opus/48000/2"));

    // Refused: the status says so, and does not try again.
    client
        .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let failed = LinkStatus::Failed {
        reason: StreamFailure::Rejected,
    };
    while session.statuses()[0].status != failed {
        assert!(Instant::now() < deadline, "{:?}", session.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A plugin that does not run is waited for, as a closed server is.
#[test]
fn a_plugin_is_a_destination_of_the_app() {
    let service = stream_service();
    let address = "plugin://org.example.relay".to_owned();
    let session = live_on(&service, Protocol::Plugin, address, AudioCodec::Aac);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !matches!(
        session.statuses()[0].status,
        LinkStatus::Reconnecting {
            reason: StreamFailure::PluginNotRunning,
            ..
        }
    ) {
        assert!(Instant::now() < deadline, "{:?}", session.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
    session.abort();
}

#[test]
fn codecs_a_protocol_cannot_carry_are_refused_before_any_call() {
    for (protocol, audio, reason) in [
        // The app streams in AAC: Opus means that nothing encodes it here.
        (Protocol::Srt, AudioCodec::Opus, StreamFailure::NoAacEncoder),
        (
            Protocol::Whip,
            AudioCodec::Aac,
            StreamFailure::UnsupportedCodec,
        ),
    ] {
        let url = match protocol {
            Protocol::Srt => "srt://127.0.0.1:9",
            _ => "http://127.0.0.1:9/whip",
        };
        let service = stream_service();
        let session = live_on(&service, protocol, url.to_owned(), audio);
        assert_eq!(session.statuses()[0].status, LinkStatus::Failed { reason });
    }
}

/// The SRT crate prints each handshake it cannot use, stream ID included:
/// none of it may reach the log, whatever level the user asks for.
#[test]
fn the_log_never_holds_what_the_protocol_crates_say() {
    let filter = without_stream_secrets(EnvFilter::new("trace"));
    let text = filter.to_string();
    for directive in ["srt_protocol=off", "str0m=off", "is=off", "dimpl=off"] {
        assert!(text.contains(directive), "{directive} in {text}");
    }
}
