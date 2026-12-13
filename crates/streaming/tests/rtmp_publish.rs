//! RTMP publishing against the in-process fake server: every byte the
//! client writes is checked against values written out by hand.
//!
//! The first test walks a whole session; splitting it would only scatter
//! the expected bytes.
#![allow(clippy::too_many_lines)]

mod support;

use std::time::{Duration, Instant};

use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamFailure,
};
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};

use support::fake_rtmp::{Amf, Behavior, FakeRtmp, Session};
use support::{
    annex_b_frame, audio, av1, av1_layout, config, expected_avc_body, h264_layout, hevc,
    hevc_layout, length_prefixed_frame, length_prefixed_video, obu, target, video,
    AUDIO_SPECIFIC_CONFIG, AV1C, AVCC, KEY,
};

const WAIT: Duration = Duration::from_secs(10);

fn transport() -> RtmpTransport {
    RtmpTransport::new(config(TlsTrust::Platform))
}

fn connect(
    transport: &RtmpTransport,
    server: &FakeRtmp,
    path: &str,
) -> Result<Box<dyn PublishConnection>, PublishError> {
    let url = server.url("rtmp", "127.0.0.1", path);
    transport.connect(
        &target(Protocol::Rtmp, &url, Some(KEY)),
        &h264_layout(true),
        &AbortSignal::new(),
    )
}

fn ended(sessions: &[Session]) -> bool {
    sessions.first().is_some_and(|session| session.ended)
}

fn strings(values: &[Amf]) -> Vec<Option<&str>> {
    values.iter().map(Amf::str).collect()
}

