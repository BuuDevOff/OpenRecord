//! End to end against a real RTMP receiver (ADR-0023): `ffmpeg -listen 1`
//! on loopback receives what `StreamingService` and `RtmpTransport`
//! publish and copies it to a Matroska file, and ffprobe decodes every
//! frame of that file.
//!
//! - H.264 Constrained Baseline generated in test code (I_PCM keyframes,
//!   P_Skip frames) plus silent AAC-LC, over legacy FLV tags: the path
//!   real ingests use.
//! - AV1 from rav1e over Enhanced RTMP: the only check of the enhanced
//!   tags against a real demuxer.
//! - H.264 with two silent AAC tracks to a Twitch destination: the second
//!   track as Enhanced RTMP multitrack audio (ADR-0181), against FFmpeg's
//!   FLV demuxer. Only FFmpeg 9.1 was seen reading it, so older versions
//!   are skipped.
//!
//! The ffmpeg tests need `ffmpeg` and `ffprobe`. They are mandatory when
//! `OPENRECORD_REQUIRE_FFMPEG=1` (the Linux CI job), print a SKIPPED line
//! when it is `0` (the other CI jobs), and otherwise run only where both
//! tools are installed (`support/ffmpeg.rs`). The same streams are also
//! published, everywhere, to the in-process fake server, which checks
//! every byte the receiver gets: a failure on CI then tells the sender
//! from the receiver.
#![allow(clippy::cast_precision_loss)]

mod support;

#[path = "support/aac.rs"]
mod aac;
#[path = "support/ffmpeg.rs"]
mod ffmpeg;
#[path = "support/h264.rs"]
mod h264;

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, EncoderError, GopConfig, LatencyMode, PacketFraming, QualityPreset,
    RateControlMode, VideoCodec, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::ports::streaming::{
    AudioTrackInfo, LinkStatus, NalFraming, StreamLayout, StreamPacket, Track, VideoTrackInfo,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_application::services::streaming::{
    FixedJitter, StreamReport, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_encoding::Rav1eVideoEncoder;
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{config, KEY};

/// H.264 pictures sent: two seconds at 30 fps.
const H264_FRAMES: u32 = 60;
/// A keyframe every second.
const H264_GOP: u32 = 30;
/// AV1 pictures sent: one second at 30 fps.
const AV1_FRAMES: u32 = 30;
const AV1_WIDTH: u32 = 160;
const AV1_HEIGHT: u32 = 90;

/// A packet and when it is due, counted from the first one.
#[derive(Debug, Clone)]
struct Timed {
    at: Duration,
    packet: StreamPacket,
}

/// `ticks / time_base_hz` seconds, as a duration.
fn at(ticks: u32, time_base_hz: u32) -> Duration {
    Duration::from_nanos(u64::from(ticks) * 1_000_000_000 / u64::from(time_base_hz))
}

/// Milliseconds of `ticks / time_base_hz` seconds, rounded to the
/// nearest (no value of these streams falls on a half).
fn millis(ticks: u32, time_base_hz: u32) -> u32 {
    let (ticks, hz) = (u64::from(ticks), u64::from(time_base_hz));
    u32::try_from((ticks * 2_000 + hz) / (2 * hz)).unwrap()
}

fn video_packet(codec: VideoCodec, index: u32, keyframe: bool, data: Vec<u8>) -> Timed {
    let timestamp = Timestamp::new(i64::from(index), 30);
    Timed {
        at: at(index, 30),
        packet: StreamPacket::video(EncodedPacket {
            video_codec: Some(codec),
            framing: if codec == VideoCodec::Av1 {
                PacketFraming::Obu
            } else {
                PacketFraming::AnnexB
            },
            data: Bytes::from(data),
            pts: timestamp,
            dts: timestamp,
            is_keyframe: keyframe,
        }),
    }
}

// ---------------------------------------------------------------------------
// The streams
// ---------------------------------------------------------------------------

fn h264_aac_layout() -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: h264::WIDTH,
            height: h264::HEIGHT,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: None,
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

/// Audio frames that start before the last video frame ends.
fn audio_frames() -> u32 {
    let video_end_ticks = H264_FRAMES * aac::SAMPLE_RATE / 30;
    video_end_ticks.div_ceil(aac::SAMPLES_PER_FRAME)
}

/// Two seconds of H.264 (keyframes at 0 and 1 s) and silent AAC, in
/// presentation order, video first at equal times.
fn h264_aac_packets() -> Vec<Timed> {
    let mut packets: Vec<Timed> = (0..H264_FRAMES)
        .map(|index| {
            let unit = h264::access_unit(index, H264_GOP);
            video_packet(VideoCodec::H264, index, unit.keyframe, unit.annex_b)
        })
        .collect();
    for frame in 0..audio_frames() {
        let ticks = frame * aac::SAMPLES_PER_FRAME;
        let timestamp = Timestamp::new(i64::from(ticks), aac::SAMPLE_RATE);
        packets.push(Timed {
            at: at(ticks, aac::SAMPLE_RATE),
            packet: StreamPacket::audio(
                0,
                EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: Bytes::from(aac::silent_frame()),
                    pts: timestamp,
                    dts: timestamp,
                    is_keyframe: true,
                },
            ),
        });
    }
    packets.sort_by_key(|timed| (timed.at, timed.packet.track != Track::Video));
    packets
}

/// A moving ramp with a bright square, in I420 (as the workspace AV1
/// file test draws it).
fn av1_input(index: u32) -> VideoFrame {
    let (w, h) = (AV1_WIDTH as usize, AV1_HEIGHT as usize);
    let shift = index as usize * 4;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 200 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: AV1_WIDTH,
        height: AV1_HEIGHT,
        stride: AV1_WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(i64::from(index)),
    }
}

