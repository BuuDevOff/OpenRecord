//! Fan-out through `StreamingService` and `RtmpTransport` to in-process
//! fake servers: one destination that stalls, one that refuses, one that
//! drops mid-stream and comes back, and a healthy one that must receive
//! every frame. Each destination has its own server, because a fake
//! server's behaviours follow the order of its accepted connections.
#![allow(clippy::too_many_lines)]

mod support;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, OutputCounters, StreamFailure, StreamStatusPort,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::streaming::{FixedJitter, StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};
use socket2::{Domain, Socket, Type};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, audio, config, h264_layout, video, KEY};

const STALL: u64 = 1;
const REFUSE: u64 = 2;
const DROP: u64 = 3;
const HEALTHY: u64 = 4;

/// Frames between keyframes: half a second at 30 fps.
const GOP: usize = 15;

/// A loopback port that refuses connections while the returned socket
/// lives: it is bound, so no other socket can be given the port, but it
/// does not listen. (Releasing a port instead lets the next server of
/// this test reuse it.)
fn closed_port() -> (Socket, u16) {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    socket
        .bind(&SocketAddr::from(([127, 0, 0, 1], 0)).into())
        .unwrap();
    let port = socket.local_addr().unwrap().as_socket().unwrap().port();
    (socket, port)
}

fn resolved(destination: u64, url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
        }),
    )
}

/// 50 ms then 100 ms between attempts, two attempts, full delays.
fn service(rtmp: RtmpConfig) -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(rtmp)),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(200),
                max_attempts: 2,
            },
            stop_drain: Duration::from_secs(3),
            status_interval: Duration::from_millis(250),
            idle_interval: Duration::from_millis(50),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)))
}

/// Status changes per destination; Live updates collapse into one entry.
#[derive(Debug, Default)]
struct History {
    phases: HashMap<u64, Vec<LinkStatus>>,
    /// Counters when the stalled destination started reconnecting.
    at_stall: Option<OutputCounters>,
}

const LIVE: LinkStatus = LinkStatus::Live {
    bitrate_kbps: 0,
    dropped_frames: 0,
    congested: false,
};

impl History {
    fn record(&mut self, status: DestinationStatus) {
        let destination = status.destination.get();
        let phase = match status.status {
            LinkStatus::Live { .. } => LIVE,
            other => other,
        };
        if let LinkStatus::Reconnecting {
            reason: StreamFailure::Stalled,
            ..
        } = phase
        {
            self.at_stall.get_or_insert(status.counters);
        }
        let phases = self.phases.entry(destination).or_default();
        if phases.last() != Some(&phase) {
            phases.push(phase);
        }
    }

    fn of(&self, destination: u64) -> &[LinkStatus] {
        self.phases.get(&destination).map_or(&[], Vec::as_slice)
    }

    /// Whether `destination` went live again after reconnecting for
    /// `reason`.
    fn came_back(&self, destination: u64, reason: StreamFailure) -> bool {
        let phases = self.of(destination);
        phases
            .iter()
            .position(|phase| phase.reason() == Some(reason))
            .is_some_and(|at| phases[at..].contains(&LIVE))
    }
}

fn status_of(statuses: &[DestinationStatus], destination: u64) -> DestinationStatus {
    *statuses
        .iter()
        .find(|status| status.destination.get() == destination)
        .unwrap()
}