#[test]
fn publishes_the_whole_sequence_with_the_expected_bytes() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = transport();
    // A Twitch-style server URL ends with a slash.
    let mut connection = connect(&transport, &server, "app/").unwrap();

    // Before the first keyframe nothing is sent.
    connection.send(&audio(0, 0, vec![0x21; 8])).unwrap();
    connection
        .send(&video(0, 0, false, annex_b_frame(false, 100, 0x11)))
        .unwrap();
    connection
        .send(&video(
            1_000,
            1_000,
            true,
            annex_b_frame(true, 10_000, 0xAB),
        ))
        .unwrap();
    connection.send(&audio(0, 1_010, vec![0x21; 300])).unwrap();
    // Only the first audio track goes out.
    connection.send(&audio(1, 1_010, vec![0x99; 30])).unwrap();
    connection
        .send(&video(1_033, 1_066, false, annex_b_frame(false, 500, 0x22)))
        .unwrap();
    let sent = connection.bytes_sent();
    assert!(sent > 10_000, "{sent} bytes");
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    let port = server.port();

    // Handshake: C0 = 3; C1 = time, four zero bytes, random; C2 echoes S1.
    assert_eq!(session.c0, Some(3));
    assert_eq!(session.c1.len(), 1536);
    assert_eq!(&session.c1[4..8], &[0, 0, 0, 0]);
    assert_eq!(session.c2.len(), 1536);
    assert_eq!(&session.c2[..4], &session.s1[..4]);
    assert_eq!(&session.c2[8..], &session.s1[8..]);

    // Set Chunk Size 4096 first, on chunk stream 2.
    let first = &session.messages[0];
    assert_eq!(
        (first.csid, first.type_id, first.stream_id),
        (2, 1, 0),
        "{first:?}"
    );
    assert_eq!(first.payload, [0x00, 0x00, 0x10, 0x00]);
    assert_eq!(session.client_chunk_size, Some(4096));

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

    // connect(1, {app, type, flashVer, tcUrl}): no double slash anywhere.
    let connect = session.command("connect").unwrap();
    assert_eq!((connect.csid, connect.stream_id), (3, 0));
    let values = connect.amf();
    assert_eq!(values.len(), 3);
    assert_eq!(values[1], Amf::Num(1.0));
    let object = &values[2];
    assert_eq!(object.keys(), ["app", "type", "flashVer", "tcUrl"]);
    assert_eq!(object.get("app"), Some(&Amf::Str("app".into())));
    assert_eq!(object.get("type"), Some(&Amf::Str("nonprivate".into())));
    let flash_ver = object.get("flashVer").and_then(Amf::str).unwrap();
    assert!(flash_ver.starts_with("FMLE/3.0 (compatible; OpenRecord/"));
    assert_eq!(
        object.get("tcUrl"),
        Some(&Amf::Str(format!("rtmp://127.0.0.1:{port}/app")))
    );

    let release = session.command("releaseStream").unwrap().amf();
    assert_eq!(
        release,
        [
            Amf::Str("releaseStream".into()),
            Amf::Num(2.0),
            Amf::Null,
            Amf::Str(KEY.into())
        ]
    );
    let fc_publish = session.command("FCPublish").unwrap().amf();
    assert_eq!(
        fc_publish,
        [
            Amf::Str("FCPublish".into()),
            Amf::Num(3.0),
            Amf::Null,
            Amf::Str(KEY.into())
        ]
    );
    let create = session.command("createStream").unwrap().amf();
    assert_eq!(
        create,
        [Amf::Str("createStream".into()), Amf::Num(4.0), Amf::Null]
    );

    // publish(0, null, key, "live") on the stream createStream returned.
    let publish = session.command("publish").unwrap();
    assert_eq!((publish.csid, publish.stream_id), (5, 1));
    assert_eq!(
        publish.amf(),
        [
            Amf::Str("publish".into()),
            Amf::Num(0.0),
            Amf::Null,
            Amf::Str(KEY.into()),
            Amf::Str("live".into())
        ]
    );

    // @setDataFrame onMetaData, in FFmpeg's property order.
    let metadata = session.command("@setDataFrame").unwrap();
    assert_eq!((metadata.type_id, metadata.stream_id), (18, 1));
    let values = metadata.amf();
    assert_eq!(
        strings(&values[..2]),
        [Some("@setDataFrame"), Some("onMetaData")]
    );
    let properties = &values[2];
    assert!(matches!(properties, Amf::Ecma(_)));
    assert_eq!(
        properties.keys(),
        [
            "duration",
            "width",
            "height",
            "videodatarate",
            "framerate",
            "videocodecid",
            "audiodatarate",
            "audiosamplerate",
            "audiosamplesize",
            "stereo",
            "audiocodecid",
            "encoder",
        ]
    );
    let number = |key: &str| properties.get(key).and_then(Amf::num);
    assert_eq!(number("duration"), Some(0.0));
    assert_eq!(number("width"), Some(1280.0));
    assert_eq!(number("height"), Some(720.0));
    assert_eq!(number("videodatarate"), Some(4500.0));
    assert_eq!(number("framerate"), Some(30.0));
    assert_eq!(number("videocodecid"), Some(7.0));
    assert_eq!(number("audiodatarate"), Some(160.0));
    assert_eq!(number("audiosamplerate"), Some(48_000.0));
    assert_eq!(number("audiosamplesize"), Some(16.0));
    assert_eq!(properties.get("stereo"), Some(&Amf::Bool(true)));
    assert_eq!(number("audiocodecid"), Some(10.0));
    let encoder = properties.get("encoder").and_then(Amf::str).unwrap();
    assert!(encoder.starts_with("OpenRecord "));

    // Media: sequence headers, then the frames from the first keyframe,
    // with timestamps relative to it.
    let media = session.media();
    let summary: Vec<(u32, u8, u32, u32)> = media
        .iter()
        .map(|m| (m.csid, m.type_id, m.stream_id, m.timestamp))
        .collect();
    assert_eq!(
        summary,
        [
            (6, 9, 1, 0),  // AVC sequence header
            (4, 8, 1, 0),  // AAC sequence header
            (6, 9, 1, 0),  // keyframe
            (4, 8, 1, 10), // audio
            (6, 9, 1, 33), // inter frame
        ]
    );
    let mut sequence_header = vec![0x17, 0x00, 0x00, 0x00, 0x00];
    sequence_header.extend_from_slice(AVCC);
    assert_eq!(media[0].payload, sequence_header);
    let mut aac_header = vec![0xAF, 0x00];
    aac_header.extend_from_slice(AUDIO_SPECIFIC_CONFIG);
    assert_eq!(media[1].payload, aac_header);
    assert_eq!(media[2].payload, expected_avc_body(true, 0, 10_000, 0xAB));
    // 10 009 bytes in chunks of 4096.
    assert_eq!(media[2].chunks, 3);
    let mut aac_frame = vec![0xAF, 0x01];
    aac_frame.extend_from_slice(&[0x21; 300]);
    assert_eq!(media[3].payload, aac_frame);
    assert_eq!(media[4].payload, expected_avc_body(false, 33, 500, 0x22));

    // Unpublishing.
    assert_eq!(
        session.command("FCUnpublish").unwrap().amf(),
        [
            Amf::Str("FCUnpublish".into()),
            Amf::Num(6.0),
            Amf::Null,
            Amf::Str(KEY.into())
        ]
    );
    assert_eq!(
        session.command("deleteStream").unwrap().amf(),
        [
            Amf::Str("deleteStream".into()),
            Amf::Num(7.0),
            Amf::Null,
            Amf::Num(1.0)
        ]
    );
    assert!(session.client_closed);
    assert_eq!(session.extended_mismatches, 0);
}