/// One second of rav1e AV1 and its layout, whose `av1C` has no
/// `configOBUs` (the client appends the sequence header).
fn av1_stream() -> (StreamLayout, Vec<Timed>) {
    let mut encoder = Rav1eVideoEncoder::new(VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: AV1_WIDTH,
        height: AV1_HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 32 },
        gop: GopConfig {
            keyframe_interval_frames: 30,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::UltraFast,
        latency: LatencyMode::LowLatency,
    })
    .expect("rav1e opens");
    let mut frames = Vec::new();
    for index in 0..AV1_FRAMES {
        let input = av1_input(index);
        loop {
            match encoder.feed(&input) {
                Ok(()) => break,
                Err(EncoderError::EncoderBusy) => encoder.drain(&mut frames).unwrap(),
                Err(error) => panic!("encode failed: {error}"),
            }
        }
        encoder.drain(&mut frames).unwrap();
    }
    encoder.flush(&mut frames).unwrap();
    assert_eq!(frames.len(), AV1_FRAMES as usize);
    let layout = StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::Av1,
            width: AV1_WIDTH,
            height: AV1_HEIGHT,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: None,
            decoder_config: encoder.codec_config().expect("an av1C record"),
            nal_framing: NalFraming::LengthPrefixed,
        },
        audio: Vec::new(),
    };
    let packets = frames
        .into_iter()
        .zip(0..)
        .map(|(packet, index)| Timed {
            at: at(index, 30),
            packet: StreamPacket::video(packet),
        })
        .collect();
    (layout, packets)
}

// ---------------------------------------------------------------------------
// Publishing
// ---------------------------------------------------------------------------

/// Publish `packets` in real time to `server_url` + `key` through the
/// service, then stop gracefully (FCUnpublish, deleteStream, close).
/// `check` runs while waiting for the destination to go live.
fn publish(
    server_url: String,
    key: &str,
    layout: StreamLayout,
    packets: &[Timed],
    check: &mut dyn FnMut(),
) -> StreamReport {
    publish_to(
        PlatformId::custom(),
        server_url,
        key,
        layout,
        packets,
        check,
    )
}

