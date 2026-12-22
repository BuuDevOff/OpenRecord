//! Publishing over SRT to a server on loopback (ADR-0312): what arrives,
//! encryption, lost packets, refusals, and reconnection through the
//! streaming service.

#[path = "support/aac.rs"]
mod aac;
#[path = "support/ffmpeg.rs"]
#[allow(dead_code)] // its RTMP listener is for the other tests
mod ffmpeg;
#[path = "support/h264.rs"]
mod h264;
#[path = "support/srt.rs"]
mod srt;
mod support;

use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::streaming::{
    AbortSignal, AudioTrackInfo, LinkStatus, NalFraming, PublishError, PublishTransport,
    StreamFailure, StreamLayout, StreamPacket, VideoTrackInfo,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{FrameRate, Timestamp};
use openrecord_streaming::{SrtConfig, SrtTransport};

use srt::{units, Behavior, SrtServer, Unit};
use support::{target, KEY};

const PASSPHRASE: &str = "a-test-passphrase";
const VIDEO: u16 = 0x100;
const AUDIO: u16 = 0x101;

fn transport() -> SrtTransport {
    SrtTransport::new(SrtConfig {
        connect_timeout: Duration::from_secs(5),
        // The longest latency below, and room for a slow machine.
        close_timeout: Duration::from_secs(12),
        ..SrtConfig::default()
    })
}

fn srt_target(url: &str, passphrase: Option<&str>) -> PublishTarget {
    let mut target = target(Protocol::Srt, url, Some(KEY));
    target.srt_passphrase = passphrase.map(Secret::new);
    target
}

fn layout() -> StreamLayout {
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
        audio: vec![AudioTrackInfo {
            codec: AudioCodec::Aac,
            sample_rate: aac::SAMPLE_RATE,
            channels: aac::CHANNELS,
            bitrate_kbps: 32,
            decoder_config: Bytes::from(aac::audio_specific_config()),
        }],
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

fn sound(index: u32) -> StreamPacket {
    let ticks = index * aac::SAMPLES_PER_FRAME;
    let time = Timestamp::new(i64::from(ticks), aac::SAMPLE_RATE);
    StreamPacket::audio(
        0,
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(aac::silent_frame()),
            pts: time,
            dts: time,
            is_keyframe: true,
        },
    )
}

/// `frames` pictures, each followed by the sound that starts before the
/// next one.
fn stream(frames: u32) -> Vec<StreamPacket> {
    let mut packets = Vec::new();
    let mut heard = 0;
    for index in 0..frames {
        packets.push(picture(index));
        while heard * aac::SAMPLES_PER_FRAME * 30 < (index + 1) * aac::SAMPLE_RATE {
            packets.push(sound(heard));
            heard += 1;
        }
    }
    packets
}

/// Picture `index` as the transport stream carries it: a delimiter for
/// any type of slice, and every unit behind a 4-byte start code.
fn carried(index: u32) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 1, 0x09, 0xF0];
    for unit in h264::access_unit(index, 30).nal_units {
        data.extend_from_slice(&[0, 0, 0, 1]);
        data.extend(unit);
    }
    data
}

fn of(units: &[Unit], pid: u16) -> Vec<&Unit> {
    units.iter().filter(|unit| unit.pid == pid).collect()
}

fn failure(target: &PublishTarget, transport: &SrtTransport) -> PublishError {
    transport
        .connect(target, &layout(), &AbortSignal::new())
        .unwrap_err()
}