#[test]
fn length_prefixed_frames_go_out_as_annex_b_frames_do() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = transport();
    let mut connection = connect(&transport, &server, "app").unwrap();
    for (dts, pts, keyframe, size, fill) in [
        (1_000, 1_000, true, 10_000, 0xAB),
        (1_033, 1_066, false, 500, 0x22),
    ] {
        let data = length_prefixed_frame(keyframe, size, fill);
        connection
            .send(&length_prefixed_video(dts, pts, keyframe, data))
            .unwrap();
    }
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, ended);
    let media = sessions[0].media();
    let video: Vec<&[u8]> = media
        .iter()
        .filter(|message| message.type_id == 9)
        .map(|message| message.payload.as_slice())
        .collect();
    // The sequence header, then the bodies the Annex B frames of the
    // first test give.
    assert_eq!(video.len(), 3);
    assert_eq!(video[1], expected_avc_body(true, 0, 10_000, 0xAB));
    assert_eq!(video[2], expected_avc_body(false, 33, 500, 0x22));
}

#[test]
fn the_stream_id_comes_from_create_stream() {
    let server = FakeRtmp::start(vec![Behavior {
        stream_id: 7,
        ..Behavior::default()
    }]);
    let transport = transport();
    // Without a stream key the last path segment is the stream name.
    let url = server.url("rtmp", "127.0.0.1", "live/stream-name");
    let mut connection = transport
        .connect(
            &target(Protocol::Rtmp, &url, None),
            &h264_layout(false),
            &AbortSignal::new(),
        )
        .unwrap();
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 50, 1)))
        .unwrap();
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    let connect = session.command("connect").unwrap().amf();
    assert_eq!(connect[2].get("app"), Some(&Amf::Str("live".into())));
    let publish = session.command("publish").unwrap();
    assert_eq!(publish.stream_id, 7);
    assert_eq!(publish.amf()[3], Amf::Str("stream-name".into()));
    assert!(session.media().iter().all(|m| m.stream_id == 7));
    assert_eq!(
        session.command("deleteStream").unwrap().amf()[3],
        Amf::Num(7.0)
    );
    // Without audio there is no AAC sequence header.
    assert_eq!(session.media().len(), 2);
    assert!(session.of_type(8).is_empty());
}

