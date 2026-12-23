//! Enhanced RTMP multitrack audio against the in-process fake server
//! (ADR-0181): a loopback receiver parses every audio message back into
//! its track id, its kind and its timestamp.
//!
//! The receiver's parser is written from the layouts listed in ADR-0181,
//! not from the sender's code: a legacy AAC tag (`0xAF`) is track 0; an
//! Enhanced RTMP multitrack tag (`0x95`, one track, FourCC `mp4a`) names
//! its track. Anything else fails the test.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{
    AbortSignal, LinkStatus, PublishConnection, PublishTransport, StreamLayout, StreamPacket,
    StreamStatusPort, Track,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::streaming::{
    AudioSelection, FixedJitter, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Amf, Behavior, FakeRtmp, Message, Session};
use support::{
    annex_b_frame, audio, config, h264_layout, target, video, AUDIO_SPECIFIC_CONFIG, KEY,
};

const WAIT: Duration = Duration::from_secs(10);

/// AAC-LC, 44.1 kHz, stereo: the second track's configuration, so the
/// two sequence headers differ.
const SECOND_CONFIG: &[u8] = &[0x12, 0x10];

/// What an audio message carries.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// The `AudioSpecificConfig`.
    Config(Vec<u8>),
    /// One raw AAC frame.
    Frame(Vec<u8>),
}

/// One audio message, parsed back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Received {
    track: u8,
    timestamp: u32,
    kind: Kind,
}

/// Parse one audio message body: a legacy AAC tag is track 0; an
/// Enhanced RTMP multitrack tag names its track.
fn parse_audio(message: &Message) -> Received {
    let body = &message.payload;
    let (track, packet_type, data) = match body.first() {
        // SoundFormat 10 (AAC), 44 kHz, 16-bit, stereo; AACPacketType.
        Some(0xAF) => (0, body[1], &body[2..]),
        // SoundFormat 9 (ExHeader), AudioPacketType 5 (Multitrack).
        Some(0x95) => {
            let multitrack_type = body[1] >> 4;
            assert_eq!(multitrack_type, 0, "OneTrack expected: {body:02X?}");
            assert_eq!(&body[2..6], b"mp4a", "FourCC: {body:02X?}");
            (body[6], body[1] & 0x0F, &body[7..])
        }
        _ => panic!("not an AAC tag: {body:02X?}"),
    };
    let kind = match packet_type {
        0 => Kind::Config(data.to_vec()),
        1 => Kind::Frame(data.to_vec()),
        other => panic!("audio packet type {other}: {body:02X?}"),
    };
    Received {
        track,
        timestamp: message.timestamp,
        kind,
    }
}

/// Every audio message of `session`, in order, checked to travel on the
/// audio chunk stream of the published stream.
fn received_audio(session: &Session) -> Vec<Received> {
    session
        .of_type(8)
        .into_iter()
        .map(|message| {
            assert_eq!((message.csid, message.stream_id), (4, 1), "{message:?}");
            parse_audio(message)
        })
        .collect()
}

/// [`h264_layout`] with a second AAC track.
fn two_track_layout() -> StreamLayout {
    let mut layout = h264_layout(true);
    let mut second = layout.audio[0].clone();
    second.channels = 2;
    second.sample_rate = 44_100;
    second.bitrate_kbps = 128;
    second.decoder_config = Bytes::from_static(SECOND_CONFIG);
    layout.audio.push(second);
    layout
}

fn twitch(url: &str) -> PublishTarget {
    let mut target = target(Protocol::Rtmp, url, Some(KEY));
    target.platform = PlatformId::new("twitch");
    target
}

/// Audio on both tracks before the first keyframe, then a keyframe at
/// 1000 ms and a frame of each track around each video frame, and a
/// packet of a track the layout lacks.
fn two_track_packets() -> Vec<StreamPacket> {
    vec![
        audio(0, 0, vec![0x20; 8]),
        audio(1, 0, vec![0x30; 8]),
        video(1_000, 1_000, true, annex_b_frame(true, 2_000, 0xAB)),
        audio(0, 1_010, vec![0x21; 300]),
        audio(1, 1_012, vec![0x31; 200]),
        video(1_033, 1_066, false, annex_b_frame(false, 500, 0x22)),
        audio(0, 1_031, vec![0x22; 280]),
        audio(1, 1_033, vec![0x32; 190]),
        audio(2, 1_040, vec![0x40; 50]),
    ]
}

