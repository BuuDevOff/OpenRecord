//! The delay taken on, raised, lowered and let go while a stream runs
//! (TASK.md 17.5b to 17.5e, ADR-0300), over `RtmpTransport` to an
//! in-process fake server on loopback: one connection from start to end,
//! whose times only grow, and nothing captured since the delay was asked
//! arrives before its capture time plus the delay in force.
//!
//! The media clock is simulated, so a loaded machine slows the test down
//! instead of changing what it shows. The producers push to the stream and
//! the program's tap to the store, as the fan-out does.
#![allow(clippy::too_many_lines)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayedStop, InstantDelayControl,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, StreamPacket};
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::live::delay::plan::StreamedDestination;
use openrecord_application::services::live::delay::{Handover, InstantDelay, StreamShape};
use openrecord_application::services::packet_store::hook::StoreTap;
use openrecord_application::services::packet_store::MemoryMedium;
use openrecord_application::services::streaming::{
    AudioSelection, FixedJitter, StreamSession, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState};
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, MediaClock, Timestamp};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, config, h264_layout, KEY};

const DESTINATION: u64 = 7;
/// Frames between keyframes: one second at 30 fps.
const GOP: i64 = 30;
const WAIT: Duration = Duration::from_secs(20);
/// An AAC frame at 48 kHz, 21.3 ms, down.
const AAC_FRAME_MS: i64 = 21;

fn frame_ns(frame: i64) -> i64 {
    frame * 1_000_000_000 / 30
}

fn audio_ns(frame: i64) -> i64 {
    frame * 1_024 * 1_000_000_000 / 48_000
}

/// The fill byte of video frame `frame`'s slice: names the frame, and is
/// never 0, which Annex B would read as trailing zeros.
fn fill(frame: i64) -> u8 {
    u8::try_from(1 + frame % 250).unwrap()
}

/// The frame an FLV AVC body from `annex_b_frame` carries.
fn frame_of(message: &Message) -> i64 {
    i64::from(message.payload[10]) - 1
}

/// The tracks the pipeline stores: the video, then the stream's audio.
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
            name: String::new(),
            language: *b"und",
            default: false,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }),
    ]
}

/// The delay's storage in memory.
#[derive(Debug)]
struct Memory;

