//! The delay of one channel changed while the stream runs (TASK.md 17.12a,
//! ADR-0420), over `RtmpTransport` to two in-process fake servers on
//! loopback: one channel is taken over, raised, lowered and let go, while
//! the other keeps what it plays. Each server sees one connection from start
//! to end, whose times only grow, and no channel gets a frame before its
//! capture time plus its own delay.
//!
//! The media clock is simulated, so a loaded machine slows the test down
//! instead of changing what it shows.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{EncodedPacket, PacketFraming, VideoCodec};
use openrecord_application::ports::instant_delay::{
    ChannelDelayReadout, DelayCommand, DelayCommandError, InstantDelayControl,
};
use openrecord_application::ports::muxing::{TrackConfig, VideoTrackConfig};
use openrecord_application::ports::packet_store::{
    DelaySizing, DelayStorage, MediumError, PacketMedium,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::streaming::{LinkStatus, StreamPacket};
use openrecord_application::services::delay_multistream::{Exposure, MinimumNote};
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
use openrecord_domain::stream::delay::state::OutputState;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_media_core::{ColorSpace, FrameRate, ManualMediaClock, MediaClock, Timestamp};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, config, h264_layout, KEY};

/// The channel whose delay changes, and the other one.
const ONE: usize = 0;
const OTHER: usize = 1;
/// Frames between keyframes: one second at 30 fps.
const GOP: i64 = 30;
const SECOND: i64 = 1_000_000_000;
const WAIT: Duration = Duration::from_secs(20);

fn id(channel: usize) -> DestinationId {
    DestinationId::from_raw(channel as u64 + 1)
}

fn frame_ns(frame: i64) -> i64 {
    frame * SECOND / 30
}

