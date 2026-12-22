//! The leak guard of Instant Delay as Go Live runs it (TASK.md 17.6a,
//! 17.6b; ADR-0282): time-marked frames go through the program
//! pipeline's tap, the store, the scheduler and the guard in front of
//! the lane, to an in-process RTMP server on loopback that reads each
//! frame's mark back. The connection drops once and reconnects, and the
//! encoder restarts with a new configuration behind the delay.
//!
//! The media clock is simulated. Whenever the test reads the server, the
//! clock has not moved since the frames it holds were released, so every
//! frame it decoded must have been captured at least the delay before the
//! clock then. After the restart nothing of the new configuration may
//! arrive: the lane is suspended and the readout says it failed, never
//! live.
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
use openrecord_application::ports::instant_delay::InstantDelayControl;
use openrecord_application::ports::muxing::{AudioTrackConfig, TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::live::delay::pumps::PlannedLane;
use openrecord_application::services::live::delay::InstantDelay;
use openrecord_application::services::packet_store::hook::StoreTap;
use openrecord_application::services::packet_store::MemoryMedium;
use openrecord_application::services::streaming::{
    AudioSelection, FixedJitter, StreamingConfig, StreamingService,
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
const DELAY_SECONDS: u32 = 2;
/// Seconds of stream written; fewer than 250 frames, so a fill byte names
/// one frame.
const SECONDS: i64 = 8;
const WAIT: Duration = Duration::from_secs(20);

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

#[test]
fn a_delayed_go_live_never_sends_a_frame_early_across_a_reconnect_and_an_encoder_restart() {
    const SWITCH: i64 = 4 * GOP;
    let server = FakeRtmp::start(vec![
        Behavior {
            close_after_media: Some(120),
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let clock = Arc::new(ManualMediaClock::new());
    let delay = InstantDelay::new(
        Arc::new(Memory),
        Arc::new(InMemoryPreferencesStore::default()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let streaming = service();
    let (session, lanes) = streaming
        .start_fed(
            vec![resolved(server.url("rtmp", "127.0.0.1", "live"))],
            h264_layout(true),
            &AudioSelection::all(),
            &|_, _| Ok(()),
            &[DestinationId::from_raw(DESTINATION)],
        )
        .expect("the stream starts");
    let target = StreamDelay::from_seconds(DELAY_SECONDS).unwrap();
    delay
        .start_delayed(
            DelaySizing {
                delay: target,
                video_kbps: 6_000,
                audio_kbps: 160,
                frames_per_second: 30,
            },
            lanes
                .fed
                .into_iter()
                .map(|lane| PlannedLane {
                    destination: DestinationId::from_raw(DESTINATION),
                    delay: target,
                    lane,
                })
                .collect(),
        )
        .expect("the delay starts");

    let delay_ns = i64::from(DELAY_SECONDS) * 1_000_000_000;
    // Every frame the server decoded so far was captured at least the
    // delay before `now`, the clock since it was released.
    let check = |now: i64| {
        let mut newest = None;
        for connection in server.sessions() {
            for message in frames(&connection) {
                let frame = frame_of(message);
                assert!(
                    frame_ns(frame) + delay_ns <= now,
                    "frame {frame} arrived {} ns after its capture",
                    now - frame_ns(frame)
                );
                newest = newest.max(Some(frame));
            }
        }
        newest
    };

    let mut tap = StoreTap::new(
        delay.hook(),
        tracks(),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let mut audio = 0;
    let mut stored = 0_u64;
    for frame in 0..(SECONDS * GOP) {
        if frame == SWITCH {
            // The encoder restarts with another configuration: a new
            // pipeline taps the store and begins a new epoch.
            tap = StoreTap::new(
                delay.hook(),
                tracks(),
                Arc::clone(&clock) as Arc<dyn MediaClock>,
            );
        }
        let now = frame_ns(frame);
        clock.set(Timestamp::from_nanos(now)).unwrap();
        while audio_ns(audio) <= now {
            let at = Timestamp::new(audio * 1_024, 48_000);
            tap.offer_audio(
                0,
                &EncodedPacket {
                    video_codec: None,
                    framing: PacketFraming::Raw,
                    data: Bytes::from(vec![0x21; 200]),
                    pts: at,
                    dts: at,
                    is_keyframe: true,
                },
            );
            audio += 1;
            stored += 1;
        }
        let keyframe = frame % GOP == 0;
        let at = Timestamp::new(frame * 3_000, 90_000);
        let size = if keyframe { 8 * 1024 } else { 1024 };
        tap.offer_video(&EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(annex_b_frame(keyframe, size, fill(frame))),
            pts: at,
            dts: at,
            is_keyframe: keyframe,
        });
        stored += 1;
        wait("the store to take the frame", || {
            delay
                .hook()
                .status()
                .store
                .is_some_and(|stats| stats.packets >= stored)
        });
        // Let the scheduler pump at this time a few times over, then read
        // what reached the server.
        std::thread::sleep(Duration::from_millis(15));
        check(now);
    }
    let end = frame_ns(SECONDS * GOP - 1);
    // Only what the server got before plays again, never the new session.
    wait("the lane to fall back", || {
        delay.readout().state.output == OutputState::ProtectedFallback
    });
    let readout = delay.readout();
    assert_eq!(readout.state.protection, ProtectionState::Active);
    std::thread::sleep(Duration::from_millis(100));
    let newest = check(end).expect("frames arrived");
    assert!(
        newest < SWITCH,
        "frame {newest} of the new configuration arrived"
    );

    delay.end();
    session.stop();
    let sessions = server.sessions();
    assert!(sessions.len() >= 2, "the connection dropped and came back");
    for connection in &sessions {
        let video = frames(connection);
        let Some(first) = video.first() else {
            continue;
        };
        assert_eq!(
            first.payload[0], 0x17,
            "each connection starts at a keyframe"
        );
        assert_eq!(frame_of(first) % GOP, 0);
        for pair in video.windows(2) {
            assert!(pair[1].timestamp > pair[0].timestamp);
        }
    }
    assert!(
        !frames(&sessions[1]).is_empty(),
        "frames arrived after the reconnect"
    );
}