fn publish(
    target: &PublishTarget,
    layout: &StreamLayout,
    packets: &[StreamPacket],
) -> Box<dyn PublishConnection> {
    let transport = RtmpTransport::new(config(TlsTrust::Platform));
    let mut connection = transport
        .connect(target, layout, &AbortSignal::new())
        .unwrap();
    for packet in packets {
        connection.send(packet).unwrap();
    }
    connection
}

fn ended(count: usize) -> impl Fn(&[Session]) -> bool {
    move |sessions| sessions.len() >= count && sessions.iter().all(|session| session.ended)
}

fn frame(track: u8, timestamp: u32, fill: u8, size: usize) -> Received {
    Received {
        track,
        timestamp,
        kind: Kind::Frame(vec![fill; size]),
    }
}

fn config_of(track: u8, bytes: &[u8]) -> Received {
    Received {
        track,
        timestamp: 0,
        kind: Kind::Config(bytes.to_vec()),
    }
}

#[test]
fn twitch_receives_every_track_with_its_id_and_timestamps() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let url = server.url("rtmp", "127.0.0.1", "app/");
    let connection = publish(&twitch(&url), &two_track_layout(), &two_track_packets());
    connection.finish().unwrap();
    let sessions = server.wait_until(WAIT, ended(1));
    let session = &sessions[0];

    // Both sequence headers at 0, then each frame of each track at its
    // own time from the first keyframe; nothing from before it, and
    // nothing of the track the layout lacks.
    assert_eq!(
        received_audio(session),
        [
            config_of(0, AUDIO_SPECIFIC_CONFIG),
            config_of(1, SECOND_CONFIG),
            frame(0, 10, 0x21, 300),
            frame(1, 12, 0x31, 200),
            frame(0, 31, 0x22, 280),
            frame(1, 33, 0x32, 190),
        ]
    );

    // The video sequence header, both audio ones, then the keyframe.
    let media: Vec<(u8, u32, u8)> = session
        .media()
        .iter()
        .map(|message| (message.type_id, message.timestamp, message.payload[0]))
        .collect();
    assert_eq!(
        media[..4],
        [(9, 0, 0x17), (8, 0, 0xAF), (8, 0, 0x95), (9, 0, 0x17)]
    );

    // `connect` announces multitrack audio; `onMetaData` describes the
    // first track.
    let connect = session.command("connect").unwrap().amf();
    let object = &connect[2];
    assert_eq!(
        object.keys(),
        [
            "app",
            "type",
            "flashVer",
            "tcUrl",
            "audioFourCcInfoMap",
            "capsEx"
        ]
    );
    assert_eq!(
        object
            .get("audioFourCcInfoMap")
            .and_then(|map| map.get("mp4a")),
        Some(&Amf::Num(2.0))
    );
    assert_eq!(object.get("capsEx"), Some(&Amf::Num(2.0)));
    let metadata = session.command("@setDataFrame").unwrap().amf();
    assert_eq!(
        metadata[2].get("audiosamplerate").and_then(Amf::num),
        Some(48_000.0)
    );
    assert_eq!(
        metadata[2].get("audiodatarate").and_then(Amf::num),
        Some(160.0)
    );
}

#[test]
fn a_platform_that_takes_one_track_gets_exactly_the_single_track_stream() {
    // Two sessions on one server, so the URLs match: the two-track layout
    // to the custom server, then the one-track layout without the second
    // track's packets. Every message after the handshake is the same.
    let server = FakeRtmp::start(vec![Behavior::default(), Behavior::default()]);
    let url = server.url("rtmp", "127.0.0.1", "app/");
    let custom = target(Protocol::Rtmp, &url, Some(KEY));
    publish(&custom, &two_track_layout(), &two_track_packets())
        .finish()
        .unwrap();
    server.wait_until(WAIT, ended(1));
    let first_track_only: Vec<StreamPacket> = two_track_packets()
        .into_iter()
        .filter(|packet| matches!(packet.track, Track::Video | Track::Audio(0)))
        .collect();
    publish(&custom, &h264_layout(true), &first_track_only)
        .finish()
        .unwrap();
    let sessions = server.wait_until(WAIT, ended(2));

    assert_eq!(
        received_audio(&sessions[0]),
        [
            config_of(0, AUDIO_SPECIFIC_CONFIG),
            frame(0, 10, 0x21, 300),
            frame(0, 31, 0x22, 280),
        ]
    );
    let wire = |session: &Session| -> Vec<(u32, u32, u8, u32, Vec<u8>)> {
        session
            .messages
            .iter()
            .map(|m| {
                (
                    m.csid,
                    m.timestamp,
                    m.type_id,
                    m.stream_id,
                    m.payload.clone(),
                )
            })
            .collect()
    };
    assert_eq!(wire(&sessions[0]), wire(&sessions[1]));
    let connect = sessions[0].command("connect").unwrap().amf();
    assert_eq!(connect[2].keys(), ["app", "type", "flashVer", "tcUrl"]);
}

