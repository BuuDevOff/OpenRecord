//! The privacy test of Instant Delay with media a receiver decodes
//! (TASK.md 17.6a, spec § 14.6; ADR-0282): every picture carries its own
//! number in its samples, goes through the program pipeline's tap, the
//! store, the scheduler, the leak guard and RTMP to an in-process server
//! on loopback, and FFmpeg decodes what the server received. The number
//! read from each decoded picture names its capture time, which must be
//! at least the destination's delay before the media clock when the
//! server first held it.
//!
//! Along the way: a dropped connection that reconnects, a second
//! destination with another delay that is turned off and enabled again,
//! a stored record damaged on the medium, a medium that stops answering
//! reads, and an encoder that restarts with other settings. After the
//! last two, nothing captured since may arrive, on time or early.
//!
//! The media clock is simulated: it does not move between the moment the
//! server is read and the check, so a loaded machine can only make the
//! test slower. Needs `ffmpeg`, with the gate of `support/ffmpeg.rs`; the
//! arrival times are checked on the numbered audio frames without it.
#![allow(clippy::too_many_lines)]

mod support;

#[allow(dead_code)]
#[path = "support/aac.rs"]
mod aac;
#[allow(dead_code)]
#[path = "support/ffmpeg.rs"]
mod ffmpeg;
#[path = "support/h264.rs"]
mod h264;

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::streaming::{
    AudioTrackInfo, NalFraming, StreamLayout, VideoTrackInfo,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::InstantDelay;
use openrecord_application::services::packet_store::hook::StoreTap;
use openrecord_application::services::packet_store::MemoryMedium;
use openrecord_application::services::streaming::{
    AudioSelection, FixedJitter, StreamSession, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, MediaClock, Timestamp};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Session};
use support::{config, KEY};

/// Frames between keyframes: half a second at 30 fps.
const GOP: u32 = 15;
const WAIT: Duration = Duration::from_secs(30);

fn frame_ns(frame: u32) -> i64 {
    i64::from(frame) * 1_000_000_000 / 30
}

fn audio_ns(frame: u32) -> i64 {
    i64::from(frame) * 1_024 * 1_000_000_000 / 48_000
}

/// Memory whose next long record is damaged, or whose reads fail, on
/// demand.
#[derive(Debug, Default)]
struct Faults {
    damage: AtomicBool,
    unreadable: AtomicBool,
}

#[derive(Debug)]
struct FaultyMedium {
    memory: MemoryMedium,
    faults: Arc<Faults>,
}

impl PacketMedium for FaultyMedium {
    fn capacity(&self) -> u64 {
        self.memory.capacity()
    }

    fn allocated(&self) -> u64 {
        self.memory.allocated()
    }

    fn write_at(&self, position: u64, bytes: &[u8]) -> Result<(), MediumError> {
        // A payload, not a record's header.
        if bytes.len() > 4_096 && self.faults.damage.swap(false, Ordering::AcqRel) {
            let mut damaged = bytes.to_vec();
            let middle = damaged.len() / 2;
            damaged[middle] ^= 0xFF;
            return self.memory.write_at(position, &damaged);
        }
        self.memory.write_at(position, bytes)
    }

    fn read_at(&self, position: u64, out: &mut [u8]) -> Result<(), MediumError> {
        if self.faults.unreadable.load(Ordering::Acquire) {
            return Err(MediumError::Failed("the disk stopped answering".to_owned()));
        }
        self.memory.read_at(position, out)
    }
}

#[derive(Debug)]
struct Storage(Arc<Faults>);

impl DelayStorage for Storage {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Ok(Box::new(FaultyMedium {
            memory: MemoryMedium::new(32 * 1024 * 1024),
            faults: Arc::clone(&self.0),
        }))
    }
}

/// The tracks the pipeline stores: the video, then the stream's audio.
fn tracks() -> Vec<TrackConfig> {
    vec![
        TrackConfig::Video(VideoTrackConfig {
            codec: VideoCodec::H264,
            width: h264::WIDTH,
            height: h264::HEIGHT,
            frame_rate: FrameRate::FPS_30,
            timescale: 90_000,
            codec_config: None,
            color_space: ColorSpace::BT709_SDR,
        }),
        TrackConfig::Audio(AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: aac::SAMPLE_RATE,
            channels: aac::CHANNELS,
            timescale: aac::SAMPLE_RATE,
            codec_config: None,
            priming_samples: 0,
            frame_samples: aac::SAMPLES_PER_FRAME,
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

fn layout() -> StreamLayout {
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

fn target(id: DestinationId, url: &str) -> PublishTarget {
    PublishTarget {
        destination: id,
        platform: PlatformId::custom(),
        protocol: Protocol::Rtmp,
        server_url: url.to_owned(),
        stream_key: Some(Secret::new(KEY)),
        srt_passphrase: None,
    }
}

fn service() -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(200),
                max_attempts: 5,
            },
            stop_drain: Duration::from_secs(3),
            status_interval: Duration::from_millis(250),
            idle_interval: Duration::from_millis(20),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)))
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// One destination: its server, its delay, and the media clock when each
/// message of each connection was first seen there.
struct Receiver {
    id: DestinationId,
    server: FakeRtmp,
    delay: StreamDelay,
    /// Per connection, per message: the clock in ns.
    seen: Vec<Vec<i64>>,
}

