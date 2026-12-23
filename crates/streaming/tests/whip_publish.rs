//! Publishing over WHIP to an endpoint and a media server on loopback
//! (ADR-0312): what arrives, the requests that open and close a session,
//! refusals, keyframe requests, and reconnection through the streaming
//! service. The Opus packets are made here: no Opus encoder is involved.

#[path = "support/h264.rs"]
mod h264;
mod support;
#[path = "support/whip.rs"]
mod whip;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::streaming::{
    AbortSignal, AudioTrackInfo, LinkStatus, NalFraming, PublishError, PublishTransport,
    StreamFailure, StreamLayout, StreamPacket, VideoTrackInfo,
};
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{FrameRate, Timestamp};
use openrecord_streaming::{TlsTrust, WhipConfig, WhipTransport};
use str0m::format::Codec;

use support::certs::TestCa;
use support::{target, KEY};
use whip::{Behavior, Frame, WhipServer};

fn transport(trust: TlsTrust) -> WhipTransport {
    WhipTransport::new(WhipConfig {
        trust,
        ..WhipConfig::default()
    })
}

fn plain() -> WhipTransport {
    transport(TlsTrust::Platform)
}

fn layout(audio: bool) -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: h264::WIDTH,
            height: h264::HEIGHT,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: Some(2_000),
            decoder_config: Bytes::from(h264::avcc()),
            nal_framing: NalFraming::AnnexB,
        },
        audio: audio
            .then(|| AudioTrackInfo {
                codec: AudioCodec::Opus,
                sample_rate: 48_000,
                channels: 2,
                bitrate_kbps: 128,
                decoder_config: Bytes::from_static(b"OpusHead"),
            })
            .into_iter()
            .collect(),
    }
}

fn picture(index: u32) -> StreamPacket {
    let unit = h264::access_unit(index, 30);
    let time = Timestamp::new(i64::from(index), 30);
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(unit.annex_b),
        pts: time,
        dts: time,
        is_keyframe: unit.keyframe,
    })
}

/// A 20 ms Opus packet as far as RTP can tell: a table-of-contents byte
/// (CELT, fullband, 20 ms, stereo) and bytes that name it.
fn opus(index: u32) -> Vec<u8> {
    let mut data = vec![0xFC];
    data.extend_from_slice(&index.to_be_bytes());
    data.resize(120, 0x5A);
    data
}

fn sound(index: u32) -> StreamPacket {
    let time = Timestamp::new(i64::from(index) * 960, 48_000);
    StreamPacket::audio(
        0,
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(opus(index)),
            pts: time,
            dts: time,
            is_keyframe: true,
        },
    )
}

fn of(frames: &[Frame], codec: Codec) -> Vec<&Frame> {
    frames.iter().filter(|frame| frame.codec == codec).collect()
}

/// The pictures and the sound of `seconds`, in the order they belong.
fn stream(seconds: u32) -> Vec<StreamPacket> {
    let mut packets: Vec<StreamPacket> = (0..seconds * 30).map(picture).collect();
    packets.extend((0..seconds * 50).map(sound));
    packets.sort_by_key(|packet| packet.packet.pts.as_nanos().unwrap());
    packets
}

/// Picture `index` as WebRTC carries it: without a delimiter, and every
/// unit behind a 4-byte start code.
fn carried(index: u32) -> Vec<u8> {
    let mut data = Vec::new();
    for unit in h264::access_unit(index, 30).nal_units {
        data.extend_from_slice(&[0, 0, 0, 1]);
        data.extend(unit);
    }
    data
}

/// The numbers of the frames of `codec`, `ticks` of its clock apart, each
/// checked against what `sent` made of its number. WebRTC may lose some,
/// under a busy machine too: nine in ten of `count` must be there, in
/// order, and none changed or misplaced.
fn assert_sent(
    frames: &[Frame],
    codec: Codec,
    ticks: u64,
    count: usize,
    sent: impl Fn(u32) -> Vec<u8>,
) {
    let frames = of(frames, codec);
    let numbers: Vec<u32> = frames
        .iter()
        .map(|frame| {
            assert_eq!(frame.time % ticks, 0, "{codec:?} at {}", frame.time);
            u32::try_from(frame.time / ticks).unwrap()
        })
        .collect();
    assert!(numbers.is_sorted_by(|a, b| a < b), "{codec:?} {numbers:?}");
    assert!(numbers.len() * 10 >= count * 9, "{codec:?} {numbers:?}");
    for (frame, number) in frames.iter().zip(numbers) {
        assert_eq!(frame.data, sent(number), "{codec:?} {number}");
    }
}