#[test]
fn large_timestamps_use_and_repeat_the_extended_field() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = transport();
    let mut connection = connect(&transport, &server, "app").unwrap();
    let base = 5_000;
    connection
        .send(&video(base, base, true, annex_b_frame(true, 100, 1)))
        .unwrap();
    // 0xFFFFFE fits the header; 0xFFFFFF and above need the extended
    // field, repeated in every continuation chunk.
    for (relative, size) in [(0xFF_FFFE, 9_000), (0xFF_FFFF, 9_000), (0x0100_0005, 9_000)] {
        connection
            .send(&video(
                base + relative,
                base + relative,
                false,
                annex_b_frame(false, size, 2),
            ))
            .unwrap();
    }
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    assert_eq!(session.extended_mismatches, 0);
    let video: Vec<_> = session.of_type(9);
    let timestamps: Vec<u32> = video.iter().map(|m| m.timestamp).collect();
    assert_eq!(timestamps, [0, 0, 0xFF_FFFE, 0xFF_FFFF, 0x0100_0005]);
    for message in &video[2..] {
        assert_eq!(message.chunks, 3);
        assert_eq!(message.payload, expected_avc_body(false, 0, 9_000, 2));
    }
    assert_eq!(video[2].repeated_extended, 0);
    assert_eq!(video[3].repeated_extended, 2);
    assert_eq!(video[4].repeated_extended, 2);
}

#[test]
fn the_server_chunk_size_is_followed() {
    // A large chunk size announced before the connect result, then a
    // status message spanning two of those chunks.
    let large = FakeRtmp::start(vec![Behavior {
        server_chunk_size: Some(4096),
        status_padding: 6_000,
        ..Behavior::default()
    }]);
    let transport = transport();
    let connection = connect(&transport, &large, "app").unwrap();
    connection.finish().unwrap();
    // The default 128-byte chunks, with the same long status.
    let small = FakeRtmp::start(vec![Behavior {
        status_padding: 1_000,
        ..Behavior::default()
    }]);
    let connection = connect(&transport, &small, "app").unwrap();
    connection.finish().unwrap();
}

#[test]
fn pings_are_answered() {
    let server = FakeRtmp::start(vec![Behavior {
        ping_after_publish: true,
        ..Behavior::default()
    }]);
    let transport = transport();
    let mut connection = connect(&transport, &server, "app").unwrap();
    let deadline = Instant::now() + WAIT;
    let answered = |sessions: &[Session]| {
        sessions[0]
            .of_type(4)
            .iter()
            .any(|m| m.payload == [0, 7, 1, 2, 3, 4] && m.csid == 2 && m.stream_id == 0)
    };
    while !answered(&server.sessions()) {
        assert!(Instant::now() < deadline, "no PingResponse");
        connection.service().unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    connection.finish().unwrap();
}

#[test]
fn received_bytes_are_acknowledged_per_window() {
    let server = FakeRtmp::start(vec![Behavior {
        window_ack_size: 512,
        peer_bandwidth: 1_024,
        status_padding: 1_500,
        ..Behavior::default()
    }]);
    let transport = transport();
    let connection = connect(&transport, &server, "app").unwrap();
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    // Set Peer Bandwidth is answered with the new window.
    let windows: Vec<_> = session
        .of_type(5)
        .iter()
        .map(|m| m.payload.clone())
        .collect();
    assert_eq!(windows, [1_024_u32.to_be_bytes().to_vec()]);
    // At least one Acknowledgement, of at least one window.
    let acks: Vec<u32> = session
        .of_type(3)
        .iter()
        .map(|m| u32::from_be_bytes(m.payload[..4].try_into().unwrap()))
        .collect();
    assert!(!acks.is_empty(), "no Acknowledgement");
    assert!(acks.iter().all(|&ack| ack >= 512), "{acks:?}");
}

#[test]
fn release_stream_errors_are_ignored() {
    let server = FakeRtmp::start(vec![Behavior {
        error_on_release_stream: true,
        ..Behavior::default()
    }]);
    let transport = transport();
    let connection = connect(&transport, &server, "app").unwrap();
    connection.finish().unwrap();
}

/// An `_error` answering `FCPublish` is ignored whenever it arrives, not
/// only before the `createStream` result: here it comes after that
/// result, while the client waits for `NetStream.Publish.Start`, and
/// again once the stream is live.
#[test]
fn late_fc_publish_errors_are_ignored() {
    let server = FakeRtmp::start(vec![Behavior {
        late_fc_publish_error: true,
        fc_publish_error_when_live: true,
        ..Behavior::default()
    }]);
    let transport = transport();
    let mut connection = connect(&transport, &server, "app").unwrap();
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    // Let the error sent after Publish.Start arrive, then handle it.
    std::thread::sleep(Duration::from_millis(50));
    connection.service().unwrap();
    connection
        .send(&video(33, 33, false, annex_b_frame(false, 100, 2)))
        .unwrap();
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    // Video and audio sequence headers, then both frames.
    assert_eq!(session.media().len(), 2 + 2);
    let names = session.command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
}

/// Timeouts too long to add to an instant mean "no limit": setup, live
/// writes and closing all compute their deadlines without a panic.
#[test]
fn unbounded_timeouts_do_not_overflow() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = RtmpTransport::new(RtmpConfig {
        connect_timeout: Duration::MAX,
        setup_timeout: Duration::MAX,
        stall_timeout: Duration::MAX,
        close_timeout: Duration::MAX,
        ..config(TlsTrust::Platform)
    });
    let mut connection = connect(&transport, &server, "app").unwrap();
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 1_000, 1)))
        .unwrap();
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, ended);
    assert_eq!(sessions[0].media().len(), 2 + 1);
}

