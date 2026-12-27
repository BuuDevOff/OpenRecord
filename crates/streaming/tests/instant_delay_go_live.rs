//! Instant Delay as Go Live runs it (ADR-0258): the program pipeline's
//! tap writes the delay's store, the scheduler thread feeds the
//! destination through `StreamingService` and `RtmpTransport` to an
//! in-process fake server on loopback, and the store lets go at the end.
//!
//! The media clock is simulated, so a loaded machine slows the test down
//! instead of changing what it shows: the server gets the sequence
//! headers, then a stored keyframe, frames in stored order with
//! timestamps that only grow, and nothing captured less than the delay
//! before the clock's last time.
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
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus};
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
const SECONDS: i64 = 7;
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

fn wait(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_delayed_go_live_sends_stored_frames_no_newer_than_the_delay_over_rtmp() {
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let clock = Arc::new(ManualMediaClock::new());
    let delay = InstantDelay::new(
        Arc::new(Memory),
        Arc::new(InMemoryPreferencesStore::default()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    assert!(!delay.hook().status().active);

    // Go Live with the destination handed over to a cursor, then the
    // delay starts: the store wakes and the scheduler runs.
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
    assert!(delay.hook().status().active);

    // The pipeline's tap writes the store on the simulated clock.
    let mut tap = StoreTap::new(
        delay.hook(),
        tracks(),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    );
    let mut audio = 0;
    let mut stored = 0_u64;
    for frame in 0..(SECONDS * GOP) {
        clock.set(Timestamp::from_nanos(frame_ns(frame))).unwrap();
        while audio_ns(audio) <= frame_ns(frame) {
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
        // The writer stored it, and the lane sent what was due.
        wait("the store to take the frame", || {
            delay
                .hook()
                .status()
                .store
                .is_some_and(|stats| stats.packets >= stored)
        });
        wait("the lane to send what was due", || {
            status(&session.statuses()).counters.queued_ms <= 100
        });
        let readout = delay.readout();
        assert_eq!(readout.target, target);
        if frame_ns(frame) < i64::from(DELAY_SECONDS) * 1_000_000_000 {
            assert_eq!(readout.state.output, OutputState::Priming, "{readout:?}");
            assert_eq!(readout.state.protection, ProtectionState::Requested);
        } else {
            // The clock waits for the scheduler to start the output: one that
            // starts late stays that much further behind, to the end.
            wait("the delayed output to start", || {
                delay.readout().state.output == OutputState::Delayed
            });
        }
    }
    let last = SECONDS * GOP - 1;
    wait("the delay to be built", || {
        let readout = delay.readout();
        readout.state.output == OutputState::Delayed
            && readout.state.protection == ProtectionState::Active
    });
    // Everything due at the clock's last time reaches the server.
    let newest_due = last - i64::from(DELAY_SECONDS) * GOP;
    let sessions = server.wait_until(WAIT, |sessions| {
        sessions.first().is_some_and(|session| {
            frames(session)
                .last()
                .is_some_and(|message| frame_of(message) >= newest_due - 1)
        })
    });
    assert!(matches!(
        status(&session.statuses()).status,
        LinkStatus::Live { .. }
    ));
    assert!(!session.wants_keyframe(), "the encoder is never asked");

    delay.end();
    let report = session.stop();
    assert!(!delay.hook().status().active, "the store sleeps again");
    let counters = status(&report.destinations).counters;
    assert_eq!(counters.rejected, 0, "{counters:?}");
    assert_eq!(counters.congestion_events, 0, "{counters:?}");

    let connection = &sessions[0];
    let media = connection.media();
    assert_eq!(
        (media[0].type_id, media[0].payload[1], media[0].timestamp),
        (9, 0, 0),
        "the video sequence header first"
    );
    let video = frames(connection);
    assert_eq!(video[0].payload[0], 0x17, "a stored keyframe first");
    assert_eq!(frame_of(video[0]) % GOP, 0);
    for pair in video.windows(2) {
        assert!(pair[1].timestamp > pair[0].timestamp);
        assert_eq!(
            frame_of(pair[1]),
            frame_of(pair[0]) + 1,
            "frames in stored order"
        );
    }
    // Nothing captured less than the delay before the clock's last time.
    let newest_sent = video.iter().map(|message| frame_of(message)).max().unwrap();
    assert!(
        newest_sent <= newest_due,
        "frame {newest_sent} sent; at most frame {newest_due} was the delay old"
    );
}