#[test]
fn a_stream_arrives_over_https_and_the_session_is_closed() {
    let ca = TestCa::new("whip test CA");
    let server = WhipServer::start(
        vec![Behavior::default()],
        Some(ca.server(&["127.0.0.1"]).server_config()),
    );
    let mut connection = transport(TlsTrust::Roots(ca.roots()))
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(true),
            &AbortSignal::new(),
        )
        .unwrap();
    assert!(!format!("{connection:?}").contains(KEY));
    let packets = stream(2);
    let started = Instant::now();
    for packet in &packets {
        // At their own pace: nothing slows a sender down but the clock.
        let nanos = u64::try_from(packet.packet.pts.as_nanos().unwrap()).unwrap();
        let due = started + Duration::from_nanos(nanos);
        while Instant::now() < due {
            connection.service().unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        connection.send(packet).unwrap();
    }
    // The pictures lost on the way are asked for again.
    let deadline = Instant::now() + Duration::from_secs(30);
    while of(&server.sessions()[0].frames, Codec::H264).len() < 60 && Instant::now() < deadline {
        connection.service().unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    let pictures: usize = (0..60).map(|index| carried(index).len()).sum();
    let sounds: usize = (0..100).map(|index| opus(index).len()).sum();
    assert_eq!(connection.bytes_sent(), (pictures + sounds) as u64);
    connection.finish().unwrap();

    let sessions = server.wait_until(Duration::from_secs(10), |s| s[0].closed);
    let frames = &sessions[0].frames;
    assert_sent(frames, Codec::H264, 3_000, 60, carried);
    assert_sent(frames, Codec::Opus, 960, 100, opus);

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let (offer, end) = (&requests[0], &requests[1]);
    assert_eq!(
        (offer.method.as_str(), offer.path.as_str()),
        ("POST", "/whip/room")
    );
    let bearer = format!("Authorization: Bearer {KEY}");
    assert!(offer.head.contains(&bearer) && end.head.contains(&bearer));
    assert!(offer.head.contains("Content-Type: application/sdp"));
    for line in [
        "a=setup:actpass",
        "a=sendonly",
        "a=rtcp-mux",
        "a=group:BUNDLE",
        "opus/48000/2",
    ] {
        assert!(offer.body.contains(line), "{line} in {}", offer.body);
    }
    let avcc = h264::avcc();
    let profile = format!(
        "profile-level-id={:02x}{:02x}{:02x}",
        avcc[1], avcc[2], avcc[3]
    );
    assert!(offer.body.to_lowercase().contains(&profile));
    assert_eq!(
        (end.method.as_str(), end.path.as_str()),
        ("DELETE", "/whip/session/1")
    );
}

#[test]
fn a_redirected_offer_goes_where_it_was_sent() {
    let server = WhipServer::start(
        vec![Behavior {
            redirect: true,
            ..Behavior::default()
        }],
        None,
    );
    let connection = plain()
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    connection.finish().unwrap();
    let paths: Vec<(String, String)> = server
        .requests()
        .into_iter()
        .map(|request| (request.method, request.path))
        .collect();
    let expected = [
        ("POST", "/whip/room"),
        ("POST", "/moved"),
        ("DELETE", "/session/1"),
    ];
    assert_eq!(
        paths,
        expected.map(|(method, path)| (method.to_owned(), path.to_owned()))
    );
}

#[test]
fn refusals_say_whether_to_try_again() {
    let refused = |behavior: Behavior| {
        let server = WhipServer::start(vec![behavior], None);
        let error = plain()
            .connect(
                &target(Protocol::Whip, &server.url(), Some(KEY)),
                &layout(true),
                &AbortSignal::new(),
            )
            .unwrap_err();
        (error, server.requests())
    };
    let status = |status| Behavior {
        status: Some(status),
        ..Behavior::default()
    };
    assert_eq!(
        refused(status(401)).0,
        PublishError::fatal(StreamFailure::Rejected)
    );
    assert_eq!(
        refused(status(503)).0,
        PublishError::retryable(StreamFailure::ConnectionRefused)
    );
    // A server without H.264 answers, and its session is given back.
    let (error, requests) = refused(Behavior {
        audio_only: true,
        ..Behavior::default()
    });
    assert_eq!(error, PublishError::fatal(StreamFailure::UnsupportedCodec));
    assert_eq!(requests.last().unwrap().method, "DELETE");
}

#[test]
fn a_certificate_nobody_vouches_for_is_refused_for_good() {
    let ca = TestCa::new("whip test CA");
    let other = TestCa::new("another CA");
    let server = WhipServer::start(
        vec![Behavior::default()],
        Some(ca.server(&["127.0.0.1"]).server_config()),
    );
    let error = transport(TlsTrust::Roots(other.roots()))
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_eq!(error, PublishError::fatal(StreamFailure::Certificate));
    assert!(server.requests().is_empty(), "the token stayed here");
}

#[test]
fn a_media_server_out_of_reach_times_out_and_an_abort_does_not_wait() {
    let mute = || {
        WhipServer::start(
            vec![Behavior {
                mute: true,
                ..Behavior::default()
            }],
            None,
        )
    };
    let server = mute();
    let impatient = WhipTransport::new(WhipConfig {
        setup_timeout: Duration::from_millis(1_500),
        ..WhipConfig::default()
    });
    let error = impatient
        .connect(
            &target(Protocol::Whip, &server.url(), None),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert!(error.is_retryable());
    assert!(matches!(
        error.failure,
        StreamFailure::TimedOut | StreamFailure::ConnectionLost
    ));
    assert!(!server.requests()[0].head.contains("Authorization"));

    let server = mute();
    let abort = AbortSignal::new();
    let patient = WhipTransport::new(WhipConfig {
        setup_timeout: Duration::from_secs(60),
        ..WhipConfig::default()
    });
    let target = target(Protocol::Whip, &server.url(), Some(KEY));
    std::thread::scope(|scope| {
        let call = scope.spawn(|| patient.connect(&target, &layout(false), &abort).map(|_| ()));
        while server.requests().is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        abort.abort();
        assert!(call.join().unwrap().is_err());
    });
}

/// The certificate is what ties the media server to the endpoint's answer.
/// One that is not the answer's is the server's fault, or somebody's in
/// between: said as such, not as a bug of this app.
#[test]
fn a_media_server_with_another_certificate_is_not_trusted() {
    let server = WhipServer::start(
        vec![Behavior {
            wrong_fingerprint: true,
            ..Behavior::default()
        }],
        None,
    );
    let error = plain()
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap_err();
    assert_eq!(error, PublishError::retryable(StreamFailure::Handshake));
    assert_eq!(server.requests().last().unwrap().method, "DELETE");
}

/// Anyone who can reach the socket may send it anything of any size.
#[test]
fn a_datagram_of_any_size_does_not_end_the_session() {
    let server = WhipServer::start(
        vec![Behavior {
            huge_datagram_after: Some(3),
            ..Behavior::default()
        }],
        None,
    );
    let mut connection = plain()
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut index = 0;
    while of(&server.sessions()[0].frames, Codec::H264).len() < 30 {
        connection.send(&picture(index)).unwrap();
        index += 1;
        assert!(Instant::now() < deadline, "{index} pictures sent");
        std::thread::sleep(Duration::from_millis(5));
    }
    connection.finish().unwrap();
}

#[test]
fn a_keyframe_the_server_asks_for_is_passed_on_once_in_a_while() {
    let server = WhipServer::start(
        vec![Behavior {
            ask_keyframe_at: vec![3, 4, 5],
            ..Behavior::default()
        }],
        None,
    );
    let mut connection = plain()
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    assert!(!connection.take_keyframe_request());
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut index = 0;
    while !connection.take_keyframe_request() {
        connection.send(&picture(index)).unwrap();
        index += 1;
        assert!(Instant::now() < deadline, "no request came through");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Asked again right away: not before two seconds.
    assert!(!connection.take_keyframe_request());
    connection.finish().unwrap();
}

#[test]
fn pictures_out_of_order_are_refused() {
    let server = WhipServer::start(vec![Behavior::default()], None);
    let mut connection = plain()
        .connect(
            &target(Protocol::Whip, &server.url(), Some(KEY)),
            &layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    connection.send(&picture(0)).unwrap();
    let mut reordered = picture(1);
    reordered.packet.pts = Timestamp::new(3, 30);
    assert_eq!(
        connection.send(&reordered),
        Err(PublishError::fatal(StreamFailure::UnsupportedCodec))
    );
}

#[test]
fn the_service_connects_again_and_asks_the_encoder_for_keyframes() {
    let server = WhipServer::start(
        vec![
            Behavior {
                close_after: Some(10),
                ..Behavior::default()
            },
            Behavior::default(),
        ],
        None,
    );
    let service = StreamingService::new(
        Arc::new(plain()),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(20),
                max_delay: Duration::from_millis(100),
                max_attempts: 50,
            },
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)));
    let target = target(Protocol::Whip, &server.url(), Some(KEY));
    let session = service
        .start(vec![(target.destination, Ok(target))], layout(true))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut index = 0;
    while server.sessions().len() < 2 || of(&server.sessions()[1].frames, Codec::H264).len() < 10 {
        session.push(picture(index));
        session.push(sound(index));
        index += 1;
        assert!(Instant::now() < deadline, "{:?}", session.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
    let report = session.stop();
    let status = report.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.reconnects, 1);
    // The lost session was given back before the next offer.
    let methods: Vec<String> = server.requests().into_iter().map(|r| r.method).collect();
    assert_eq!(methods, ["POST", "DELETE", "POST", "DELETE"]);
    let second = &server.sessions()[1].frames;
    let first = of(second, Codec::H264)[0];
    // It starts where a decoder can.
    assert!(matches!(first.data[4] & 0x1F, 5 | 7));
}