fn seconds(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

/// The frame an FLV AVC body from `annex_b_frame` carries: its fill byte.
fn frame_of(message: &Message) -> i64 {
    i64::from(message.payload[10]) - 1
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

fn resolved(channel: usize, server: &FakeRtmp) -> ResolvedTarget {
    let destination = id(channel);
    (
        destination,
        Ok(PublishTarget {
            destination,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: server.url("rtmp", "127.0.0.1", "live"),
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

/// A stream of two public channels that starts live, without a delay.
struct Rig {
    servers: [FakeRtmp; 2],
    preferences: Arc<InMemoryPreferencesStore>,
    clock: Arc<ManualMediaClock>,
    delay: InstantDelay,
    session: StreamSession,
    tap: StoreTap,
    frame: i64,
    /// Frames of each server read so far.
    seen: [usize; 2],
    /// What each channel must be behind now, in seconds, for what was
    /// captured from the time given on.
    bound: [(i64, i64); 2],
}

impl Rig {
    fn live() -> Self {
        let servers = [ONE, OTHER].map(|_| FakeRtmp::start(vec![Behavior::default()]));
        let clock = Arc::new(ManualMediaClock::new());
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let delay = InstantDelay::new(
            Arc::new(Memory),
            Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        delay.streams_to(&[ONE, OTHER].map(|channel| StreamedDestination {
            destination: id(channel),
            exposure: Exposure::Public,
            relay: false,
        }));
        let targets = [ONE, OTHER].map(|channel| resolved(channel, &servers[channel]));
        let (session, lanes) = service()
            .start_fed(
                targets.into(),
                h264_layout(false),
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
                    audio_kbps: 0,
                    frames_per_second: 30,
                },
                audio: 0,
            },
            live,
        );
        let tap = StoreTap::new(
            delay.hook(),
            vec![TrackConfig::Video(VideoTrackConfig {
                codec: VideoCodec::H264,
                width: 1280,
                height: 720,
                frame_rate: FrameRate::FPS_30,
                timescale: 90_000,
                codec_config: None,
                color_space: ColorSpace::BT709_SDR,
            })],
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        );
        let rig = Self {
            servers,
            preferences,
            clock,
            delay,
            session,
            tap,
            frame: 0,
            seen: [0; 2],
            bound: [(0, 0); 2],
        };
        wait("the connections", || {
            let statuses = rig.session.statuses();
            statuses
                .iter()
                .all(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
        rig
    }

    fn now(&self) -> i64 {
        frame_ns(self.frame - 1)
    }

    fn stored(&self) -> Option<u64> {
        self.delay.hook().status().store.map(|stats| stats.packets)
    }

    /// Encode one frame for the producers and the store, wait until the
    /// servers have what was sent, and check that nothing came early. The
    /// frames each got.
    fn step(&mut self) -> [Vec<i64>; 2] {
        let frame = self.frame;
        self.clock
            .set(Timestamp::from_nanos(frame_ns(frame)))
            .unwrap();
        let before = self.stored();
        let keyframe = frame % GOP == 0;
        let at = Timestamp::new(frame * 3_000, 90_000);
        // Never 0, which Annex B would read as trailing zeros.
        let fill = u8::try_from(frame + 1).expect("at most 255 frames in a test");
        let packet = EncodedPacket {
            video_codec: Some(VideoCodec::H264),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(annex_b_frame(keyframe, 1024, fill)),
            pts: at,
            dts: at,
            is_keyframe: keyframe,
        };
        self.tap.offer_video(&packet);
        self.session.push(StreamPacket::video(packet));
        self.frame += 1;
        if let Some(before) = before {
            wait("the store to take the frame", || {
                self.stored().is_some_and(|now| now > before)
            });
        }
        // The scheduler runs at this time a few times over.
        std::thread::sleep(Duration::from_millis(12));
        [ONE, OTHER].map(|channel| self.arrived(channel))
    }

    fn arrived(&mut self, channel: usize) -> Vec<i64> {
        wait("everything sent to arrive", || {
            let statuses = self.session.statuses();
            let status = statuses
                .iter()
                .find(|status| status.destination == id(channel))
                .expect("the channel");
            let sessions = self.servers[channel].sessions();
            status.counters.queued_bytes == 0
                && sessions.first().is_some_and(|got| {
                    frames(got).len() as u64 >= status.counters.video_frames_sent
                })
        });
        let sessions = self.servers[channel].sessions();
        let all: Vec<i64> = frames(&sessions[0]).into_iter().map(frame_of).collect();
        let new = all[self.seen[channel]..].to_vec();
        self.seen[channel] = all.len();
        let (from, behind) = self.bound[channel];
        for &frame in &new {
            assert!(
                frame_ns(frame) < from || frame_ns(frame) + behind * SECOND <= self.now(),
                "channel {channel}: frame {frame} arrived {} ns after its capture",
                self.now() - frame_ns(frame)
            );
        }
        new
    }

    fn set(&self, delay: u32, confirmed: bool) -> Result<(), DelayCommandError> {
        self.delay.set_channel(id(ONE), seconds(delay), confirmed)
    }

    fn readout(&self, channel: usize) -> ChannelDelayReadout {
        let all = self.delay.channels().channels;
        *all.iter()
            .find(|readout| readout.destination == id(channel))
            .expect("the channel")
    }

    /// Step until `channel` plays `delay` seconds behind, or live at 0. The
    /// frames each channel got meanwhile.
    fn reach(&mut self, channel: usize, delay: u32) -> [Vec<i64>; 2] {
        let output = if delay == 0 {
            OutputState::Disabled
        } else {
            OutputState::Delayed
        };
        let mut got = [Vec::new(), Vec::new()];
        for _ in 0..3 * GOP {
            for (all, new) in got.iter_mut().zip(self.step()) {
                all.extend(new);
            }
            let readout = self.readout(channel);
            if readout.output == output && readout.played == seconds(delay) {
                return got;
            }
        }
        panic!("channel {channel} did not reach {delay} s");
    }

    /// Each server saw one connection, whose times only grow and whose
    /// frames follow each other or begin again at a keyframe.
    fn end(self) {
        self.delay.end();
        let report = self.session.stop();
        for status in &report.destinations {
            assert_eq!(status.counters.rejected, 0, "{status:?}");
            assert_eq!(status.counters.reconnects, 0, "{status:?}");
        }
        for server in &self.servers {
            let sessions = server.sessions();
            assert_eq!(sessions.len(), 1, "one connection all along");
            for pair in frames(&sessions[0]).windows(2) {
                assert!(pair[1].timestamp > pair[0].timestamp, "times only grow");
                let (before, after) = (frame_of(pair[0]), frame_of(pair[1]));
                assert!(
                    after == before + 1 || after % GOP == 0,
                    "frame {after} after {before}"
                );
            }
        }
    }
}

/// That `got` holds every frame up to `newest`, in order, from its first.
fn unbroken(got: &[i64], newest: i64) {
    assert!(got.windows(2).all(|pair| pair[1] == pair[0] + 1), "{got:?}");
    assert_eq!(got.last(), Some(&newest));
}

#[test]
fn one_channel_is_taken_over_raised_lowered_and_let_go_while_the_other_streams_live() {
    let mut rig = Rig::live();
    for _ in 0..10 {
        rig.step();
    }
    assert!(!rig.delay.hook().status().active, "nothing stored so far");

    // Taken over while it streams live; the other goes on with the
    // producers, frame by frame.
    let from = rig.now() + 1;
    assert_eq!(rig.set(1, false), Ok(()));
    rig.bound[ONE] = (from, 1);
    let mut other = rig.reach(ONE, 1)[OTHER].clone();
    assert_eq!(rig.readout(OTHER).played, StreamDelay::OFF);
    assert_eq!(rig.delay.live_destinations(), [id(OTHER)]);

    // Raised, then lowered.
    assert_eq!(rig.set(2, false), Ok(()));
    rig.bound[ONE] = (from, 2);
    other.extend(&rig.reach(ONE, 2)[OTHER]);
    assert_eq!(rig.set(1, false), Ok(()));
    rig.bound[ONE] = (from, 1);
    other.extend(&rig.reach(ONE, 1)[OTHER]);

    // Turned off: live again, at most one group of frames behind.
    assert_eq!(rig.set(0, false), Ok(()));
    rig.bound[ONE] = (from, 0);
    other.extend(&rig.reach(ONE, 0)[OTHER]);
    let mut newest = 0;
    for _ in 0..5 {
        let [one, two] = rig.step();
        newest = one.into_iter().max().unwrap_or(newest);
        other.extend(two);
    }
    assert!(rig.now() - frame_ns(newest) <= SECOND + SECOND / 10);

    unbroken(&other, rig.frame - 1);
    assert_eq!(rig.delay.live_destinations(), [id(OTHER)]);
    // Saved for the next stream, each its own.
    let saved = rig.preferences.delay_plan().unwrap().expect("saved");
    assert!(saved.per_destination);
    rig.end();
}

#[test]
fn separate_delays_start_from_the_one_in_force_and_a_delay_for_all_ends_them() {
    let mut rig = Rig::live();
    rig.step();
    let from = rig.now() + 1;
    let all = |rig: &Rig, delay, confirmed| {
        let command = DelayCommand::Target(seconds(delay));
        rig.delay.command(command, confirmed)
    };
    assert_eq!(all(&rig, 1, false), Ok(()));
    rig.bound = [(from, 1); 2];
    rig.reach(OTHER, 1);

    // The other keeps the second it plays, without a break, and it is
    // saved as its own.
    assert_eq!(rig.set(2, false), Ok(()));
    rig.bound[ONE] = (from, 2);
    let got = rig.reach(ONE, 2);
    unbroken(&got[OTHER], *got[OTHER].last().expect("frames"));
    assert_eq!(rig.readout(OTHER).played, seconds(1));
    let saved = rig.preferences.delay_plan().unwrap().expect("saved");
    assert_eq!(
        [ONE, OTHER].map(|channel| saved.asked(id(channel), StreamDelay::OFF)),
        [seconds(2), seconds(1)]
    );

    // One for all again: both at 1 s, and saved so.
    assert_eq!(all(&rig, 1, false), Ok(()));
    rig.bound[ONE] = (from, 1);
    rig.reach(ONE, 1);
    assert_eq!(rig.readout(OTHER).played, seconds(1));
    assert!(!rig.delay.channels().separate);

    // Separate, then back to live: both.
    assert_eq!(rig.set(2, false), Ok(()));
    let live = rig.delay.command(DelayCommand::ReturnToLive, true);
    assert_eq!(live, Ok(()));
    rig.bound = [(from, 0); 2];
    rig.reach(ONE, 0);
    rig.reach(OTHER, 0);
    let saved = rig.preferences.delay_preferences().unwrap().expect("saved");
    assert_eq!(saved.target, StreamDelay::OFF);
    assert!(!rig.delay.channels().separate);
    rig.end();
}

#[test]
fn the_minimum_and_the_question_of_a_large_drop_are_for_that_channel_alone() {
    let mut rig = Rig::live();
    rig.step();
    let from = rig.now() + 1;
    assert_eq!(rig.set(20, false), Ok(()));
    rig.bound[ONE] = (from, 20);
    rig.step();
    // From 20 s: asked first, and nothing changes meanwhile.
    assert_eq!(rig.set(1, false), Err(DelayCommandError::NeedsConfirmation));
    rig.step();
    assert_eq!(rig.readout(ONE).asked, seconds(20));

    // A minimum saved while the stream runs is for the next one, and for
    // the channel changed now: it plays 2 s, the other stays live.
    let mut plan = rig.preferences.delay_plan().unwrap().expect("saved");
    plan.minimum = seconds(2);
    rig.preferences.save_delay_plan(&plan).unwrap();
    assert_eq!(rig.set(1, true), Ok(()));
    rig.bound[ONE] = (from, 2);
    let mut other = rig.reach(ONE, 2)[OTHER].clone();
    let raised = rig.readout(ONE);
    assert_eq!(raised.asked, seconds(1));
    let minimum = seconds(2);
    assert_eq!(raised.minimum, Some(MinimumNote::Raised { minimum }));
    // Off is no way below it either.
    assert_eq!(rig.set(0, false), Ok(()));
    for _ in 0..10 {
        other.extend(&rig.step()[OTHER]);
    }
    assert_eq!(rig.readout(ONE).played, minimum);
    assert_eq!(rig.readout(OTHER).played, StreamDelay::OFF);
    unbroken(&other, rig.frame - 1);
    rig.end();
}
