//! Several destinations, each with its own delay and cursor over one
//! packet store (TASK.md 17.8a, 17.8c and 17.9a, ADR-0235), published
//! with `StreamingService` and `RtmpTransport` to in-process fake servers
//! on loopback.
//!
//! Each destination has a `StreamingService` of its own whose only
//! producer is its cursor feed, through `DelayedDestinations`: the lane
//! asks the feed for a seek where it would ask the encoder for a
//! keyframe. One destination plays at 1 s, one at 3 s and is dropped
//! mid-stream by its server, one is refused by its server and removed,
//! one stops reading and stays stalled, and one is enabled 6 s into the
//! stream.
//!
//! The media is time-marked: every video slice and every AAC frame
//! carries the index of the frame it is, so the lane boundary checks that
//! nothing leaves before its capture time plus the delay, and the
//! receiver measures the A/V offset of every connection from the RTMP
//! timestamps.
#![allow(clippy::too_many_lines)]

mod support;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, StreamPacket, Track,
};
use openrecord_application::services::delay_multistream::DelayedDestinations;
use openrecord_application::services::delay_timeline::feed::{FedLane, FeedState};
use openrecord_application::services::delay_timeline::{TimelineLayout, TrackTiming};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::packet_store::{
    Epoch, MemoryMedium, PacketStore, StoreSettings, StoreWriter,
};
use openrecord_application::services::streaming::{
    FixedJitter, StreamSession, StreamSink, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{config, h264_layout, KEY};

/// Frames between keyframes: one second at 30 fps.
const GOP: i64 = 30;
/// The media clock when the program began.
const ORIGIN_NS: i64 = 1_000_000_000;
/// How far ahead of its video the audio is stored.
const AUDIO_LEAD_NS: i64 = 30_000_000;
/// Media messages the reconnecting destination's first connection
/// carries before its server drops it.
const DROP_AFTER: usize = 200;
/// One AAC frame at 48 kHz, in ms (21.33, rounded up).
const AAC_FRAME_MS: i64 = 22;

/// Sizes of the video frames, about 6 Mbit/s: the 12 s a destination 2 s
/// behind is sent are over 8 MiB, twice what Linux keeps for a socket
/// whose peer stopped reading (`tcp_wmem`, 4 MiB; Windows and macOS keep
/// less). With less, the system took the whole stream and the stalled
/// destination had nothing to notice.
const KEYFRAME_BYTES: usize = 64 * 1024;
const FRAME_BYTES: usize = 24 * 1024;

const WAIT: Duration = Duration::from_secs(20);

fn frame_ns(frame: i64) -> i64 {
    frame * 1_000_000_000 / 30
}

fn audio_ns(frame: i64) -> i64 {
    frame * 1_024 * 1_000_000_000 / 48_000
}

/// `index` in four bytes that are never 0, so that no start code can
/// appear in an Annex B slice: seven bits per byte, high bit set.
fn mark(index: i64) -> [u8; 4] {
    let index = u32::try_from(index).expect("small index");
    [
        0x80 | u8::try_from((index >> 21) & 0x7F).unwrap(),
        0x80 | u8::try_from((index >> 14) & 0x7F).unwrap(),
        0x80 | u8::try_from((index >> 7) & 0x7F).unwrap(),
        0x80 | u8::try_from(index & 0x7F).unwrap(),
    ]
}

fn unmark(bytes: &[u8]) -> i64 {
    bytes[..4]
        .iter()
        .fold(0, |index, byte| (index << 7) | i64::from(byte & 0x7F))
}

/// An Annex B access unit: a delimiter, then one slice whose payload
/// starts with the frame's mark.
fn video_frame(keyframe: bool, index: i64, size: usize) -> Vec<u8> {
    let mut data = vec![0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1];
    data.push(if keyframe { 0x65 } else { 0x41 });
    data.extend_from_slice(&mark(index));
    data.resize(size, 0x55);
    data
}

/// The frame a pushed packet carries: video (the slice after the
/// delimiter and the start code) or audio.
fn pushed_index(packet: &StreamPacket) -> i64 {
    match packet.track {
        Track::Video => unmark(&packet.packet.data[11..]),
        Track::Audio(_) => unmark(&packet.packet.data),
    }
}

/// The frame an FLV video body carries: tag, packet type, composition
/// time, slice length, NAL header, then the mark.
fn video_index(message: &Message) -> i64 {
    unmark(&message.payload[10..])
}

/// The frame an FLV AAC body carries: tag, packet type, then the mark.
fn audio_index(message: &Message) -> i64 {
    unmark(&message.payload[2..])
}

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

fn layout(epoch: Epoch) -> TimelineLayout {
    TimelineLayout {
        epoch: epoch.get(),
        video: TrackTiming::video(90_000, FrameRate::FPS_30).expect("timing"),
        audio: vec![TrackTiming::aac(48_000, 48_000).expect("timing")],
    }
}

/// The program writing the store at 30 fps with 48 kHz AAC stored a
/// little ahead of the video.
struct Program {
    writer: StoreWriter,
    video: i64,
    audio: i64,
}

impl Program {
    /// Write the audio up to the lead past the next video frame, then
    /// that frame; returns the media clock then.
    fn step(&mut self) -> i64 {
        let frame = self.video;
        while audio_ns(self.audio) <= frame_ns(frame) + AUDIO_LEAD_NS {
            let at = Timestamp::new(self.audio * 1_024, 48_000);
            let mut data = mark(self.audio).to_vec();
            data.resize(200, 0x21);
            let packet = EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(data),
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
        let size = if keyframe {
            KEYFRAME_BYTES
        } else {
            FRAME_BYTES
        };
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(video_frame(keyframe, frame, size)),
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

/// A destination's lane as its feed sees it: the session's sink, whose
/// keyframe request (on going live, reconnecting or clearing its queue)
/// becomes the feed's seek. It checks that nothing leaves early.
struct SinkLane {
    sink: StreamSink,
    delay: StreamDelay,
    now: Arc<Mutex<i64>>,
    early: Arc<AtomicU64>,
    pushed: Arc<AtomicU64>,
}

impl FedLane for SinkLane {
    fn push(&self, packet: StreamPacket) {
        let index = pushed_index(&packet);
        let capture = match packet.track {
            Track::Video => ORIGIN_NS + frame_ns(index),
            Track::Audio(_) => ORIGIN_NS + audio_ns(index),
        };
        let now = *self.now.lock().unwrap();
        let delay = i64::from(self.delay.seconds()) * 1_000_000_000;
        if now - capture < delay {
            self.early.fetch_add(1, Ordering::SeqCst);
        }
        self.pushed.fetch_add(1, Ordering::SeqCst);
        self.sink.push(packet);
    }

    fn wants_seek(&self) -> bool {
        self.sink.wants_keyframe()
    }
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

/// One destination: its server, service, session and what its lane saw.
struct Destination {
    id: DestinationId,
    delay: StreamDelay,
    server: FakeRtmp,
    /// Kept for as long as its session runs.
    _service: StreamingService,
    session: Option<StreamSession>,
    early: Arc<AtomicU64>,
    pushed: Arc<AtomicU64>,
}

impl Destination {
    fn start(
        raw: u64,
        seconds: u32,
        behaviors: Vec<Behavior>,
        now: &Arc<Mutex<i64>>,
    ) -> (Self, SinkLane) {
        let id = DestinationId::from_raw(raw);
        let delay = StreamDelay::from_seconds(seconds).expect("delay");
        let server = FakeRtmp::start(behaviors);
        let service = service();
        let target: ResolvedTarget = (
            id,
            Ok(PublishTarget {
                destination: id,
                platform: PlatformId::custom(),
                protocol: Protocol::Rtmp,
                server_url: server.url("rtmp", "127.0.0.1", "live"),
                stream_key: Some(Secret::new(KEY)),
                srt_passphrase: None,
            }),
        );
        let session = service
            .start(vec![target], h264_layout(true))
            .expect("the stream starts");
        let early = Arc::new(AtomicU64::new(0));
        let pushed = Arc::new(AtomicU64::new(0));
        let lane = SinkLane {
            sink: session.sink(),
            delay,
            now: Arc::clone(now),
            early: Arc::clone(&early),
            pushed: Arc::clone(&pushed),
        };
        (
            Self {
                id,
                delay,
                server,
                _service: service,
                session: Some(session),
                early,
                pushed,
            },
            lane,
        )
    }

    fn status(&self) -> DestinationStatus {
        self.session.as_ref().expect("running").statuses()[0]
    }

    /// Wait until it is live and sent what it queued.
    fn settle(&self) {
        let deadline = Instant::now() + WAIT;
        loop {
            let status = self.status();
            if matches!(status.status, LinkStatus::Live { .. }) && status.counters.queued_ms <= 100
            {
                return;
            }
            assert!(Instant::now() < deadline, "{status:#?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn stop(&mut self) -> DestinationStatus {
        self.session.take().expect("running").stop().destinations[0]
    }
}

/// Frames of video messages, not the sequence header.
fn frames(session: &Session) -> Vec<&Message> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

fn sounds(session: &Session) -> Vec<&Message> {
    session
        .of_type(8)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

/// What one connection measured at the receiver.
#[derive(Debug, Clone, Copy)]
struct AvMeasure {
    /// Largest A/V offset of any message but the first audio frame, in
    /// ms: its timestamp against the keyframe's, minus the stored
    /// difference.
    offset: i64,
    /// Where the first audio frame starts against the keyframe, as
    /// stored, in ms.
    first_audio_start: i64,
    /// The first audio frame's own A/V offset, in ms.
    first_offset: i64,
}

/// What one connection shows at the receiver: it starts with the
/// sequence headers and a stored keyframe, timestamps only grow, frames
/// follow one another, and audio keeps its stored offset from the video.
fn check_connection(name: &str, connection: &Session) -> AvMeasure {
    let media = connection.media();
    assert_eq!(
        (media[0].type_id, media[0].payload[1], media[0].timestamp),
        (9, 0, 0),
        "{name}: the video sequence header first"
    );
    assert_eq!((media[1].type_id, media[1].payload[1]), (8, 0), "{name}");
    let video = frames(connection);
    let audio = sounds(connection);
    assert!(
        video.len() > usize::try_from(GOP).unwrap(),
        "{name}: {} frames",
        video.len()
    );
    assert!(!audio.is_empty(), "{name}: audio");
    assert_eq!(video[0].payload[0], 0x17, "{name}: a keyframe first");
    let key = video_index(video[0]);
    assert_eq!(key % GOP, 0, "{name}: a stored keyframe");
    for pair in video.windows(2) {
        assert!(pair[1].timestamp > pair[0].timestamp, "{name}");
        assert_eq!(video_index(pair[1]), video_index(pair[0]) + 1, "{name}");
    }
    for pair in audio.windows(2) {
        assert!(pair[1].timestamp > pair[0].timestamp, "{name}");
        assert_eq!(audio_index(pair[1]), audio_index(pair[0]) + 1, "{name}");
    }
    // The connection's shift: timestamp minus stored time, in ms. Every
    // message keeps the keyframe's, within the rounding to whole ms.
    let shift = |timestamp: u32, stored_ns: i64| i64::from(timestamp) - stored_ns / 1_000_000;
    let video_shift = shift(video[0].timestamp, frame_ns(key));
    let audio_offset =
        |message: &Message| shift(message.timestamp, audio_ns(audio_index(message))) - video_shift;
    let mut worst = 0;
    for message in &video {
        let offset = shift(message.timestamp, frame_ns(video_index(message))) - video_shift;
        worst = worst.max(offset.abs());
    }
    for message in &audio[1..] {
        worst = worst.max(audio_offset(message).abs());
    }
    AvMeasure {
        offset: worst,
        first_audio_start: (audio_ns(audio_index(audio[0])) - frame_ns(key)) / 1_000_000,
        first_offset: audio_offset(audio[0]),
    }
}

#[test]
fn destinations_play_their_own_delays_from_one_store_in_isolation() {
    let (store, mut writer) = PacketStore::new(
        Box::new(MemoryMedium::new(32 * 1024 * 1024)),
        StoreSettings::new(Duration::from_secs(1), 4096, 16, 16).expect("settings"),
    );
    let epoch = writer.begin_epoch(tracks()).expect("epoch");
    let mut program = Program {
        writer,
        video: 0,
        audio: 0,
    };
    let clock = Arc::new(Mutex::new(0_i64));
    let mut set = DelayedDestinations::<&str, SinkLane>::new();
    set.add_store("main", store.clone()).expect("store");

    let (mut one, fed) = Destination::start(1, 1, vec![Behavior::default()], &clock);
    set.add_destination(one.id, &"main", epoch, layout(epoch), one.delay, fed)
        .expect("one");
    let (mut three, fed) = Destination::start(
        3,
        3,
        vec![
            Behavior {
                close_after_media: Some(DROP_AFTER),
                ..Behavior::default()
            },
            Behavior::default(),
        ],
        &clock,
    );
    set.add_destination(three.id, &"main", epoch, layout(epoch), three.delay, fed)
        .expect("three");
    let refused = Behavior {
        reject_connect: true,
        ..Behavior::default()
    };
    let (mut gone, fed) = Destination::start(5, 5, vec![refused], &clock);
    set.add_destination(gone.id, &"main", epoch, layout(epoch), gone.delay, fed)
        .expect("refused");
    let stall = Behavior {
        stall_after_publish: true,
        ..Behavior::default()
    };
    let (mut stalled, fed) = Destination::start(4, 2, vec![stall], &clock);
    set.add_destination(
        stalled.id,
        &"main",
        epoch,
        layout(epoch),
        stalled.delay,
        fed,
    )
    .expect("stalled");
    assert_eq!(store.retention(), Duration::from_secs(6));

    // 14 s of stream on the media clock. Each step waits until the
    // healthy destinations are live and sent what they queued, so a
    // loaded machine slows the test down instead of congesting them.
    let mut late: Option<Destination> = None;
    for frame in 0..(14 * GOP) {
        let now = program.step();
        *clock.lock().unwrap() = now;
        one.settle();
        three.settle();
        if let Some(late) = &late {
            late.settle();
        }
        set.pump(Timestamp::from_nanos(now));
        if frame == 6 * GOP {
            // A destination enabled 6 s in, at 2 s: it starts behind its
            // cursor, at a stored keyframe, never at live.
            let (destination, fed) = Destination::start(6, 2, vec![Behavior::default()], &clock);
            set.add_destination(
                destination.id,
                &"main",
                epoch,
                layout(epoch),
                destination.delay,
                fed,
            )
            .expect("late");
            late = Some(destination);
        }
        if frame == 4 * GOP {
            // Its server refused it for good: its cursor closes and the
            // store no longer keeps 5 s for it.
            let deadline = Instant::now() + WAIT;
            while !matches!(gone.status().status, LinkStatus::Failed { .. }) {
                assert!(Instant::now() < deadline, "{:#?}", gone.status());
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(set.remove_destination(gone.id));
            assert_eq!(store.retention(), Duration::from_secs(4));
        }
    }
    let mut late = late.expect("enabled");
    for destination in [&one, &three, &late] {
        let report = set.report(destination.id).expect("report");
        assert_eq!(report.state, FeedState::Feeding, "{report:?}");
        assert_eq!(report.failures, 0, "{report:?}");
        let effective = report.effective.expect("spliced");
        assert!(effective >= destination.delay.duration(), "{report:?}");
        assert!(effective < destination.delay.duration() + Duration::from_secs(1));
    }
    // Nothing left any lane before its capture time plus its delay.
    for destination in [&one, &three, &late, &stalled] {
        assert!(destination.pushed.load(Ordering::SeqCst) > 0);
        assert_eq!(
            destination.early.load(Ordering::SeqCst),
            0,
            "{:?}",
            destination.id
        );
    }
    // The store wrote everything and kept what the delays need.
    let stats = store.stats();
    assert_eq!(stats.gaps, 0);
    assert_eq!(
        stats.packets,
        u64::try_from(program.video + program.audio).unwrap()
    );

    let stalled_report = stalled.stop();
    let reports: Vec<DestinationStatus> = [&mut one, &mut three, &mut late]
        .into_iter()
        .map(Destination::stop)
        .collect();
    gone.stop();
    // The healthy destinations never saw congestion, nor a rejected
    // packet; the stalled one did, alone.
    for report in &reports {
        assert_eq!(report.counters.rejected, 0, "{report:#?}");
        assert_eq!(report.counters.congestion_events, 0, "{report:#?}");
        assert_eq!(report.counters.dropped_gop, 0, "{report:#?}");
    }
    assert_eq!(reports[1].counters.reconnects, 1, "{:#?}", reports[1]);
    let troubled = stalled_report.counters;
    assert!(
        troubled.congestion_events + troubled.dropped_frames() + troubled.reconnects > 0,
        "{stalled_report:#?}"
    );

    // At the receivers: each connection starts at a stored keyframe at
    // least its delay old, and its audio keeps its offset from the video.
    let mut measures = Vec::new();
    for (name, destination, connections) in
        [("1 s", &one, 1), ("3 s", &three, 2), ("late", &late, 1)]
    {
        let sessions = destination.server.wait_until(WAIT, |sessions| {
            sessions.len() >= connections
                && sessions[..connections]
                    .iter()
                    .all(|s| s.ended || s.client_closed)
        });
        for (index, connection) in sessions.iter().take(connections).enumerate() {
            let label = format!("{name} #{index}");
            let measure = check_connection(&label, connection);
            measures.push((label, measure));
            // Every message but the first audio frame keeps the stored
            // A/V offset, within the ms rounding of the two timestamps.
            assert!(measure.offset <= 1, "{name}: {measure:?}");
            // The connection's audio starts with the frame covering the
            // keyframe, within one AAC frame before it; after a reconnect
            // the timeline goes on from the audio the dropped connection
            // was sent, and the new audio may start under two frames plus
            // the audio lead after the keyframe (as at any splice).
            assert!(
                measure.first_audio_start > -AAC_FRAME_MS,
                "{name}: {measure:?}"
            );
            assert!(
                measure.first_audio_start < 2 * AAC_FRAME_MS + AUDIO_LEAD_NS / 1_000_000,
                "{name}: {measure:?}"
            );
            // A frame that starts before the keyframe cannot go before the
            // connection's timestamp 0: it is sent at 0, late by up to one
            // AAC frame, and overlaps the next one by as much.
            if measure.first_audio_start < 0 {
                let late_by = measure.first_offset + measure.first_audio_start;
                assert!(late_by.abs() <= 1, "{name}: {measure:?}");
            } else {
                assert!(measure.first_offset.abs() <= 1, "{name}: {measure:?}");
            }
        }
    }
    eprintln!("A/V at each connection's start: {measures:#?}");
}
