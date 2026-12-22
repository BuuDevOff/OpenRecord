//! A destination fed by a cursor of the packet store (TASK.md 17.4c,
//! ADR-0231) through `StreamingService` and `RtmpTransport`, to an
//! in-process fake server on loopback that drops the first connection
//! mid-stream.
//!
//! The lane never asks the encoder for a keyframe: when it goes live,
//! and again when it reconnects, the feed seeks the latest keyframe
//! stored at least the delay ago and splices there. The server sees each
//! connection start with the sequence headers and that stored keyframe,
//! and timestamps that only grow; the lane rejects nothing and never
//! counts congestion.
#![allow(clippy::too_many_lines)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus};
use openrecord_application::services::delay_timeline::feed::{CursorFeed, FeedState, Seek};
use openrecord_application::services::delay_timeline::{TimelineLayout, TrackTiming};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::packet_store::{
    MemoryMedium, PacketStore, StoreSettings, StoreWriter,
};
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, config, h264_layout, KEY};

const DESTINATION: u64 = 5;
/// Frames between keyframes: one second at 30 fps.
const GOP: i64 = 30;
/// The delay the destination plays at.
const DELAY_SECONDS: u32 = 2;
/// The media clock when the stream began.
const ORIGIN_NS: i64 = 1_000_000_000;
/// Media messages the first connection carries before the server drops
/// it: the metadata is not one, the two sequence headers are.
const DROP_AFTER: usize = 150;

const WAIT: Duration = Duration::from_secs(20);

fn frame_ns(frame: i64) -> i64 {
    frame * 1_000_000_000 / 30
}

fn audio_ns(frame: i64) -> i64 {
    frame * 1_024 * 1_000_000_000 / 48_000
}

/// The fill byte of video frame `frame`'s slice: names the frame.
fn fill(frame: i64) -> u8 {
    u8::try_from(frame % 251).unwrap()
}

/// The tracks of the stored stream, as the encoders describe them.
fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: None,
            priming_samples: 0,
            frame_samples: 1024,
            name: "Program".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

/// The program writing the store at 30 fps with 48 kHz AAC.
struct Program {
    writer: StoreWriter,
    video: i64,
    audio: i64,
}

impl Program {
    /// Write video frame `self.video` and the audio up to it; returns
    /// the media clock then.
    fn step(&mut self) -> i64 {
        let frame = self.video;
        while audio_ns(self.audio) <= frame_ns(frame) {
            let at = Timestamp::new(self.audio * 1_024, 48_000);
            let packet = EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(vec![0x21; 200]),
                pts: at,
                dts: at,
                is_keyframe: true,
            };
            let capture = Timestamp::from_nanos(ORIGIN_NS + audio_ns(self.audio));
            self.writer.append(1, &packet, capture).expect("audio");
            self.audio += 1;
        }
        let keyframe = frame % GOP == 0;
        let at = Timestamp::new(frame * 3_000, 90_000);
        let size = if keyframe { 8 * 1024 } else { 1024 };
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(annex_b_frame(keyframe, size, fill(frame))),
            pts: at,
            dts: at,
            is_keyframe: keyframe,
        };
        let now = ORIGIN_NS + frame_ns(frame);
        self.writer
            .append(0, &packet, Timestamp::from_nanos(now))
            .expect("video");
        self.video += 1;
        now
    }
}

fn resolved(url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(DESTINATION);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )
}

fn service() -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(200),
                max_attempts: 3,
            },
            stop_drain: Duration::from_secs(3),
            status_interval: Duration::from_millis(250),
            idle_interval: Duration::from_millis(20),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)))
}

fn status(statuses: &[DestinationStatus]) -> DestinationStatus {
    *statuses
        .iter()
        .find(|status| status.destination.get() == DESTINATION)
        .expect("the destination")
}

/// Video messages carrying frames, not the sequence header.
fn frames(session: &Session) -> Vec<&Message> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

/// The fill byte of an FLV AVC body from `annex_b_frame`: tag, packet
/// type, composition time, slice length, NAL header, then the fill.
fn fill_of(message: &Message) -> u8 {
    message.payload[10]
}

