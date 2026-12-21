//! Going live through `StreamingService` and `RtmpTransport` against
//! in-process servers on loopback: the exact status sequence of each
//! destination, a graceful stop that drains, an abort that returns at
//! once, and a server that accepts and then drops, which must end in
//! Failed instead of being retried forever.
//!
//! Live statuses are published once per `status_interval`; the tests set
//! it far above their length, so every status change is one event and the
//! sequences below are exact, not collapsed.

mod support;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{
    DestinationStatus, LinkStatus, StreamFailure, StreamStatusPort,
};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::streaming::{
    FixedJitter, StreamSession, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_streaming::{RtmpConfig, RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Session};
use support::{annex_b_frame, audio, closed_port, config, h264_layout, video, KEY};

/// Frames between keyframes: half a second at 30 fps.
const GOP: usize = 15;

const LIVE: LinkStatus = LinkStatus::Live {
    bitrate_kbps: 0,
    dropped_frames: 0,
    congested: false,
};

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
            srt_passphrase: None,
        }),
    )
}

/// 50 ms then 100 ms between attempts, two attempts, full delays, the
/// default 2 s drain and 60 s before a live connection counts as
/// recovered; one Live status per connection.
fn service(rtmp: RtmpConfig) -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(rtmp)),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(200),
                max_attempts: 2,
            },
            status_interval: Duration::from_secs(3_600),
            idle_interval: Duration::from_millis(20),
            ..StreamingConfig::DEFAULT
        },
    )
    .with_jitter(Arc::new(FixedJitter(u16::MAX)))
}

/// Every status event per destination, in order, nothing collapsed.
#[derive(Debug, Default)]
struct Events {
    of: HashMap<u64, Vec<LinkStatus>>,
}

impl Events {
    /// Record what `next` gives until it gives nothing.
    fn drain(&mut self, mut next: impl FnMut() -> Option<DestinationStatus>) {
        while let Some(status) = next() {
            self.of
                .entry(status.destination.get())
                .or_default()
                .push(status.status);
        }
    }

    fn of(&self, destination: u64) -> &[LinkStatus] {
        self.of.get(&destination).map_or(&[], Vec::as_slice)
    }
}

fn status_of(statuses: &[DestinationStatus], destination: u64) -> DestinationStatus {
    *statuses
        .iter()
        .find(|status| status.destination.get() == destination)
        .unwrap()
}

fn wait_for(
    service: &StreamingService,
    destination: u64,
    done: impl Fn(&LinkStatus) -> bool,
) -> DestinationStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = status_of(&service.statuses(), destination);
        if done(&status.status) {
            return status;
        }
        assert!(Instant::now() < deadline, "{:#?}", service.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Video and audio messages carrying media, not sequence headers.
fn coded(session: &Session, type_id: u8) -> usize {
    session
        .of_type(type_id)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .count()
}

/// Push frame `index` (a keyframe every [`GOP`]) and one AAC frame;
/// returns how long the two pushes took.
fn push_frame(session: &StreamSession, index: usize, size: (usize, usize)) -> Duration {
    let ms = i64::try_from(index).unwrap() * 1_000 / 30;
    let keyframe = index.is_multiple_of(GOP);
    let bytes = if keyframe { size.0 } else { size.1 };
    let before = Instant::now();
    session.push(video(
        ms,
        ms,
        keyframe,
        annex_b_frame(keyframe, bytes, 0x5A),
    ));
    session.push(audio(0, ms, vec![0x21; 300]));
    before.elapsed()
}

/// Sleep until frame `index` is due at 30 fps from `started`.
fn pace(started: Instant, index: usize) {
    let due = started + Duration::from_millis(u64::try_from(index).unwrap() * 1_000 / 30);
    if let Some(wait) = due.checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
}

#[test]
fn one_refusing_and_one_live_destination_then_a_stop_that_drains() {
    const REFUSING: u64 = 1;
    const LIVE_ONE: u64 = 2;
    let (_refusing, refused_port) = closed_port();
    let server = FakeRtmp::start(vec![Behavior::default()]);
    let service = service(config(TlsTrust::Platform));
    let updates = service.subscribe();
    let session = service
        .start(
            vec![
                resolved(REFUSING, format!("rtmp://127.0.0.1:{refused_port}/live")),
                resolved(LIVE_ONE, server.url("rtmp", "127.0.0.1", "live")),
            ],
            h264_layout(true),
        )
        .unwrap();
    wait_for(&service, LIVE_ONE, |status| {
        matches!(status, LinkStatus::Live { .. })
    });
    wait_for(&service, REFUSING, |status| {
        matches!(status, LinkStatus::Failed { .. })
    });

    // One second at 30 fps in real time, then a burst of ten frames
    // (333 ms of media, under the 700 ms drop level) pushed at once, so
    // the stop finds packets still queued.
    let small = (16 * 1024, 2 * 1024);
    let started = Instant::now();
    let mut slowest = Duration::ZERO;
    let mut frames = 0;
    while frames < 30 {
        slowest = slowest.max(push_frame(&session, frames, small));
        frames += 1;
        pace(started, frames);
    }
    while frames < 40 {
        slowest = slowest.max(push_frame(&session, frames, small));
        frames += 1;
    }
    let stopping = Instant::now();
    let report = session.stop();
    let stop_took = stopping.elapsed();
    eprintln!("stop with a ten-frame burst queued took {stop_took:?}; slowest push {slowest:?}");
    assert!(stop_took < Duration::from_secs(2), "{stop_took:?}");
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");

    let mut events = Events::default();
    events.drain(|| updates.try_recv().ok());
    let refused = |attempt, ms| LinkStatus::Reconnecting {
        attempt,
        next_delay: Duration::from_millis(ms),
        reason: StreamFailure::ConnectionRefused,
    };
    assert_eq!(
        events.of(REFUSING),
        [
            LinkStatus::Connecting,
            refused(1, 50),
            refused(2, 100),
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            },
        ]
    );
    assert_eq!(
        events.of(LIVE_ONE),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped
        ]
    );

    // Every frame pushed reached the server, then the unpublish.
    let live = status_of(&report.destinations, LIVE_ONE);
    assert_eq!(live.status, LinkStatus::Stopped);
    assert_eq!(live.counters.video_frames_sent, 40);
    assert_eq!(live.counters.audio_packets_sent, 40);
    assert_eq!(live.counters.dropped_frames(), 0);
    let sessions = server.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    assert_eq!(coded(&sessions[0], 9), 40, "every video frame arrived");
    assert_eq!(coded(&sessions[0], 8), 40, "every audio frame arrived");
    let names = sessions[0].command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
    assert_eq!(
        status_of(&report.destinations, REFUSING).status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionRefused
        }
    );
}

