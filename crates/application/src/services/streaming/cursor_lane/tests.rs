//! A lane handed over to a cursor before its worker starts: the
//! producers' packets leave it out, going live, reconnecting and a resync
//! ask the feed for a seek and never the encoder, and a lane is handed
//! over once.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, Timestamp};

use super::super::{CongestionPolicy, FixedJitter, StreamingConfig};
use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::streaming::{
    AbortSignal, AudioTrackInfo, LinkStatus, NalFraming, PublishConnection, PublishError,
    PublishTransport, StreamFailure, StreamLayout, Track, TransportCaps, VideoTrackInfo,
};
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_domain::stream::ReconnectPolicy;

const WAIT: Duration = Duration::from_secs(10);
const FED: u64 = 1;
const LIVE: u64 = 2;

const CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

/// What each destination's connections sent: connection number, track,
/// dts in ms.
type Sent = HashMap<u64, Vec<(usize, Track, i64)>>;

/// Connections that keep what they send. The first connection of a
/// destination in `drop_first` fails at its third packet; one in `block`
/// holds every send until the abort.
#[derive(Debug, Default)]
struct Recorder {
    sent: std::sync::Arc<Mutex<Sent>>,
    connects: Mutex<HashMap<u64, usize>>,
    drop_first: Vec<u64>,
    block: Vec<u64>,
}

impl Recorder {
    fn sent(&self, destination: u64) -> Vec<(usize, Track, i64)> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&destination)
            .cloned()
            .unwrap_or_default()
    }
}

impl PublishTransport for Recorder {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        (protocol == Protocol::Rtmp).then_some(CAPS)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        _layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let destination = target.destination.get();
        let number = {
            let mut connects = self.connects.lock().unwrap_or_else(PoisonError::into_inner);
            let count = connects.entry(destination).or_default();
            *count += 1;
            *count
        };
        Ok(Box::new(Recording {
            destination,
            number,
            fail_at: (number == 1 && self.drop_first.contains(&destination)).then_some(2),
            block: self.block.contains(&destination),
            abort: abort.clone(),
            sends: 0,
            sent: std::sync::Arc::clone(&self.sent),
        }))
    }
}

#[derive(Debug)]
struct Recording {
    destination: u64,
    number: usize,
    fail_at: Option<usize>,
    block: bool,
    abort: AbortSignal,
    sends: usize,
    sent: std::sync::Arc<Mutex<Sent>>,
}

impl PublishConnection for Recording {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let index = self.sends;
        self.sends += 1;
        if self.block {
            let _ = self.abort.token().receiver().recv();
            return Err(PublishError::fatal(StreamFailure::ConnectionLost));
        }
        if self.fail_at == Some(index) {
            return Err(PublishError::retryable(StreamFailure::ConnectionLost));
        }
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(self.destination)
            .or_default()
            .push((self.number, packet.track, packet.packet.dts.ticks));
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        0
    }
}

fn layout() -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: VideoCodec::H264,
            width: 640,
            height: 360,
            frame_rate: FrameRate::FPS_30,
            bitrate_kbps: Some(2_000),
            decoder_config: Bytes::from_static(&[1, 0x42, 0xC0, 0x1E, 0xFF, 0xE0]),
            nal_framing: NalFraming::AnnexB,
        },
        audio: vec![AudioTrackInfo {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 160,
            decoder_config: Bytes::from_static(&[0x11, 0x90]),
        }],
    }
}

fn target(destination: u64) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/app".into(),
            stream_key: Some(Secret::new("sk_unit_test")),
            srt_passphrase: None,
        }),
    )
}

fn frame(ms: i64, keyframe: bool, size: usize) -> StreamPacket {
    StreamPacket::video(EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(vec![0; size]),
        pts: Timestamp::new(ms, 1_000),
        dts: Timestamp::new(ms, 1_000),
        is_keyframe: keyframe,
    })
}

/// Start a stream to `destinations`, those of `fed` fed by cursors.
fn start(
    recorder: &std::sync::Arc<Recorder>,
    destinations: &[u64],
    fed: &[u64],
) -> (StreamSession, Vec<CursorLane>) {
    let (session, lanes) = start_all(recorder, destinations, fed);
    (session, lanes.fed)
}

/// [`start`], with the lanes the producers feed.
fn start_all(
    recorder: &std::sync::Arc<Recorder>,
    destinations: &[u64],
    fed: &[u64],
) -> (StreamSession, DelayLanes) {
    let fed: Vec<DestinationId> = fed.iter().map(|&id| DestinationId::from_raw(id)).collect();
    StreamingService::new(
        std::sync::Arc::clone(recorder) as std::sync::Arc<dyn PublishTransport>,
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(10),
                max_delay: Duration::from_millis(40),
                max_attempts: 3,
            },
            congestion: CongestionPolicy {
                max_queue_bytes: 5_000,
                ..CongestionPolicy::DEFAULT
            },
            stop_drain: Duration::from_millis(500),
            status_interval: Duration::from_millis(50),
            idle_interval: Duration::from_millis(10),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(std::sync::Arc::new(FixedJitter(u16::MAX)))
    .start_fed(
        destinations.iter().map(|&id| target(id)).collect(),
        layout(),
        &AudioSelection::all(),
        &|_, _| Ok(()),
        &fed,
    )
    .expect("the stream starts")
}

/// Wait until `done` holds, checking every millisecond.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < deadline, "waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn live(session: &StreamSession, destination: u64) -> bool {
    session.statuses().iter().any(|status| {
        status.destination.get() == destination && matches!(status.status, LinkStatus::Live { .. })
    })
}