/// [`publish`] to a destination of `platform`.
fn publish_to(
    platform: PlatformId,
    server_url: String,
    key: &str,
    layout: StreamLayout,
    packets: &[Timed],
    check: &mut dyn FnMut(),
) -> StreamReport {
    let service = StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            // The receiver may still be starting. A refused attempt never
            // reaches ffmpeg, so it does not use its single accept: retry
            // every 50 ms, then up to every 500 ms, for about 24 s.
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(500),
                max_attempts: 50,
            },
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)));
    let destination = DestinationId::from_raw(1);
    let target = PublishTarget {
        destination,
        platform,
        protocol: Protocol::Rtmp,
        server_url,
        stream_key: Some(Secret::new(key)),
        srt_passphrase: None,
    };
    let session = service
        .start(vec![(destination, Ok(target))], layout)
        .expect("the stream starts");

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match session.statuses()[0].status {
            LinkStatus::Live { .. } => break,
            LinkStatus::Failed { reason } => panic!("the destination failed: {reason}"),
            _ => {}
        }
        check();
        assert!(
            Instant::now() < deadline,
            "not live after 20 s: {:?}",
            session.statuses()
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let started = Instant::now();
    for timed in packets {
        if let Some(wait) = (started + timed.at).checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        session.push(timed.packet.clone());
    }
    let report = session.stop();
    let status = report.destinations[0];
    assert_eq!(status.status, LinkStatus::Stopped, "{report:?}");
    let counters = status.counters;
    assert_eq!(counters.dropped_frames(), 0, "{counters:?}");
    assert_eq!(counters.dropped_audio, 0, "{counters:?}");
    assert_eq!(counters.discarded_offline, 0, "{counters:?}");
    assert_eq!(counters.rejected, 0, "{counters:?}");
    report
}

fn count(packets: &[Timed], video: bool) -> u64 {
    let matching = packets
        .iter()
        .filter(|timed| (timed.packet.track == Track::Video) == video)
        .count();
    u64::try_from(matching).unwrap()
}

/// Media messages that carry coded frames, not sequence headers.
fn coded(session: &Session, type_id: u8) -> Vec<&Message> {
    session
        .of_type(type_id)
        .into_iter()
        .filter(|message| match type_id {
            // Enhanced RTMP: the packet type is the low nibble.
            9 if message.payload[0] & 0x80 != 0 => message.payload[0] & 0x0F != 0,
            _ => message.payload[1] == 1,
        })
        .collect()
}

fn assert_full_session(session: &Session) {
    let names = session.command_names();
    assert_eq!(
        names[..6],
        [
            "connect",
            "releaseStream",
            "FCPublish",
            "createStream",
            "publish",
            "@setDataFrame"
        ]
    );
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
    assert!(session.client_closed, "the client closed the connection");
}

// ---------------------------------------------------------------------------
// Everywhere: the fake server checks what a receiver gets
// ---------------------------------------------------------------------------

#[test]
fn the_h264_and_aac_test_stream_reaches_a_fake_server_byte_for_byte() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let packets = h264_aac_packets();
    assert_eq!(count(&packets, true), u64::from(H264_FRAMES));
    assert_eq!(count(&packets, false), 94, "2 s of 1024-sample frames");
    let report = publish(
        server.url("rtmp", "127.0.0.1", "live"),
        KEY,
        h264_aac_layout(),
        &packets,
        &mut || {},
    );
    let counters = report.destinations[0].counters;
    assert_eq!(counters.video_frames_sent, count(&packets, true));
    assert_eq!(counters.audio_packets_sent, count(&packets, false));

    let sessions = server.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    let session = &sessions[0];
    assert_full_session(session);

    // Sequence headers first: the avcC as generated, the AudioSpecificConfig.
    let video = session.of_type(9);
    let mut avc_header = vec![0x17, 0, 0, 0, 0];
    avc_header.extend(h264::avcc());
    assert_eq!(video[0].payload, avc_header);
    assert_eq!(video[0].timestamp, 0);
    let audio = session.of_type(8);
    assert_eq!(audio[0].payload, [0xAF, 0, 0x11, 0x88]);

    // Every picture: AVC NALU tags of 4-byte length-prefixed NAL units
    // without the access unit delimiter, composition time 0.
    let pictures = coded(session, 9);
    assert_eq!(pictures.len(), H264_FRAMES as usize);
    for (index, message) in (0..).zip(&pictures) {
        let unit = h264::access_unit(index, H264_GOP);
        let mut body = vec![if unit.keyframe { 0x17 } else { 0x27 }, 1, 0, 0, 0];
        for nal in &unit.nal_units {
            body.extend_from_slice(&u32::try_from(nal.len()).unwrap().to_be_bytes());
            body.extend_from_slice(nal);
        }
        assert_eq!(message.payload, body, "picture {index}");
        assert_eq!(message.timestamp, millis(index, 30), "picture {index}");
    }
    let frames = coded(session, 8);
    assert_eq!(frames.len(), 94);
    for (frame, message) in (0..).zip(&frames) {
        assert_eq!(message.payload, [0xAF, 1, 0x01, 0x40, 0x20, 0x07]);
        assert_eq!(
            message.timestamp,
            millis(frame * aac::SAMPLES_PER_FRAME, aac::SAMPLE_RATE),
            "audio frame {frame}"
        );
    }
}