impl DelayStorage for Memory {
    fn check(&self, _sizing: &DelaySizing) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, _sizing: &DelaySizing) -> Result<Box<dyn PacketMedium>, MediumError> {
        Ok(Box::new(MemoryMedium::new(32 * 1024 * 1024)))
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

/// The payload of AAC frame `index`, which it carries.
fn sound(index: i64) -> Vec<u8> {
    let mut data = vec![0x21; 200];
    data[..8].copy_from_slice(&index.to_be_bytes());
    data
}

/// The capture time of the AAC frame in an audio message, or `None` for
/// the sequence header.
fn sound_of(message: &Message) -> Option<i64> {
    let data = message.payload.get(2..10)?;
    (message.payload[1] == 1).then(|| audio_ns(i64::from_be_bytes(data.try_into().unwrap())))
}

/// How far the sound a server got is from the picture it plays with, in
/// milliseconds, at the worst and in the order of the stream's times: each
/// AAC frame against the pictures shown while it is heard, as captured and
/// as sent. Every splice between contents of another age is in it.
fn worst_av_offset(session: &Session) -> i64 {
    let shift = |sent: u32, captured_ns: i64| i64::from(sent) - captured_ns / 1_000_000;
    let video: Vec<(u32, i64)> = frames(session)
        .into_iter()
        .map(|message| (message.timestamp, frame_ns(frame_of(message))))
        .collect();
    let mut worst = 0;
    for message in session.of_type(8) {
        let Some(captured) = sound_of(message) else {
            continue;
        };
        let at = i64::from(message.timestamp);
        let near = video
            .iter()
            .filter(|(sent, _)| (i64::from(*sent) - at).abs() <= 34)
            .map(|(sent, picture)| {
                (shift(message.timestamp, captured) - shift(*sent, *picture)).abs()
            })
            .min();
        worst = worst.max(near.expect("a picture while the sound is heard"));
    }
    worst
}

/// Where each content of another age begins: how far, in milliseconds, its
/// first sound is from its first picture on the stream's times, and how far
/// from it as captured. One entry per splice, the first picture excluded.
fn splices(session: &Session) -> Vec<(i64, i64)> {
    let shift = |sent: u32, captured_ns: i64| i64::from(sent) - captured_ns / 1_000_000;
    let video = frames(session);
    video
        .windows(2)
        .filter(|pair| frame_of(pair[1]) != frame_of(pair[0]) + 1)
        .map(|pair| {
            let first = pair[1];
            let picture = shift(first.timestamp, frame_ns(frame_of(first)));
            session
                .of_type(8)
                .into_iter()
                .filter_map(|message| {
                    let offset = shift(message.timestamp, sound_of(message)?) - picture;
                    let after = i64::from(message.timestamp) - i64::from(first.timestamp);
                    Some((after, offset))
                })
                // The sound of that content, not of the one before.
                .filter(|(_, offset)| offset.abs() <= AAC_FRAME_MS)
                .min_by_key(|(after, _)| after.abs())
                .expect("a sound with the content that begins")
        })
        .collect()
}

/// Video messages carrying frames, not the sequence header.
fn frames(session: &Session) -> Vec<&Message> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A stream to the fake server, its producers, its tap and its delay.
struct Rig {
    server: FakeRtmp,
    clock: Arc<ManualMediaClock>,
    delay: InstantDelay,
    session: StreamSession,
    tap: StoreTap,
    frame: i64,
    audio: i64,
    /// Frames of the server read so far.
    seen: usize,
}

impl Rig {
    /// A stream that starts live, without a delay.
    fn live() -> Self {
        let server = FakeRtmp::start(vec![Behavior::default()]);
        let clock = Arc::new(ManualMediaClock::new());
        let delay = InstantDelay::new(
            Arc::new(Memory),
            Arc::new(InMemoryPreferencesStore::default()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        delay.streams_to(&[StreamedDestination {
            destination: DestinationId::from_raw(DESTINATION),
            exposure: Exposure::Public,
            relay: false,
        }]);
        let (session, lanes) = service()
            .start_fed(
                vec![resolved(server.url("rtmp", "127.0.0.1", "live"))],
                h264_layout(true),
                &AudioSelection::all(),
                &|_, _| Ok(()),
                &[],
            )
            .expect("the stream starts");
        let live = lanes
            .live
            .into_iter()
            .map(|lane| Box::new(lane) as Box<dyn Handover>)
            .collect();
        delay.start_undelayed_with(
            StreamShape {
                sizing: DelaySizing {
                    delay: StreamDelay::OFF,
                    video_kbps: 6_000,
                    audio_kbps: 160,
                    frames_per_second: 30,
                },
                audio: 1,
            },
            live,
        );
        let tap = StoreTap::new(
            delay.hook(),
            tracks(),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        let rig = Self {
            server,
            clock,
            delay,
            session,
            tap,
            frame: 0,
            audio: 0,
            seen: 0,
        };
        wait("the connection", || {
            matches!(
                status(&rig.session.statuses()).status,
                LinkStatus::Live { .. }
            )
        });
        rig
    }

    fn now(&self) -> i64 {
        frame_ns(self.frame - 1)
    }

    /// Encode one frame and the audio before it, for the producers and the
    /// store, and wait until both are done with it.
    fn step(&mut self) {
        let frame = self.frame;
        self.clock
            .set(Timestamp::from_nanos(frame_ns(frame)))
            .unwrap();
        let before = self.stored();
        let mut offered = 0;
        while audio_ns(self.audio) <= frame_ns(frame) {
            let at = Timestamp::new(self.audio * 1_024, 48_000);
            let packet = EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(sound(self.audio)),
                pts: at,
                dts: at,
                is_keyframe: true,
            };
            self.tap.offer_audio(0, &packet);
            self.session.push(StreamPacket::audio(0, packet));
            self.audio += 1;
            offered += 1;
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
        self.tap.offer_video(&packet);
        self.session.push(StreamPacket::video(packet));
        offered += 1;
        self.frame += 1;
        if let Some(before) = before {
            wait("the store to take the frame", || {
                self.stored().is_some_and(|now| now >= before + offered)
            });
        }
        // The scheduler runs at this time a few times over.
        std::thread::sleep(Duration::from_millis(12));
    }

    fn stored(&self) -> Option<u64> {
        self.delay.hook().status().store.map(|stats| stats.packets)
    }

    fn command(&self, seconds: u32) {
        let target = StreamDelay::from_seconds(seconds).unwrap();
        self.delay
            .command(DelayCommand::Target(target), true)
            .expect("taken");
    }

    /// The frames that arrived since the last call, once everything sent
    /// arrived.
    fn arrived(&mut self) -> Vec<i64> {
        wait("everything sent to arrive", || {
            let counters = status(&self.session.statuses()).counters;
            let sessions = self.server.sessions();
            counters.queued_bytes == 0
                && sessions
                    .first()
                    .is_some_and(|got| frames(got).len() as u64 >= counters.video_frames_sent)
        });
        let sessions = self.server.sessions();
        let all: Vec<i64> = frames(&sessions[0]).into_iter().map(frame_of).collect();
        let new = all[self.seen..].to_vec();
        self.seen = all.len();
        new
    }

    /// Step until the readout says the delay is built, at most `limit`
    /// frames: no frame captured at or after `boundary` arrives before its
    /// capture time plus `delay` seconds. Every frame that arrived.
    fn build(&mut self, boundary: i64, delay: i64, limit: i64) -> Vec<i64> {
        let mut arrived = Vec::new();
        for _ in 0..limit {
            self.step();
            let now = self.now();
            for frame in self.arrived() {
                assert!(
                    frame_ns(frame) < boundary || frame_ns(frame) + delay * 1_000_000_000 <= now,
                    "frame {frame} arrived {} ns after its capture",
                    now - frame_ns(frame)
                );
                arrived.push(frame);
            }
            let readout = self.delay.readout();
            if readout.state.output == OutputState::Delayed
                && readout.target.seconds() == u32::try_from(delay).unwrap()
            {
                assert_eq!(readout.state.protection, ProtectionState::Active);
                return arrived;
            }
        }
        panic!("a delay of {delay} s was not built in {limit} frames");
    }
}

#[test]
fn a_delay_is_taken_raised_lowered_and_let_go_on_one_rtmp_connection() {
    let mut rig = Rig::live();
    for _ in 0..(GOP + 10) {
        rig.step();
    }
    wait("the live frames", || {
        frames(&rig.server.sessions()[0]).len() == usize::try_from(GOP + 10).unwrap()
    });
    assert_eq!(rig.arrived().len(), usize::try_from(GOP + 10).unwrap());
    assert!(!rig.delay.hook().status().active, "nothing stored so far");

    // Taken on while live: what is captured from now on waits a second.
    let boundary = rig.now() + 1;
    rig.command(1);
    rig.build(boundary, 1, 3 * GOP);

    // Raised: the server gets again what it had, then the rest, 2 s old.
    rig.arrived();
    let had = rig.now();
    rig.command(2);
    let arrived = rig.build(boundary, 2, 3 * GOP);
    assert!(
        arrived
            .iter()
            .any(|frame| frame_ns(*frame) + 1_000_000_000 <= had),
        "nothing filled in: {arrived:?}"
    );

    // Lowered by a skip, then back to live.
    rig.command(1);
    rig.build(boundary, 1, GOP);
    rig.delay
        .command(DelayCommand::ReturnToLive, true)
        .expect("taken");
    wait("the delay to be off", || {
        rig.delay.readout().state.output == OutputState::Disabled
    });
    for _ in 0..5 {
        rig.step();
    }
    let newest = rig.arrived().into_iter().max().expect("frames");
    assert!(
        rig.now() - frame_ns(newest) <= 1_100_000_000,
        "at most one group of frames behind"
    );

    rig.delay.end();
    let report = rig.session.stop();
    let counters = status(&report.destinations).counters;
    assert_eq!(counters.rejected, 0, "{counters:?}");
    assert_eq!(counters.reconnects, 0, "{counters:?}");
    let sessions = rig.server.sessions();
    assert_eq!(sessions.len(), 1, "one connection all along");
    let video = frames(&sessions[0]);
    for pair in video.windows(2) {
        assert!(pair[1].timestamp > pair[0].timestamp, "times only grow");
        // Within a segment frames follow each other; a new one begins at a
        // keyframe.
        assert!(
            frame_of(pair[1]) == frame_of(pair[0]) + 1 || frame_of(pair[1]) % GOP == 0,
            "frame {} after {}",
            frame_of(pair[1]),
            frame_of(pair[0])
        );
    }
    let audio = sessions[0].of_type(8);
    for pair in audio.windows(2) {
        assert!(pair[1].timestamp >= pair[0].timestamp);
    }
    let offset = worst_av_offset(&sessions[0]);
    println!("sound at most {offset} ms from its picture, splices included");
    // One AAC frame, 21.3 ms, and the rounding of two times to RTMP's.
    assert!(offset <= 23, "{offset} ms between sound and picture");
    // The measure holds splices, and each content begins with its own
    // sound: less than two AAC frames from its first picture (ADR-0213).
    let splices = splices(&sessions[0]);
    println!("first sound of each content (ms after its picture, offset): {splices:?}");
    assert!(splices.len() >= 3, "{splices:?}");
    for (after, offset) in &splices {
        assert!(after.abs() <= 2 * AAC_FRAME_MS + 2, "{splices:?}");
        assert!(offset.abs() <= 2, "{splices:?}");
    }
}

#[test]
fn a_delayed_stream_that_finishes_sends_its_last_frame_and_nothing_captured_after() {
    let mut rig = Rig::live();
    for _ in 0..10 {
        rig.step();
    }
    let boundary = rig.now() + 1;
    rig.command(1);
    rig.build(boundary, 1, 3 * GOP);
    let last = rig.frame - 1;
    assert!(rig.delay.stop_lanes(DelayedStop::Finish, None));
    wait("the countdown", || rig.delay.readout().countdown.is_some());
    for _ in 0..(3 * GOP) {
        rig.step();
        if rig.delay.played_out().is_some_and(|played| played.whole) {
            break;
        }
    }
    let played = rig.delay.played_out().expect("it played out");
    assert!(played.whole);
    assert_eq!(played.destinations, [DestinationId::from_raw(DESTINATION)]);
    let newest = rig.arrived().into_iter().max().expect("frames");
    assert_eq!(newest, last, "to the last frame before the command");
    rig.delay.end();
    rig.session.stop();
}