// ----- through the streaming service -------------------------------------

fn resolved(destination: u64, platform: PlatformId, url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform,
            protocol: Protocol::Rtmp,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )
}

/// Three stream tracks: the streaming mix, destination 1's own mix and
/// the VOD track.
fn three_track_layout() -> StreamLayout {
    let mut layout = two_track_layout();
    let mut vod = layout.audio[0].clone();
    vod.bitrate_kbps = 96;
    layout.audio.push(vod);
    layout
}

fn wait_live(service: &StreamingService, count: usize) {
    let deadline = Instant::now() + WAIT;
    loop {
        let statuses = service.statuses();
        let live = statuses
            .iter()
            .filter(|status| matches!(status.status, LinkStatus::Live { .. }))
            .count();
        if live == count {
            return;
        }
        assert!(Instant::now() < deadline, "not live: {statuses:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn each_destination_receives_its_mix_and_twitch_the_vod_track_too() {
    let twitch_server = FakeRtmp::start(vec![Behavior::default()]);
    let custom_server = FakeRtmp::start(vec![Behavior::default()]);
    let service = StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            stop_drain: Duration::from_secs(3),
            idle_interval: Duration::from_millis(20),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(0)));
    // Destination 1 (Twitch) publishes its own mix and the VOD track,
    // destination 2 (custom) the streaming mix and the VOD track, of
    // which its server takes the first alone.
    let selection = AudioSelection {
        default: Some(vec![0, 2]),
        destinations: vec![(DestinationId::from_raw(1), vec![1, 2])],
        ..AudioSelection::default()
    };
    let session = service
        .start_routed(
            vec![
                resolved(
                    1,
                    PlatformId::new("twitch"),
                    twitch_server.url("rtmp", "127.0.0.1", "app/"),
                ),
                resolved(
                    2,
                    PlatformId::custom(),
                    custom_server.url("rtmp", "127.0.0.1", "app/"),
                ),
            ],
            three_track_layout(),
            &selection,
            &|_, _| Ok(()),
        )
        .unwrap();
    wait_live(&service, 2);
    session.push(video(0, 0, true, annex_b_frame(true, 2_000, 0xAB)));
    for (index, fill) in [(0_u8, 0xA0), (1, 0xB1), (2, 0xC2)] {
        session.push(audio(index, i64::from(index) + 1, vec![fill; 64]));
    }
    session.push(video(33, 33, false, annex_b_frame(false, 500, 0x22)));
    for (index, fill) in [(0_u8, 0xA3), (1, 0xB4), (2, 0xC5)] {
        session.push(audio(index, i64::from(index) + 21, vec![fill; 64]));
    }
    let report = session.stop();
    for status in &report.destinations {
        assert_eq!(status.status, LinkStatus::Stopped, "{status:?}");
    }

    let twitch = twitch_server.wait_until(WAIT, ended(1));
    assert_eq!(
        received_audio(&twitch[0]),
        [
            config_of(0, SECOND_CONFIG),
            config_of(1, AUDIO_SPECIFIC_CONFIG),
            frame(0, 2, 0xB1, 64),
            frame(1, 3, 0xC2, 64),
            frame(0, 22, 0xB4, 64),
            frame(1, 23, 0xC5, 64),
        ]
    );
    let custom = custom_server.wait_until(WAIT, ended(1));
    assert_eq!(
        received_audio(&custom[0]),
        [
            config_of(0, AUDIO_SPECIFIC_CONFIG),
            frame(0, 1, 0xA0, 64),
            frame(0, 21, 0xA3, 64),
        ]
    );
}