#[test]
fn rav1e_av1_reaches_a_fake_server_over_enhanced_rtmp() {
    let (layout, packets) = av1_stream();
    let av1c = layout.video.decoder_config.clone();
    assert_eq!(av1c.len(), 4, "rav1e reports no configOBUs");
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let report = publish(
        server.url("rtmp", "127.0.0.1", "live"),
        KEY,
        layout,
        &packets,
        &mut || {},
    );
    assert_eq!(
        report.destinations[0].counters.video_frames_sent,
        u64::from(AV1_FRAMES)
    );

    let sessions = server.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    let session = &sessions[0];
    assert_full_session(session);
    let video = session.of_type(9);
    // SequenceStart of a keyframe, FourCC av01, the av1C, then the
    // sequence header OBU (type 1) taken from the first keyframe.
    let start = &video[0].payload;
    assert_eq!(start[..5], [0x90, b'a', b'v', b'0', b'1']);
    assert_eq!(start[5..9], av1c[..]);
    assert_eq!((start[9] >> 3) & 0x0F, 1, "a sequence header OBU follows");
    let frames = coded(session, 9);
    assert_eq!(frames.len(), AV1_FRAMES as usize);
    assert_eq!(frames[0].payload[..5], [0x91, b'a', b'v', b'0', b'1']);
    for (index, message) in (0..).zip(&frames) {
        assert_eq!(message.payload[0] & 0x0F, 1, "CodedFrames, no time field");
        assert_ne!(
            (message.payload[5] >> 3) & 0x0F,
            2,
            "temporal delimiters are stripped"
        );
        assert_eq!(message.timestamp, millis(index, 30), "picture {index}");
    }
}

// ---------------------------------------------------------------------------
// Where ffmpeg exists (Linux CI): a real receiver and decoder
// ---------------------------------------------------------------------------

/// A loopback port nothing listens on right now. ffmpeg binds it next;
/// the race with another process is accepted.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A stream name of letters and digits only, so ffmpeg splits its URL as
/// the client does.
fn random_key() -> String {
    let seed = (
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default(),
    );
    format!("e2e{:016x}", RandomState::new().hash_one(seed))
}

/// A fresh output path under the build's test directory (which CI
/// caches, so a file of an earlier run is removed first).
fn output(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("cannot remove {}: {error}", path.display()),
    }
    path
}

/// Run ffmpeg as the receiver of `packets`, wait for it to write
/// `file`, and return what ffprobe decodes in it.
fn receive(file: &str, layout: StreamLayout, packets: &[Timed]) -> (StreamReport, ffmpeg::Probe) {
    receive_from(PlatformId::custom(), file, layout, packets)
}

/// [`receive`] from a destination of `platform`, keeping every stream
/// ffmpeg receives.
fn receive_from(
    platform: PlatformId,
    file: &str,
    layout: StreamLayout,
    packets: &[Timed],
) -> (StreamReport, ffmpeg::Probe) {
    let port = free_port();
    let key = random_key();
    let path = output(file);
    let url = format!("rtmp://127.0.0.1:{port}/live/{key}");
    let mut receiver = if platform == PlatformId::custom() {
        ffmpeg::Receiver::listen(&url, &path)
    } else {
        ffmpeg::Receiver::listen_every_stream(&url, &path)
    };
    let report = publish_to(
        platform,
        format!("rtmp://127.0.0.1:{port}/live"),
        &key,
        layout,
        packets,
        &mut || receiver.assert_running(),
    );
    println!("sent: {:?}", report.destinations[0].counters);
    let (status, stderr) = receiver.wait(Duration::from_secs(30));
    println!("ffmpeg exited with {status}; its warnings and errors:\n{stderr}");
    // ffmpeg's listen mode warns when the connect app, the published
    // stream name or the handshake's C2 do not match what it expects.
    for warning in [
        "App field don't match up",
        "Unexpected stream",
        "Erroneous C2",
    ] {
        assert!(!stderr.contains(warning), "ffmpeg warned: {stderr}");
    }
    assert!(path.exists(), "ffmpeg wrote no file: {stderr}");
    let probe = ffmpeg::probe(&path);
    println!("ffprobe: {}", probe.report);
    assert!(
        probe.stderr.trim().is_empty(),
        "ffprobe reported errors while decoding: {}",
        probe.stderr
    );
    (report, probe)
}