#[test]
fn a_stream_arrives_whole_with_its_id_and_its_latency() {
    let server = SrtServer::start(vec![Behavior {
        stream_id: Some(KEY),
        ..Behavior::default()
    }]);
    let mut connection = transport()
        .connect(
            &srt_target(&format!("{}?latency=200", server.url()), None),
            &layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    let packets = stream(60);
    for packet in &packets {
        connection.send(packet).unwrap();
    }
    let sent = connection.bytes_sent();
    connection.finish().unwrap();

    let sessions = server.wait_until(Duration::from_secs(10), |s| s.iter().any(|s| s.ended));
    let session = &sessions[0];
    assert_eq!(session.stream_id.as_deref(), Some(KEY));
    assert!(!session.encrypted);
    assert_eq!(session.latency, Duration::from_millis(200));
    // On this side's clock, not the server's (an hour).
    assert!(session.called_at < Duration::from_secs(60));
    assert_eq!(session.media.len() as u64, sent);

    let units = units(&session.media);
    let video = of(&units, VIDEO);
    assert_eq!(video.len(), 60);
    for (unit, index) in video.iter().zip(0..) {
        assert_eq!(unit.data, carried(index), "picture {index}");
        assert_eq!(unit.random_access, index % 30 == 0);
        assert_eq!(unit.pts, 90_000 + u64::from(index) * 3_000);
    }
    let audio = of(&units, AUDIO);
    assert_eq!(audio.len(), packets.len() - 60);
    assert!(audio
        .iter()
        .all(|unit| unit.data[7..] == aac::silent_frame()[..]));
}

#[test]
fn a_passphrase_encrypts_the_stream_and_a_wrong_one_is_refused_for_good() {
    let server = SrtServer::start(vec![Behavior {
        passphrase: Some(PASSPHRASE),
        ..Behavior::default()
    }]);
    let transport = transport();
    let rejected = PublishError::fatal(StreamFailure::Rejected);
    assert_eq!(
        failure(
            &srt_target(&server.url(), Some("another-passphrase")),
            &transport
        ),
        rejected
    );
    assert_eq!(
        failure(&srt_target(&server.url(), None), &transport),
        rejected
    );

    for key_length in ["", "?pbkeylen=16", "?pbkeylen=32"] {
        let url = format!("{}{key_length}", server.url());
        let mut connection = transport
            .connect(
                &srt_target(&url, Some(PASSPHRASE)),
                &layout(),
                &AbortSignal::new(),
            )
            .unwrap();
        for index in 0..30 {
            connection.send(&picture(index)).unwrap();
        }
        connection.finish().unwrap();
    }
    let sessions = server.wait_until(Duration::from_secs(10), |s| {
        s.iter().filter(|s| s.ended).count() == 3
    });
    for session in &sessions {
        assert!(session.encrypted);
        assert_eq!(of(&units(&session.media), VIDEO).len(), 30);
    }
}

#[test]
fn an_unknown_stream_id_is_refused_for_good() {
    let server = SrtServer::start(vec![Behavior {
        stream_id: Some("someone else's"),
        ..Behavior::default()
    }]);
    assert_eq!(
        failure(&srt_target(&server.url(), None), &transport()),
        PublishError::fatal(StreamFailure::Rejected)
    );
    assert!(server.sessions().is_empty());
}

#[test]
fn lost_packets_are_sent_again() {
    let server = SrtServer::start(vec![Behavior {
        lose_one_in: Some(10),
        ..Behavior::default()
    }]);
    let mut connection = transport()
        .connect(
            // Room for a slow machine to ask again and be answered.
            &srt_target(&format!("{}?latency=4000", server.url()), None),
            &layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    for index in 0..90 {
        connection.send(&picture(index)).unwrap();
    }
    connection.finish().unwrap();
    let sessions = server.wait_until(Duration::from_secs(15), |s| s.iter().any(|s| s.ended));
    assert!(sessions[0].lost >= 5, "{} lost", sessions[0].lost);
    let units = units(&sessions[0].media);
    let video = of(&units, VIDEO);
    assert_eq!(video.len(), 90);
    for (unit, index) in video.iter().zip(0..) {
        assert_eq!(unit.data, carried(index));
    }
}

#[test]
fn a_server_that_is_not_there_can_be_tried_again() {
    // Bound to nothing: the port was free a moment ago.
    let closed = {
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        socket.local_addr().unwrap().port()
    };
    let quick = SrtTransport::new(SrtConfig {
        connect_timeout: Duration::from_millis(600),
        ..SrtConfig::default()
    });
    let error = failure(
        &srt_target(&format!("srt://127.0.0.1:{closed}"), None),
        &quick,
    );
    assert!(error.is_retryable());
    // Whether a refusal is reported at all is up to the system.
    assert!(matches!(
        error.failure,
        StreamFailure::ConnectionRefused | StreamFailure::TimedOut
    ));

    // One that hears and says nothing.
    let mute = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("srt://{}", mute.local_addr().unwrap());
    assert_eq!(
        failure(&srt_target(&url, None), &quick),
        PublishError::retryable(StreamFailure::TimedOut)
    );
}

#[test]
fn an_abort_ends_the_call_and_the_connection() {
    let mute = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let url = format!("srt://{}", mute.local_addr().unwrap());
    let abort = AbortSignal::new();
    let patient = SrtTransport::new(SrtConfig {
        connect_timeout: Duration::from_secs(60),
        ..SrtConfig::default()
    });
    let started = Instant::now();
    std::thread::scope(|scope| {
        let call = scope.spawn(|| {
            patient
                .connect(&srt_target(&url, None), &layout(), &abort)
                .map(|_| ())
        });
        // The first handshake packet: the call is under way.
        mute.recv_from(&mut [0; 2048]).unwrap();
        abort.abort();
        assert!(call.join().unwrap().is_err());
    });
    assert!(started.elapsed() < Duration::from_secs(30));

    // Dropped live, as after an abort: the server is told.
    let server = SrtServer::start(vec![Behavior::default()]);
    let mut connection = transport()
        .connect(
            &srt_target(&server.url(), None),
            &layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    connection.send(&picture(0)).unwrap();
    drop(connection);
    // Rather than left to find out.
    server.wait_until(Duration::from_secs(20), |s| s[0].goodbye);
}

#[test]
fn a_server_that_goes_silent_is_noticed() {
    let server = SrtServer::start(vec![Behavior {
        silent_after: Some(10_000),
        ..Behavior::default()
    }]);
    let mut connection = transport()
        .connect(
            &srt_target(&server.url(), None),
            &layout(),
            &AbortSignal::new(),
        )
        .unwrap();
    let error = (0..100_000)
        .find_map(|index| connection.send(&picture(index)).err())
        .expect("the connection ends");
    assert!(error.is_retryable());
    assert!(matches!(
        error.failure,
        StreamFailure::Stalled | StreamFailure::ConnectionLost
    ));
}

#[test]
fn the_service_connects_again_after_the_server_hangs_up() {
    let server = SrtServer::start(vec![
        Behavior {
            close_after: Some(20_000),
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let service = StreamingService::new(
        Arc::new(transport()),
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
    let target = srt_target(&server.url(), None);
    let session = service
        .start(vec![(target.destination, Ok(target))], layout())
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut index = 0;
    while server.sessions().len() < 2
        || !matches!(session.statuses()[0].status, LinkStatus::Live { .. })
        || server.sessions()[1].media.len() < 20_000
    {
        session.push(picture(index));
        index += 1;
        assert!(Instant::now() < deadline, "{:?}", session.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
    let report = session.stop();
    let status = report.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.reconnects, 1);
    assert!(status.counters.bytes_sent >= 40_000);
    let sessions = server.wait_until(Duration::from_secs(10), |s| s[1].ended);
    // The second one starts where a decoder can.
    let second = units(&sessions[1].media);
    assert!(of(&second, VIDEO)[0].random_access);
}

/// A folder of its own under the system's temporary one.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("openrecord-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether the installed ffmpeg was built with libsrt.
fn ffmpeg_has_srt() -> bool {
    std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-protocols"])
        .output()
        .is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.trim() == "srt")
        })
}

/// The reference implementation as the server: ffmpeg over libsrt, with
/// a passphrase, writes a file every picture of which decodes. For longer
/// than the three seconds libsrt gives a caller to confirm its key.
#[test]
fn libsrt_receives_an_encrypted_stream_that_decodes() {
    const TEST: &str = "libsrt_receives_an_encrypted_stream_that_decodes";
    const FRAMES: u32 = 150;
    if !ffmpeg::available(TEST) {
        return;
    }
    if !ffmpeg_has_srt() {
        println!("SKIPPED {TEST}: this ffmpeg has no SRT");
        return;
    }
    let scratch = Scratch::new("srt-libsrt");
    let output = scratch.0.join("received.mkv");
    let port = {
        let socket = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        socket.local_addr().unwrap().port()
    };
    let mut receiver = ffmpeg::Receiver::spawn_input(
        &[
            "-f",
            "mpegts",
            "-i",
            &format!("srt://127.0.0.1:{port}?mode=listener&passphrase={PASSPHRASE}&pbkeylen=32"),
        ],
        &output,
        &["-map", "0"],
    );
    let target = srt_target(
        &format!("srt://127.0.0.1:{port}?latency=2000"),
        Some(PASSPHRASE),
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut connection = loop {
        match transport().connect(&target, &layout(), &AbortSignal::new()) {
            Ok(connection) => break connection,
            Err(error) => {
                receiver.assert_running();
                assert!(Instant::now() < deadline, "{error}");
            }
        }
    };
    let packets = stream(FRAMES);
    let started = Instant::now();
    for packet in &packets {
        // At their own pace, as an encoder hands them out.
        let nanos = packet.packet.dts.as_nanos().unwrap();
        let due = started + Duration::from_nanos(u64::try_from(nanos).unwrap());
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        if let Err(error) = connection.send(packet) {
            let (status, stderr) = receiver.wait(Duration::from_secs(10));
            panic!("{error}; ffmpeg: {status}\n{stderr}");
        }
    }
    connection.finish().unwrap();
    let (status, stderr) = receiver.wait(Duration::from_secs(30));
    println!("ffmpeg: {status}\n{stderr}");
    let probe = ffmpeg::probe(&output);
    assert_eq!(probe.stderr, "", "every frame decodes");
    let video = ffmpeg::stream(&probe.report, "video");
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["width"], h264::WIDTH);
    assert_eq!(video["nb_read_frames"], FRAMES.to_string());
    let audio = ffmpeg::stream(&probe.report, "audio");
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["sample_rate"], aac::SAMPLE_RATE.to_string());
    let heard = ffmpeg::number(&audio["nb_read_frames"]).unwrap();
    let sent = packets.len() - usize::try_from(FRAMES).unwrap();
    assert!(
        heard + 1.0 >= f64::from(u32::try_from(sent).unwrap()),
        "{heard} of {sent} audio frames"
    );
}

/// Neither the stream ID nor the passphrase shows in what a connection
/// prints of itself.
#[test]
fn a_connection_prints_no_secret() {
    let server = SrtServer::start(vec![Behavior {
        passphrase: Some(PASSPHRASE),
        ..Behavior::default()
    }]);
    let target = srt_target(&server.url(), Some(PASSPHRASE));
    let connection = transport()
        .connect(&target, &layout(), &AbortSignal::new())
        .unwrap();
    for text in [format!("{connection:?}"), format!("{target:?}")] {
        assert!(!text.contains(KEY), "{text}");
        assert!(!text.contains(PASSPHRASE), "{text}");
    }
}