#[test]
fn rejections_are_fatal() {
    let transport = transport();
    let publish = FakeRtmp::start(vec![Behavior {
        reject_publish: true,
        ..Behavior::default()
    }]);
    let error = connect(&transport, &publish, "app").unwrap_err();
    assert_eq!(error, PublishError::fatal(StreamFailure::Rejected));
    assert!(!error.is_retryable());

    let connect_rejected = FakeRtmp::start(vec![Behavior {
        reject_connect: true,
        ..Behavior::default()
    }]);
    let error = connect(&transport, &connect_rejected, "app").unwrap_err();
    assert_eq!(error, PublishError::fatal(StreamFailure::Rejected));
}

#[test]
fn a_wrong_handshake_version_fails() {
    let server = FakeRtmp::start(vec![Behavior {
        version: 6,
        ..Behavior::default()
    }]);
    let error = connect(&transport(), &server, "app").unwrap_err();
    assert_eq!(error, PublishError::retryable(StreamFailure::Handshake));
}

#[test]
fn a_silent_server_times_out_during_setup() {
    let server = FakeRtmp::start(vec![Behavior {
        silent_after_handshake: true,
        ..Behavior::default()
    }]);
    let transport = RtmpTransport::new(RtmpConfig {
        setup_timeout: Duration::from_millis(500),
        ..config(TlsTrust::Platform)
    });
    let started = Instant::now();
    let error = connect(&transport, &server, "app").unwrap_err();
    assert_eq!(error, PublishError::retryable(StreamFailure::TimedOut));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_server_close_is_a_lost_connection_and_the_next_one_starts_at_zero() {
    let server = FakeRtmp::start(vec![
        Behavior {
            close_after_media: Some(2),
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let transport = transport();
    let mut connection = connect(&transport, &server, "app").unwrap();
    connection
        .send(&video(0, 0, true, annex_b_frame(true, 100, 1)))
        .unwrap();
    let deadline = Instant::now() + WAIT;
    let error = loop {
        assert!(Instant::now() < deadline, "the close went unnoticed");
        match connection.service() {
            Ok(()) => std::thread::sleep(Duration::from_millis(5)),
            Err(error) => break error,
        }
    };
    assert_eq!(
        error,
        PublishError::retryable(StreamFailure::ConnectionLost)
    );
    drop(connection);

    // A new connection rebases its timestamps on its own first keyframe.
    let mut connection = connect(&transport, &server, "app").unwrap();
    connection
        .send(&video(60_000, 60_000, true, annex_b_frame(true, 100, 1)))
        .unwrap();
    connection
        .send(&video(60_033, 60_033, false, annex_b_frame(false, 100, 1)))
        .unwrap();
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, |s| s.len() == 2 && s[1].ended);
    let timestamps: Vec<u32> = sessions[1].media().iter().map(|m| m.timestamp).collect();
    assert_eq!(timestamps, [0, 0, 0, 33]);
}

#[test]
fn a_stalled_server_fails_with_stalled_and_aborts_are_prompt() {
    let server = FakeRtmp::start(vec![Behavior {
        stall_after_publish: true,
        ..Behavior::default()
    }]);
    let short_stall = RtmpTransport::new(RtmpConfig {
        stall_timeout: Duration::from_millis(300),
        ..config(TlsTrust::Platform)
    });
    let mut connection = connect(&short_stall, &server, "app").unwrap();
    let frame = annex_b_frame(true, 256 * 1024, 3);
    let started = Instant::now();
    let mut dts = 0;
    let error = loop {
        assert!(started.elapsed() < Duration::from_secs(20), "never stalled");
        if let Err(error) = connection.send(&video(dts, dts, true, frame.clone())) {
            break error;
        }
        dts += 33;
    };
    assert_eq!(error, PublishError::retryable(StreamFailure::Stalled));
    drop(connection);

    // With a long stall limit, an abort from another thread ends the
    // blocked send quickly.
    let long_stall = RtmpTransport::new(RtmpConfig {
        stall_timeout: Duration::from_secs(60),
        ..config(TlsTrust::Platform)
    });
    let abort = AbortSignal::new();
    let url = server.url("rtmp", "127.0.0.1", "app");
    let mut connection = long_stall
        .connect(
            &target(Protocol::Rtmp, &url, Some(KEY)),
            &h264_layout(false),
            &abort,
        )
        .unwrap();
    let remote = abort.clone();
    let aborter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        remote.abort();
        Instant::now()
    });
    let mut dts = 0;
    let error = loop {
        if let Err(error) = connection.send(&video(dts, dts, true, frame.clone())) {
            break error;
        }
        dts += 33;
    };
    let aborted_at = aborter.join().unwrap();
    let latency = aborted_at.elapsed();
    assert_eq!(error, PublishError::fatal(StreamFailure::ConnectionLost));
    assert!(
        latency < Duration::from_millis(250),
        "abort took {latency:?}"
    );
    eprintln!("abort latency of a blocked send: {latency:?}");
}

#[test]
fn hevc_uses_enhanced_rtmp() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = transport();
    let url = server.url("rtmp", "127.0.0.1", "app");
    let mut connection = transport
        .connect(
            &target(Protocol::Rtmp, &url, Some(KEY)),
            &hevc_layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    // AUD (type 35), then an IDR slice (type 19).
    let mut frame = vec![0, 0, 0, 1, 0x46, 0x01, 0x50, 0, 0, 0, 1, 0x26, 0x01];
    frame.extend_from_slice(&[0x77; 20]);
    connection.send(&hevc(0, true, frame)).unwrap();
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    let connect = session.command("connect").unwrap().amf();
    let object = &connect[2];
    assert_eq!(
        object.keys(),
        [
            "app",
            "type",
            "flashVer",
            "tcUrl",
            "fourCcList",
            "videoFourCcInfoMap"
        ]
    );
    assert_eq!(
        object.get("fourCcList"),
        Some(&Amf::Array(vec![Amf::Str("hvc1".into())]))
    );
    assert_eq!(
        object.get("videoFourCcInfoMap"),
        Some(&Amf::Obj(vec![("hvc1".into(), Amf::Num(2.0))]))
    );
    let metadata = session.command("@setDataFrame").unwrap().amf();
    assert_eq!(
        metadata[2].get("videocodecid").and_then(Amf::num),
        Some(f64::from(u32::from_be_bytes(*b"hvc1")))
    );
    assert_eq!(metadata[2].get("framerate").and_then(Amf::num), Some(60.0));
    assert!(metadata[2].get("audiocodecid").is_none());

    let media = session.media();
    assert_eq!(media.len(), 2);
    // SequenceStart: 0x80 | keyframe << 4 | 0, "hvc1", hvcC with
    // lengthSizeMinusOne = 3.
    let mut hvcc = vec![0_u8; 23];
    hvcc[0] = 1;
    hvcc[21] = 0x0F;
    let mut start = vec![0x90, b'h', b'v', b'c', b'1'];
    start.extend_from_slice(&hvcc);
    assert_eq!(media[0].payload, start);
    // CodedFramesX (no composition time): 0x80 | 1 << 4 | 3.
    let mut coded = vec![0x93, b'h', b'v', b'c', b'1', 0, 0, 0, 22, 0x26, 0x01];
    coded.extend_from_slice(&[0x77; 20]);
    assert_eq!(media[1].payload, coded);
}

#[test]
fn av1_uses_enhanced_rtmp_with_the_sequence_header_in_the_av1c() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let transport = transport();
    let url = server.url("rtmp", "127.0.0.1", "app");
    let mut connection = transport
        .connect(
            &target(Protocol::Rtmp, &url, Some(KEY)),
            &av1_layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    // A temporal unit: temporal delimiter (2), sequence header (1), frame (6).
    let sequence_header = obu(1, &[0x00, 0x00, 0x00, 0x0A, 0x0B]);
    let frame = obu(6, &[0x10, 0x20, 0x30]);
    let mut keyframe = obu(2, &[]);
    keyframe.extend_from_slice(&sequence_header);
    keyframe.extend_from_slice(&frame);
    let mut inter = obu(2, &[]);
    inter.extend_from_slice(&frame);
    connection.send(&av1(0, true, keyframe)).unwrap();
    connection.send(&av1(33, false, inter)).unwrap();
    connection.finish().unwrap();

    let sessions = server.wait_until(WAIT, ended);
    let session = &sessions[0];
    let connect = session.command("connect").unwrap().amf();
    assert_eq!(
        connect[2].get("fourCcList"),
        Some(&Amf::Array(vec![Amf::Str("av01".into())]))
    );
    let metadata = session.command("@setDataFrame").unwrap().amf();
    assert_eq!(
        metadata[2].get("videocodecid").and_then(Amf::num),
        Some(f64::from(u32::from_be_bytes(*b"av01")))
    );
    let media = session.media();
    let timestamps: Vec<u32> = media.iter().map(|m| m.timestamp).collect();
    assert_eq!(timestamps, [0, 0, 33]);
    // SequenceStart: the av1C followed by the keyframe's sequence header.
    let mut start = vec![0x90, b'a', b'v', b'0', b'1'];
    start.extend_from_slice(AV1C);
    start.extend_from_slice(&sequence_header);
    assert_eq!(media[0].payload, start);
    // CodedFrames without a composition time, temporal delimiters
    // stripped.
    let mut coded_key = vec![0x91, b'a', b'v', b'0', b'1'];
    coded_key.extend_from_slice(&sequence_header);
    coded_key.extend_from_slice(&frame);
    assert_eq!(media[1].payload, coded_key);
    let mut coded_inter = vec![0xA1, b'a', b'v', b'0', b'1'];
    coded_inter.extend_from_slice(&frame);
    assert_eq!(media[2].payload, coded_inter);
}