impl Receiver {
    fn new(id: u64, seconds: u32, behaviors: Vec<Behavior>) -> Self {
        Self {
            id: DestinationId::from_raw(id),
            server: FakeRtmp::start(behaviors),
            delay: StreamDelay::from_seconds(seconds).unwrap(),
            seen: Vec::new(),
        }
    }

    fn url(&self) -> String {
        self.server.url("rtmp", "127.0.0.1", "live")
    }

    fn resolved(&self) -> ResolvedTarget {
        (self.id, Ok(target(self.id, &self.url())))
    }

    /// Note what arrived by `now`, and check the numbered audio frames
    /// that just did.
    fn look(&mut self, now: i64) {
        for (index, session) in self.server.sessions().iter().enumerate() {
            if self.seen.len() <= index {
                self.seen.push(Vec::new());
            }
            for message in &session.messages[self.seen[index].len()..] {
                // An AAC frame: AF 01, then the number.
                if message.type_id == 8 && message.payload.get(1) == Some(&1) {
                    let number = u32::from_be_bytes(message.payload[2..6].try_into().unwrap());
                    self.on_time(audio_ns(number), now, "audio frame", number);
                }
                self.seen[index].push(now);
            }
        }
    }

    fn on_time(&self, capture: i64, seen: i64, what: &str, number: u32) {
        let due = capture + i64::from(self.delay.seconds()) * 1_000_000_000;
        assert!(
            due <= seen,
            "{what} {number} arrived {} ms before its delay",
            (due - seen) / 1_000_000
        );
    }

    /// Decode the pictures of every connection and check each number
    /// against the time it arrived. Returns the numbers per connection.
    fn decode(&self, name: &str) -> Vec<Vec<u32>> {
        let sessions = self.server.sessions();
        assert_eq!(sessions.len(), self.seen.len(), "every connection seen");
        sessions
            .iter()
            .zip(&self.seen)
            .enumerate()
            .map(|(index, (session, seen))| {
                let (stream, arrived) = annex_b(session, seen);
                if arrived.is_empty() {
                    return Vec::new();
                }
                let marks = decode(&stream, &format!("{name}-{}-{index}", self.id.get()));
                assert_eq!(marks.len(), arrived.len(), "one picture per frame");
                for (&mark, &seen) in marks.iter().zip(&arrived) {
                    self.on_time(frame_ns(u32::from(mark)), seen, "picture", u32::from(mark));
                }
                marks.into_iter().map(u32::from).collect()
            })
            .collect()
    }
}

/// The H.264 stream `session` received, with the parameter sets of its
/// sequence header, and when each frame was first seen.
fn annex_b(session: &Session, seen: &[i64]) -> (Vec<u8>, Vec<i64>) {
    let mut stream = Vec::new();
    let mut arrived = Vec::new();
    for (message, &at) in session.messages.iter().zip(seen) {
        if message.type_id != 9 {
            continue;
        }
        // FLV AVC: frame type and codec, packet type, composition time.
        let (kind, body) = (message.payload[1], &message.payload[5..]);
        if kind == 0 {
            assert_eq!(body, h264::avcc(), "the only sequence header sent");
            for unit in [h264::sps(), h264::pps()] {
                stream.extend_from_slice(&[0, 0, 0, 1]);
                stream.extend(unit);
            }
        } else if kind == 1 {
            let mut rest = body;
            while !rest.is_empty() {
                let length = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
                stream.extend_from_slice(&[0, 0, 0, 1]);
                stream.extend_from_slice(&rest[4..4 + length]);
                rest = &rest[4 + length..];
            }
            arrived.push(at);
        }
    }
    (stream, arrived)
}