#[test]
fn abort_returns_at_once_even_while_a_send_is_blocked() {
    const HEALTHY: u64 = 1;
    const STALLED: u64 = 2;
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    let stalling = FakeRtmp::start(vec![Behavior {
        stall_after_publish: true,
        ..Behavior::default()
    }]);
    // The stall timeout is far above the time the abort may take, so only
    // the abort can end the blocked send.
    let service = service(RtmpConfig {
        stall_timeout: Duration::from_secs(30),
        ..config(TlsTrust::Platform)
    });
    let updates = service.subscribe();
    let session = service
        .start(
            vec![
                resolved(HEALTHY, healthy.url("rtmp", "127.0.0.1", "live")),
                resolved(STALLED, stalling.url("rtmp", "127.0.0.1", "live")),
            ],
            h264_layout(true),
        )
        .unwrap();
    for destination in [HEALTHY, STALLED] {
        wait_for(&service, destination, |status| {
            matches!(status, LinkStatus::Live { .. })
        });
    }

    // Large frames in real time until the stalled destination drops
    // frames: its worker is then blocked in a send.
    let large = (64 * 1024, 8 * 1024);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(20);
    let mut frames = 0;
    loop {
        let stalled = status_of(&service.statuses(), STALLED);
        if matches!(
            stalled.status,
            LinkStatus::Live {
                congested: true,
                dropped_frames: 1..,
                ..
            }
        ) {
            break;
        }
        assert!(Instant::now() < deadline, "{stalled:?}");
        push_frame(&session, frames, large);
        frames += 1;
        pace(started, frames);
    }

    let aborting = Instant::now();
    let report = session.abort();
    let abort_took = aborting.elapsed();
    eprintln!("abort after {frames} frames, one send blocked, took {abort_took:?}");
    assert!(abort_took < Duration::from_millis(500), "{abort_took:?}");

    let mut events = Events::default();
    events.drain(|| updates.try_recv().ok());
    for destination in [HEALTHY, STALLED] {
        assert_eq!(
            events.of(destination),
            [
                LinkStatus::Connecting,
                LIVE,
                LinkStatus::Stopping,
                LinkStatus::Stopped
            ],
            "destination {destination}"
        );
        assert_eq!(
            status_of(&report.destinations, destination).status,
            LinkStatus::Stopped
        );
    }
    // An abort drops the connection without unpublishing.
    let sessions = healthy.wait_until(Duration::from_secs(10), |s| s.len() == 1 && s[0].ended);
    let names = sessions[0].command_names();
    assert!(!names.iter().any(|name| name == "FCUnpublish"), "{names:?}");
    assert!(
        !names.iter().any(|name| name == "deleteStream"),
        "{names:?}"
    );
    stalling.release();
}

#[test]
fn a_server_that_accepts_then_drops_is_retried_only_within_the_budget() {
    // Every connection publishes, then the server closes after 10 media
    // messages (five frames and five audio packets).
    let dropping = FakeRtmp::start(vec![Behavior {
        close_after_media: Some(10),
        ..Behavior::default()
    }]);
    let service = service(config(TlsTrust::Platform));
    let updates = service.subscribe();
    let session = service
        .start(
            vec![resolved(1, dropping.url("rtmp", "127.0.0.1", "live"))],
            h264_layout(true),
        )
        .unwrap();
    wait_for(&service, 1, |status| {
        matches!(status, LinkStatus::Live { .. })
    });

    let small = (4 * 1024, 1024);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(20);
    let mut frames = 0;
    while !matches!(service.statuses()[0].status, LinkStatus::Failed { .. }) {
        assert!(Instant::now() < deadline, "{:?}", service.statuses());
        push_frame(&session, frames, small);
        frames += 1;
        pace(started, frames);
    }
    // Longer than both reconnection delays: no further attempt comes.
    std::thread::sleep(Duration::from_millis(400));
    let report = session.stop();

    let mut events = Events::default();
    events.drain(|| updates.try_recv().ok());
    let lost = |attempt, ms| LinkStatus::Reconnecting {
        attempt,
        next_delay: Duration::from_millis(ms),
        reason: StreamFailure::ConnectionLost,
    };
    assert_eq!(
        events.of(1),
        [
            LinkStatus::Connecting,
            LIVE,
            lost(1, 50),
            LIVE,
            lost(2, 100),
            LIVE,
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionLost
            },
        ]
    );
    let status = report.destinations[0];
    assert_eq!(
        status.status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionLost
        }
    );
    assert_eq!(status.counters.reconnects, 2);
    let sessions = dropping.sessions();
    eprintln!(
        "{} connections accepted, {frames} frames pushed",
        sessions.len()
    );
    assert_eq!(sessions.len(), 3, "the first connection and two retries");
    assert!(sessions.iter().all(|session| session.publish_seen));
}