#[test]
fn the_producers_leave_a_lane_fed_by_a_cursor_out() {
    let recorder = std::sync::Arc::new(Recorder::default());
    let (session, mut lanes) = start(&recorder, &[FED, LIVE], &[FED]);
    let lane = lanes.pop().expect("handed over");
    assert_eq!(lane.destination(), DestinationId::from_raw(FED));
    wait_for("both live", || live(&session, FED) && live(&session, LIVE));
    // The producers' stream and the cursor's, with other timestamps.
    for index in 0..10 {
        session.push(frame(1_000 + index * 33, index == 0, 100));
        lane.push(frame(index * 33, index == 0, 100));
    }
    wait_for("ten packets each", || {
        recorder.sent(FED).len() == 10 && recorder.sent(LIVE).len() == 10
    });
    let fed: Vec<i64> = recorder.sent(FED).iter().map(|sent| sent.2).collect();
    let produced: Vec<i64> = recorder.sent(LIVE).iter().map(|sent| sent.2).collect();
    assert_eq!(fed, (0..10).map(|index| index * 33).collect::<Vec<_>>());
    assert_eq!(
        produced,
        (0..10).map(|index| 1_000 + index * 33).collect::<Vec<_>>()
    );
    let report = session.stop();
    for status in report.destinations {
        assert_eq!(status.counters.rejected, 0, "{status:?}");
    }
}

#[test]
fn going_live_and_reconnecting_ask_the_feed_not_the_encoder() {
    let recorder = std::sync::Arc::new(Recorder {
        drop_first: vec![FED],
        ..Recorder::default()
    });
    let (session, mut lanes) = start(&recorder, &[FED], &[FED]);
    let lane = lanes.pop().expect("handed over");
    wait_for("live", || live(&session, FED));
    assert!(lane.wants_seek(), "going live asks the feed");
    assert!(!lane.wants_seek(), "reading clears it");
    assert!(!session.wants_keyframe(), "and never the encoder");
    // The third packet loses the connection; the lane comes back.
    for index in 0..3 {
        lane.push(frame(index * 33, index == 0, 100));
    }
    wait_for("a reconnection", || {
        session
            .statuses()
            .first()
            .is_some_and(|status| status.counters.reconnects == 1)
            && live(&session, FED)
    });
    assert!(lane.wants_seek(), "reconnecting asks the feed again");
    assert!(!session.wants_keyframe());
    session.stop();
}

#[test]
fn a_resync_asks_the_feed_for_a_seek() {
    let recorder = std::sync::Arc::new(Recorder {
        block: vec![FED],
        ..Recorder::default()
    });
    let (session, mut lanes) = start(&recorder, &[FED], &[FED]);
    let lane = lanes.pop().expect("handed over");
    wait_for("live", || live(&session, FED));
    assert!(lane.wants_seek());
    // The connection holds its first packet; the queue passes its 5 kB
    // and is cleared.
    lane.push(frame(0, true, 2_000));
    wait_for("the worker holding the first packet", || {
        session
            .statuses()
            .first()
            .is_some_and(|status| status.counters.queued_bytes == 0)
    });
    for index in 1..5 {
        lane.push(frame(index * 33, true, 2_000));
    }
    assert!(lane.wants_seek(), "the resync asks the feed");
    assert!(!session.wants_keyframe(), "not the encoder");
    session.abort();
}

#[test]
fn a_lane_is_handed_over_once_and_only_if_part_of_the_stream() {
    let recorder = std::sync::Arc::new(Recorder::default());
    let (session, lanes) = start(&recorder, &[FED, LIVE], &[9, FED, FED]);
    let handed: Vec<u64> = lanes.iter().map(|lane| lane.destination().get()).collect();
    assert_eq!(handed, [FED], "once, and not a destination of no stream");
    wait_for("both live", || live(&session, FED) && live(&session, LIVE));
    // The other lane went live too: that one asks the encoder.
    assert!(session.wants_keyframe());
    session.abort();
}

#[test]
fn a_lane_taken_over_while_it_streams_keeps_its_connection_and_what_it_was_given() {
    let recorder = std::sync::Arc::new(Recorder::default());
    let (session, mut lanes) = start_all(&recorder, &[LIVE], &[]);
    assert!(lanes.fed.is_empty());
    let live_lane = lanes.live.pop().expect("a live lane");
    assert_eq!(live_lane.destination(), DestinationId::from_raw(LIVE));
    wait_for("live", || live(&session, LIVE));
    for index in 0..5 {
        session.push(frame(index * 33, index == 0, 100));
    }
    let taken = live_lane.take_over();
    let given = taken.given_before();
    let last = Timestamp::new(4 * 33, 1_000);
    let video = given.video.expect("video was given");
    assert_eq!((video.pts, video.dts), (last, last));
    assert_eq!(given.audio, [None], "no audio was given");
    // The producers are left out from then on; the cursor goes on.
    session.push(frame(5 * 33, true, 100));
    taken.push(frame(1_000, true, 100));
    wait_for("the cursor's packet", || recorder.sent(LIVE).len() == 6);
    let sent = recorder.sent(LIVE);
    assert_eq!(sent[5], (1, Track::Video, 1_000), "on the same connection");
    assert!(!taken.wants_seek(), "nothing to seek: it never reconnected");
    let report = session.stop();
    assert_eq!(report.destinations[0].counters.rejected, 0);
}