#[test]
fn a_delayed_destination_starts_and_reconnects_at_stored_keyframes() {
    let server = FakeRtmp::start(vec![
        Behavior {
            close_after_media: Some(DROP_AFTER),
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let (store, mut writer) = PacketStore::new(
        Box::new(MemoryMedium::new(16 * 1024 * 1024)),
        StoreSettings::default(),
    );
    let epoch = writer.begin_epoch(tracks()).expect("epoch");
    let mut program = Program {
        writer,
        video: 0,
        audio: 0,
    };
    // Three seconds stored before the stream starts.
    let mut now = 0;
    for _ in 0..(3 * GOP) {
        now = program.step();
    }

    let service = service();
    let session = service
        .start(
            vec![resolved(server.url("rtmp", "127.0.0.1", "live"))],
            h264_layout(true),
        )
        .expect("the stream starts");
    let lane = session
        .cursor_lane(DestinationId::from_raw(DESTINATION))
        .expect("a lane fed by a cursor");
    assert!(
        session
            .cursor_lane(DestinationId::from_raw(DESTINATION))
            .is_none(),
        "one cursor per lane"
    );
    let layout = TimelineLayout {
        epoch: epoch.get(),
        video: TrackTiming::video(90_000, FrameRate::FPS_30).expect("timing"),
        audio: vec![TrackTiming::aac(48_000, 48_000).expect("timing")],
    };
    let delay = StreamDelay::from_seconds(DELAY_SECONDS).expect("delay");
    let mut feed = CursorFeed::new(&store, epoch, layout, delay, lane).expect("feed");

    // Ten more seconds of stream on the media clock. Each step waits
    // until the destination is live and sent what was queued, so the
    // media clock stands still while it connects and a loaded machine
    // slows the test down instead of congesting the lane.
    let mut seeks: Vec<(Seek, i64)> = Vec::new();
    for _ in 0..(10 * GOP) {
        let deadline = Instant::now() + WAIT;
        while !matches!(status(&session.statuses()).status, LinkStatus::Live { .. }) {
            assert!(Instant::now() < deadline, "{:#?}", session.statuses());
            std::thread::sleep(Duration::from_millis(1));
        }
        let pumped = feed.pump(Timestamp::from_nanos(now)).expect("pump");
        assert_ne!(pumped.state, FeedState::OtherEpochOnly);
        if let Some(seek) = pumped.seek {
            seeks.push((seek, now));
        }
        assert!(
            !session.wants_keyframe(),
            "the encoder is never asked for a keyframe"
        );
        let deadline = Instant::now() + WAIT;
        while status(&session.statuses()).counters.queued_ms > 100 {
            assert!(Instant::now() < deadline, "{:#?}", session.statuses());
            std::thread::sleep(Duration::from_millis(1));
        }
        now = program.step();
    }
    let report = session.stop();
    let last = status(&report.destinations);
    let sessions = server.wait_until(WAIT, |sessions| sessions.len() >= 2);

    // The lane went live twice and asked for a seek each time; the feed
    // spliced at stored keyframes at least the delay old.
    assert_eq!(last.counters.reconnects, 1, "{last:#?}");
    let asked: Vec<&(Seek, i64)> = seeks.iter().filter(|(seek, _)| seek.asked).collect();
    assert!(asked.len() >= 2, "{seeks:?}");
    for (seek, at) in &seeks {
        let age = at - seek.keyframe.capture.ticks;
        assert!(
            age >= i64::from(DELAY_SECONDS) * 1_000_000_000,
            "{seek:?} at {at}"
        );
        assert!(seek.effective >= Duration::from_secs(u64::from(DELAY_SECONDS)));
        assert!(seek.effective < Duration::from_secs(u64::from(DELAY_SECONDS) + 1));
    }
    // The lane's DTS check and congestion levels held.
    assert_eq!(last.counters.rejected, 0, "{last:#?}");
    assert_eq!(last.counters.congestion_events, 0, "{last:#?}");
    assert_eq!(last.counters.dropped_gop, 0, "{last:#?}");
    assert_eq!(last.counters.dropped_disposable, 0, "{last:#?}");
    assert!(matches!(last.status, LinkStatus::Stopped), "{last:#?}");

    // Each connection starts at timestamp 0 with both sequence headers
    // and a stored keyframe, then its timestamps only grow.
    let last_seek = asked.last().expect("the reconnect's seek").0;
    for (index, connection) in sessions.iter().take(2).enumerate() {
        let media = connection.media();
        assert_eq!(
            (media[0].type_id, media[0].payload[1], media[0].timestamp),
            (9, 0, 0),
            "connection {index}: the video sequence header first"
        );
        assert_eq!((media[1].type_id, media[1].payload[1]), (8, 0));
        let video = frames(connection);
        assert_eq!(video[0].payload[0], 0x17, "connection {index}: a keyframe");
        assert_eq!(video[0].timestamp, 0);
        for pair in video.windows(2) {
            assert!(pair[1].timestamp > pair[0].timestamp, "connection {index}");
        }
        let audio: Vec<&Message> = connection
            .of_type(8)
            .into_iter()
            .filter(|message| message.payload.get(1) == Some(&1))
            .collect();
        for pair in audio.windows(2) {
            assert!(pair[1].timestamp > pair[0].timestamp, "connection {index}");
        }
    }
    // The second connection starts at the keyframe the reconnect's seek
    // found, stored more than the delay before the head.
    let second = frames(&sessions[1]);
    let key_frame = (last_seek.keyframe.capture.ticks - ORIGIN_NS) * 30 / 1_000_000_000;
    assert_eq!(fill_of(second[0]), fill(key_frame));
    assert_eq!(key_frame % GOP, 0);
    // Frames follow one another from there, as stored.
    for pair in second.windows(2).take(60) {
        let next = (i64::from(fill_of(pair[0])) + 1) % 251;
        assert_eq!(i64::from(fill_of(pair[1])), next);
    }
}