fn assert_duration(report: &serde_json::Value, seconds: f64) {
    let duration = ffmpeg::number(&report["format"]["duration"]).expect("a duration");
    assert!(
        (duration - seconds).abs() < 0.15,
        "duration {duration} s, expected about {seconds} s"
    );
}

#[test]
fn h264_and_aac_published_to_ffmpeg_decode_frame_for_frame() {
    if !ffmpeg::available("h264_and_aac_published_to_ffmpeg_decode_frame_for_frame") {
        return;
    }
    let packets = h264_aac_packets();
    let (report, probe) = receive("rtmp_e2e_h264_aac.mkv", h264_aac_layout(), &packets);
    let sent = report.destinations[0].counters;
    assert_eq!(sent.video_frames_sent, u64::from(H264_FRAMES));

    let video = ffmpeg::stream(&probe.report, "video");
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(
        ffmpeg::number(&video["width"]),
        Some(f64::from(h264::WIDTH))
    );
    assert_eq!(
        ffmpeg::number(&video["height"]),
        Some(f64::from(h264::HEIGHT))
    );
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(
        ffmpeg::number(&video["nb_read_frames"]),
        Some(f64::from(H264_FRAMES)),
        "every picture decodes"
    );

    let audio = ffmpeg::stream(&probe.report, "audio");
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(
        ffmpeg::number(&audio["sample_rate"]),
        Some(f64::from(aac::SAMPLE_RATE))
    );
    assert_eq!(
        ffmpeg::number(&audio["channels"]),
        Some(f64::from(aac::CHANNELS))
    );
    let decoded = ffmpeg::number(&audio["nb_read_frames"]).expect("an audio frame count");
    assert!(
        decoded >= (sent.audio_packets_sent - 1) as f64,
        "{decoded} of {} audio frames decoded",
        sent.audio_packets_sent
    );
    assert_duration(&probe.report, 2.0);
}

#[test]
fn av1_published_to_ffmpeg_over_enhanced_rtmp_decodes_frame_for_frame() {
    if !ffmpeg::available("av1_published_to_ffmpeg_over_enhanced_rtmp_decodes_frame_for_frame") {
        return;
    }
    let (layout, packets) = av1_stream();
    let (report, probe) = receive("rtmp_e2e_av1.mkv", layout, &packets);
    assert_eq!(
        report.destinations[0].counters.video_frames_sent,
        u64::from(AV1_FRAMES)
    );
    let video = ffmpeg::stream(&probe.report, "video");
    assert_eq!(video["codec_name"], "av1");
    assert_eq!(ffmpeg::number(&video["width"]), Some(f64::from(AV1_WIDTH)));
    assert_eq!(
        ffmpeg::number(&video["height"]),
        Some(f64::from(AV1_HEIGHT))
    );
    assert_eq!(
        ffmpeg::number(&video["nb_read_frames"]),
        Some(f64::from(AV1_FRAMES)),
        "every picture decodes"
    );
    assert_eq!(
        probe.report["streams"].as_array().map(Vec::len),
        Some(1),
        "video only"
    );
    assert_duration(&probe.report, 1.0);
}

/// The oldest ffmpeg seen reading Enhanced RTMP multitrack audio.
const MULTITRACK_FFMPEG: (u32, u32) = (9, 1);

/// The second track of the multitrack test: silent AAC-LC at 44.1 kHz,
/// told apart from the first (48 kHz) by its sample rate.
const SECOND_SAMPLE_RATE: u32 = 44_100;

/// AAC-LC, 44.1 kHz (index 4), mono: the record FFmpeg 9.1 wrote for
/// the second track of its own two-track FLV file.
const SECOND_AUDIO_SPECIFIC_CONFIG: [u8; 2] = [0x12, 0x08];