/// The number in each picture FFmpeg decodes from `stream`.
fn decode(stream: &[u8], name: &str) -> Vec<u16> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let input = folder.join(format!("{name}.h264"));
    let raw = folder.join(format!("{name}.gray"));
    std::fs::write(&input, stream).unwrap();
    let run = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"])
        .args(["-err_detect", "explode", "-xerror", "-f", "h264", "-i"])
        .arg(&input)
        .args(["-fps_mode", "passthrough", "-pix_fmt", "yuv420p"])
        .args(["-f", "rawvideo"])
        .arg(&raw)
        .stdin(Stdio::null())
        .output()
        .expect("ffmpeg runs");
    assert!(
        run.status.success(),
        "ffmpeg: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let pictures = std::fs::read(&raw).unwrap();
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&raw);
    let luma = (h264::WIDTH * h264::HEIGHT) as usize;
    pictures
        .chunks_exact(luma * 3 / 2)
        .map(|picture| h264::mark_of(&picture[..luma]))
        .collect()
}

/// A delayed stream to some receivers, fed one frame at a time.
struct Run {
    clock: Arc<ManualMediaClock>,
    faults: Arc<Faults>,
    delay: InstantDelay,
    session: Option<StreamSession>,
    receivers: Vec<Receiver>,
    tap: StoreTap,
    frame: u32,
    audio: u32,
    offered: u64,
}