/// Video and audio messages carrying media, not sequence headers.
fn coded(session: &Session, type_id: u8) -> Vec<&Message> {
    session
        .of_type(type_id)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

/// A second connection restarts at timestamp 0 with the metadata, both
/// sequence headers and a keyframe.
fn assert_restarts_cleanly(session: &Session) {
    assert_eq!(
        session.command_names()[..6],
        [
            "connect",
            "releaseStream",
            "FCPublish",
            "createStream",
            "publish",
            "@setDataFrame"
        ]
    );
    let media = session.media();
    let first: Vec<(u8, u8, u8, u32)> = media
        .iter()
        .take(3)
        .map(|m| (m.type_id, m.payload[0], m.payload[1], m.timestamp))
        .collect();
    assert_eq!(
        first,
        [(9, 0x17, 0), (8, 0xAF, 0), (9, 0x17, 1)].map(|(type_id, tag, packet_type)| (
            type_id,
            tag,
            packet_type,
            0
        ))
    );
}

#[test]
fn one_stream_reaches_a_healthy_destination_whatever_the_others_do() {
    let (_refusing, refused_port) = closed_port();
    let stalling = FakeRtmp::start(vec![
        Behavior {
            stall_after_publish: true,
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let dropping = FakeRtmp::start(vec![
        Behavior {
            close_after_media: Some(40),
            ..Behavior::default()
        },
        Behavior::default(),
    ]);
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    // The stall timeout must sit well above the 900 ms drop level, so the
    // stalled destination drops frames before it gives up.
    let service = service(RtmpConfig {
        stall_timeout: Duration::from_secs(2),
        ..config(TlsTrust::Platform)
    });
    let updates = service.subscribe();
    let session = service
        .start(
            vec![
                resolved(STALL, stalling.url("rtmp", "127.0.0.1", "live")),
                resolved(REFUSE, format!("rtmp://127.0.0.1:{refused_port}/live")),
                resolved(DROP, dropping.url("rtmp", "127.0.0.1", "live")),
                resolved(HEALTHY, healthy.url("rtmp", "127.0.0.1", "live")),
            ],
            h264_layout(true),
        )
        .unwrap();
    let mut history = History::default();
    let record = |history: &mut History| {
        while let Ok(status) = updates.try_recv() {
            history.record(status);
        }
    };

    // Start pushing once every reachable destination is live, so the
    // healthy one sees the stream from its first keyframe.
    let deadline = Instant::now() + Duration::from_secs(10);
    while ![STALL, DROP, HEALTHY].iter().all(|&destination| {
        matches!(
            status_of(&service.statuses(), destination).status,
            LinkStatus::Live { .. }
        )
    }) {
        assert!(Instant::now() < deadline, "{:#?}", service.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }

    // 30 fps in real time: a 64 KiB keyframe every half second, 8 KiB
    // inter frames, one AAC frame per video frame.
    let started = Instant::now();
    let deadline = started + Duration::from_secs(40);
    let mut slowest = Duration::ZERO;
    let mut frames = 0_usize;
    let mut saw_congestion = false;
    loop {
        record(&mut history);
        let statuses = service.statuses();
        let stall = status_of(&statuses, STALL);
        saw_congestion |= matches!(
            stall.status,
            LinkStatus::Live {
                congested: true,
                dropped_frames: 1..,
                ..
            }
        );
        let resumed = |server: &FakeRtmp| {
            server
                .sessions()
                .get(1)
                .is_some_and(|session| !coded(session, 9).is_empty())
        };
        let done = frames >= 60
            && history.came_back(STALL, StreamFailure::Stalled)
            && history.came_back(DROP, StreamFailure::ConnectionLost)
            && resumed(&stalling)
            && resumed(&dropping)
            && matches!(
                status_of(&statuses, REFUSE).status,
                LinkStatus::Failed { .. }
            );
        if done {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "after {frames} frames: {history:#?} {statuses:#?}"
        );
        let ms = i64::try_from(frames).unwrap() * 1_000 / 30;
        let keyframe = frames.is_multiple_of(GOP);
        let size = if keyframe { 64 * 1024 } else { 8 * 1024 };
        let frame = video(ms, ms, keyframe, annex_b_frame(keyframe, size, 0x5A));
        let sound = audio(0, ms, vec![0x21; 300]);
        let before = Instant::now();
        session.push(frame);
        slowest = slowest.max(before.elapsed());
        let before = Instant::now();
        session.push(sound);
        slowest = slowest.max(before.elapsed());
        frames += 1;
        let next = started + Duration::from_millis(u64::try_from(frames).unwrap() * 1_000 / 30);
        if let Some(wait) = next.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    let pushed_for = started.elapsed();
    let report = session.stop();
    record(&mut history);
    eprintln!(
        "pushed {frames} frames in {pushed_for:?}; slowest push() across 4 destinations: {slowest:?}"
    );
    assert!(
        slowest < Duration::from_millis(100),
        "a push took {slowest:?}"
    );

    // Healthy: every frame and every audio packet, no drop.
    let healthy_status = status_of(&report.destinations, HEALTHY);
    assert_eq!(healthy_status.status, LinkStatus::Stopped);
    assert_eq!(healthy_status.counters.dropped_frames(), 0);
    assert_eq!(healthy_status.counters.congestion_events, 0);
    assert_eq!(healthy_status.counters.reconnects, 0);
    let frames_u64 = u64::try_from(frames).unwrap();
    assert_eq!(healthy_status.counters.video_frames_sent, frames_u64);
    assert_eq!(healthy_status.counters.audio_packets_sent, frames_u64);
    let sessions = healthy.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    let received = &sessions[0];
    assert_eq!(
        coded(received, 9).len(),
        frames,
        "every video frame arrived"
    );
    assert_eq!(
        coded(received, 8).len(),
        frames,
        "every audio frame arrived"
    );
    let names = received.command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
    assert_eq!(
        history.of(HEALTHY),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped
        ]
    );

    // Stalled: drops while blocked, then Stalled, then back.
    let at_stall = history.at_stall.expect("the stall was reported");
    assert!(at_stall.dropped_gop > 0, "{at_stall:?}");
    assert!(at_stall.congestion_events > 0, "{at_stall:?}");
    assert!(
        saw_congestion,
        "the snapshot showed the congestion while it lasted"
    );
    assert_eq!(
        history.of(STALL),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_millis(50),
                reason: StreamFailure::Stalled
            },
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped
        ]
    );
    let stall_status = status_of(&report.destinations, STALL);
    assert_eq!(stall_status.counters.reconnects, 1);
    let stall_sessions = stalling.sessions();
    assert_eq!(stall_sessions.len(), 2);
    assert_restarts_cleanly(&stall_sessions[1]);

    // Dropped mid-stream: back on a second connection from timestamp 0.
    assert_eq!(
        history.of(DROP),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_millis(50),
                reason: StreamFailure::ConnectionLost
            },
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped
        ]
    );
    assert_eq!(status_of(&report.destinations, DROP).counters.reconnects, 1);
    let drop_sessions =
        dropping.wait_until(Duration::from_secs(10), |s| s.len() == 2 && s[1].ended);
    assert_eq!(drop_sessions[0].media().len(), 40);
    assert_restarts_cleanly(&drop_sessions[1]);

    // Refused: two retries, then Failed with the last reason.
    let refused = |attempt, ms| LinkStatus::Reconnecting {
        attempt,
        next_delay: Duration::from_millis(ms),
        reason: StreamFailure::ConnectionRefused,
    };
    assert_eq!(
        history.of(REFUSE),
        [
            LinkStatus::Connecting,
            refused(1, 50),
            refused(2, 100),
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            }
        ]
    );
    assert_eq!(
        status_of(&report.destinations, REFUSE).status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionRefused
        }
    );
}

#[test]
fn a_rejected_publish_fails_without_retrying() {
    let rejecting = FakeRtmp::start(vec![Behavior {
        reject_publish: true,
        ..Behavior::default()
    }]);
    let service = service(config(TlsTrust::Platform));
    let session = service
        .start(
            vec![resolved(1, rejecting.url("rtmp", "127.0.0.1", "live"))],
            h264_layout(true),
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !matches!(service.statuses()[0].status, LinkStatus::Failed { .. }) {
        assert!(Instant::now() < deadline, "{:?}", service.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
    // Longer than both reconnection delays: no second attempt comes.
    std::thread::sleep(Duration::from_millis(400));
    let report = session.stop();
    assert_eq!(
        report.destinations[0].status,
        LinkStatus::Failed {
            reason: StreamFailure::Rejected
        }
    );
    assert_eq!(rejecting.sessions().len(), 1);
}