/// [`h264_aac_packets`] with a second silent AAC track at 44.1 kHz, and
/// its layout.
fn two_track_stream() -> (StreamLayout, Vec<Timed>) {
    let mut layout = h264_aac_layout();
    layout.audio.push(AudioTrackInfo {
        codec: AudioCodec::Aac,
        sample_rate: SECOND_SAMPLE_RATE,
        channels: aac::CHANNELS,
        bitrate_kbps: 32,
        decoder_config: Bytes::from_static(&SECOND_AUDIO_SPECIFIC_CONFIG),
    });
    let mut packets = h264_aac_packets();
    let video_end_ticks = H264_FRAMES * SECOND_SAMPLE_RATE / 30;
    for frame in 0..video_end_ticks.div_ceil(aac::SAMPLES_PER_FRAME) {
        let ticks = frame * aac::SAMPLES_PER_FRAME;
        let timestamp = Timestamp::new(i64::from(ticks), SECOND_SAMPLE_RATE);
        packets.push(Timed {
            at: at(ticks, SECOND_SAMPLE_RATE),
            packet: StreamPacket::audio(
                1,
                EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: Bytes::from(aac::silent_frame()),
                    pts: timestamp,
                    dts: timestamp,
                    is_keyframe: true,
                },
            ),
        });
    }
    packets.sort_by_key(|timed| (timed.at, timed.packet.track != Track::Video));
    (layout, packets)
}

#[test]
fn two_aac_tracks_published_to_ffmpeg_as_multitrack_audio_decode_on_their_own() {
    let test = "two_aac_tracks_published_to_ffmpeg_as_multitrack_audio_decode_on_their_own";
    if !ffmpeg::available(test) {
        return;
    }
    // FFmpeg 9.1's FLV demuxer was seen reading Enhanced RTMP
    // multitrack audio (ADR-0181). Which release added it was not
    // checked, so older ones are skipped rather than failed.
    match ffmpeg::version() {
        Some(version) if version >= MULTITRACK_FFMPEG => {}
        other => {
            println!(
                "SKIPPED {test}: ffmpeg {other:?} is older than {MULTITRACK_FFMPEG:?}, \
                 the first version seen reading multitrack FLV audio"
            );
            return;
        }
    }
    let (layout, packets) = two_track_stream();
    let first = u64::from(audio_frames());
    let second = count(&packets, false) - first;
    assert_eq!((first, second), (94, 87), "2 s of 1024-sample frames each");
    let (report, probe) = receive_from(
        PlatformId::new("twitch"),
        "rtmp_e2e_multitrack_aac.mkv",
        layout,
        &packets,
    );
    let sent = report.destinations[0].counters;
    assert_eq!(sent.video_frames_sent, u64::from(H264_FRAMES));
    assert_eq!(sent.audio_packets_sent, first + second);

    let video = ffmpeg::stream(&probe.report, "video");
    assert_eq!(
        ffmpeg::number(&video["nb_read_frames"]),
        Some(f64::from(H264_FRAMES)),
        "every picture decodes"
    );
    // One audio stream per track, each with its own sample rate and
    // (but for the last, which may be cut) every frame of its track.
    let audio = ffmpeg::streams(&probe.report, "audio");
    assert_eq!(audio.len(), 2, "two audio streams in {}", probe.report);
    for (rate, frames) in [(aac::SAMPLE_RATE, first), (SECOND_SAMPLE_RATE, second)] {
        let track = audio
            .iter()
            .find(|stream| ffmpeg::number(&stream["sample_rate"]) == Some(f64::from(rate)))
            .unwrap_or_else(|| panic!("no {rate} Hz stream in {}", probe.report));
        assert_eq!(track["codec_name"], "aac");
        assert_eq!(
            ffmpeg::number(&track["channels"]),
            Some(f64::from(aac::CHANNELS))
        );
        let decoded = ffmpeg::number(&track["nb_read_frames"]).expect("an audio frame count");
        assert!(
            decoded >= (frames - 1) as f64,
            "{decoded} of {frames} frames of the {rate} Hz track decoded"
        );
    }
    assert_duration(&probe.report, 2.0);
}