impl Run {
    fn start(receivers: Vec<Receiver>) -> Self {
        let clock = Arc::new(ManualMediaClock::new());
        let faults = Arc::new(Faults::default());
        let delay = InstantDelay::new(
            Arc::new(Storage(Arc::clone(&faults))),
            Arc::new(InMemoryPreferencesStore::default()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        let ids: Vec<_> = receivers.iter().map(|receiver| receiver.id).collect();
        let (session, lanes) = service()
            .start_fed(
                receivers.iter().map(Receiver::resolved).collect(),
                layout(),
                &AudioSelection::all(),
                &|_, _| Ok(()),
                &ids,
            )
            .expect("the stream starts");
        let longest = receivers.iter().map(|receiver| receiver.delay).max();
        delay
            .start_delayed(
                DelaySizing {
                    delay: longest.unwrap(),
                    video_kbps: 6_000,
                    audio_kbps: 160,
                    frames_per_second: 30,
                },
                lanes
                    .fed
                    .into_iter()
                    .zip(&receivers)
                    .map(|(lane, receiver)| PlannedLane {
                        destination: receiver.id,
                        delay: receiver.delay,
                        lane,
                    })
                    .collect(),
            )
            .expect("the delay starts");
        let tap = StoreTap::new(
            delay.hook(),
            tracks(),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        Self {
            clock,
            faults,
            delay,
            session: Some(session),
            receivers,
            tap,
            frame: 0,
            audio: 0,
            offered: 0,
        }
    }

    /// The clock now, in ns.
    fn now(&self) -> i64 {
        self.clock.now().as_nanos().unwrap()
    }

    /// Capture, store and pump up to frame `end`, looking at the servers
    /// after each frame.
    fn play_to(&mut self, end: u32) {
        while self.frame < end {
            let now = frame_ns(self.frame);
            self.clock.set(Timestamp::from_nanos(now)).unwrap();
            while audio_ns(self.audio) <= now {
                let at = Timestamp::new(i64::from(self.audio) * 1_024, 48_000);
                let mut data = self.audio.to_be_bytes().to_vec();
                data.extend_from_slice(&[0x21; 60]);
                self.tap.offer_audio(
                    0,
                    &EncodedPacket {
                        video_codec: None,
                        framing: PacketFraming::Raw,
                        data: Bytes::from(data),
                        pts: at,
                        dts: at,
                        is_keyframe: true,
                    },
                );
                self.audio += 1;
                self.offered += 1;
            }
            let at = Timestamp::new(i64::from(self.frame) * 3_000, 90_000);
            let mark = u16::try_from(self.frame).unwrap();
            self.tap.offer_video(&EncodedPacket {
                video_codec: Some(VideoCodec::H264),
                framing: PacketFraming::AnnexB,
                data: Bytes::from(h264::marked_access_unit(self.frame, GOP, mark)),
                pts: at,
                dts: at,
                is_keyframe: self.frame.is_multiple_of(GOP),
            });
            self.offered += 1;
            self.frame += 1;
            let (delay, offered) = (&self.delay, self.offered);
            wait("the store to take the frame", || {
                delay
                    .hook()
                    .status()
                    .store
                    .is_some_and(|stats| stats.packets >= offered)
            });
            // Let the scheduler pump at this time a few times over.
            std::thread::sleep(Duration::from_millis(12));
            self.look();
        }
    }

    fn look(&mut self) {
        let now = self.now();
        for receiver in &mut self.receivers {
            receiver.look(now);
        }
    }

    /// The encoder restarts: a new pipeline taps the store and begins a
    /// new epoch.
    fn restart_encoder(&mut self) {
        self.tap = StoreTap::new(
            self.delay.hook(),
            tracks(),
            Arc::clone(&self.clock) as Arc<dyn MediaClock>,
        );
    }

    /// Stop, with the last look at what arrived.
    fn stop(&mut self) {
        self.delay.end();
        if let Some(session) = self.session.take() {
            session.stop();
        }
        self.look();
    }
}

/// Every number of a connection after the one before it, or a keyframe's:
/// a fault fills in with pictures that arrived already, from a keyframe.
fn assert_ordered(connection: &[u32]) {
    let mut newest = None;
    for pair in connection.windows(2) {
        newest = newest.max(Some(pair[0]));
        assert!(
            pair[1] == pair[0] + 1
                || pair[1].is_multiple_of(GOP)
                || newest.is_some_and(|newest| pair[1] > newest),
            "pictures in capture order: {pair:?}"
        );
    }
    if let Some(first) = connection.first() {
        assert!(
            first.is_multiple_of(GOP),
            "a connection starts at a keyframe"
        );
    }
}

#[test]
fn pictures_decoded_at_the_receivers_are_never_younger_than_their_delay() {
    let name = "pictures_decoded_at_the_receivers_are_never_younger_than_their_delay";
    // One destination 2 s behind, whose connection drops once; one 3 s
    // behind.
    let mut run = Run::start(vec![
        Receiver::new(
            1,
            2,
            vec![
                Behavior {
                    close_after_media: Some(100),
                    ..Behavior::default()
                },
                Behavior::default(),
            ],
        ),
        Receiver::new(2, 3, vec![Behavior::default(), Behavior::default()]),
    ]);
    run.play_to(120);
    // A record damaged on its way to the medium: both cursors meet it.
    run.faults.damage.store(true, Ordering::Release);
    run.play_to(135);
    // The second destination turned off, and enabled again while live.
    let (second, url) = (run.receivers[1].id, run.receivers[1].url());
    run.session
        .as_mut()
        .unwrap()
        .stop_destination(second)
        .unwrap();
    run.play_to(165);
    run.session
        .as_mut()
        .unwrap()
        .start_destination(second, Ok(target(second, &url)), &|_, _| Ok(()))
        .unwrap();
    run.play_to(240);
    // The encoder restarts with other settings behind the delay.
    let restart = run.frame;
    run.restart_encoder();
    run.play_to(restart + 105);
    run.stop();

    for (receiver, session) in run.receivers.iter().flat_map(|receiver| {
        receiver
            .server
            .sessions()
            .into_iter()
            .map(move |s| (receiver, s))
    }) {
        assert!(
            session.of_type(9).len() > 1,
            "pictures reached every connection of {}",
            receiver.id.get()
        );
    }
    if !ffmpeg::available(name) {
        return;
    }
    let first = run.receivers[0].decode("privacy");
    let second = run.receivers[1].decode("privacy");
    assert!(first.len() >= 2, "the dropped connection came back");
    assert_eq!(second.len(), 2, "turned off once, enabled again once");
    for connection in first.iter().chain(&second) {
        assert!(!connection.is_empty(), "pictures on every connection");
        assert_ordered(connection);
        assert!(
            connection.iter().all(|&number| number < restart),
            "nothing of the other settings arrives on this connection"
        );
    }
    // The destination enabled at frame 165 started behind its cursor.
    let resumed = second[1][0];
    assert!(
        frame_ns(resumed) + 3_000_000_000 <= frame_ns(165) + 1_000_000_000,
        "enabled again at frame 165, it starts at frame {resumed}"
    );
}

#[test]
fn a_store_that_stops_answering_sends_nothing_captured_since() {
    let name = "a_store_that_stops_answering_sends_nothing_captured_since";
    let mut run = Run::start(vec![Receiver::new(1, 2, vec![Behavior::default()])]);
    run.play_to(120);
    run.faults.unreadable.store(true, Ordering::Release);
    run.play_to(150);
    assert_ne!(
        run.delay.readout().state.output,
        OutputState::Disabled,
        "never back to live"
    );
    // The disk answers again.
    run.faults.unreadable.store(false, Ordering::Release);
    run.play_to(200);
    run.stop();
    if !ffmpeg::available(name) {
        return;
    }
    let decoded = run.receivers[0].decode("unreadable");
    assert_eq!(decoded.len(), 1);
    assert_ne!(decoded[0].len(), 0, "pictures arrived before the fault");
    assert_ordered(&decoded[0]);
}
