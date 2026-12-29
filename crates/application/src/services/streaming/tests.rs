//! Service tests with a scripted transport: no sockets, exact delays.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use bytes::Bytes;
use crossbeam_channel::RecvTimeoutError;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{FrameRate, Timestamp};

use super::*;
use crate::ports::destinations::Secret;
use crate::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming, VideoCodec};
use crate::ports::streaming::{
    AudioTrackInfo, NalFraming, PublishConnection, PublishError, Track, TransportCaps,
    VideoTrackInfo,
};
use crate::services::destinations::{DestinationError, PublishTarget, UrlProblem};

const WAIT: Duration = Duration::from_secs(10);

const CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

/// One connection attempt of a script.
#[derive(Debug, Clone)]
enum Step {
    /// `connect` fails.
    Fail(PublishError),
    /// `connect` waits for the abort, then fails as the adapter does.
    Hang,
    /// `connect` succeeds.
    Connect(Script),
}

/// How a scripted connection behaves.
#[derive(Debug, Clone, Default)]
struct Script {
    /// Fail the send of the packet with this index, counted from 0.
    fail_at: Option<(usize, PublishError)>,
    /// Every send waits for the abort, then fails as the adapter does.
    block: bool,
    /// Every send takes this long.
    send_delay: Duration,
    /// The receiver asks for a keyframe once this many packets were sent.
    asks_keyframe_after: Option<usize>,
}

/// What a connection saw, per destination.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// A packet: connection number (from 1), track, dts in ms, keyframe.
    Sent(usize, Track, i64, bool),
    /// `finish` of connection `n`.
    Finished(usize),
    /// Connection `n` was dropped.
    Dropped(usize),
}

#[derive(Debug, Default)]
struct Mock {
    scripts: Mutex<HashMap<u64, VecDeque<Step>>>,
    connects: Mutex<HashMap<u64, usize>>,
    events: Arc<Mutex<HashMap<u64, Vec<Event>>>>,
    /// A send of a blocked connection is under way.
    held: Arc<AtomicBool>,
}

impl Mock {
    fn script(&self, destination: u64, steps: Vec<Step>) {
        self.scripts
            .lock()
            .unwrap()
            .insert(destination, steps.into());
    }

    fn connects(&self, destination: u64) -> usize {
        self.connects
            .lock()
            .unwrap()
            .get(&destination)
            .copied()
            .unwrap_or(0)
    }

    fn events(&self, destination: u64) -> Vec<Event> {
        self.events
            .lock()
            .unwrap()
            .get(&destination)
            .cloned()
            .unwrap_or_default()
    }

    fn sent(&self, destination: u64) -> Vec<(usize, Track, i64, bool)> {
        self.events(destination)
            .into_iter()
            .filter_map(|event| match event {
                Event::Sent(connection, track, ms, key) => Some((connection, track, ms, key)),
                _ => None,
            })
            .collect()
    }
}

impl PublishTransport for Mock {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        matches!(protocol, Protocol::Rtmp | Protocol::Rtmps).then_some(CAPS)
    }

    fn connect(
        &self,
        target: &PublishTarget,
        _layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        let destination = target.destination.get();
        let number = {
            let mut connects = self.connects.lock().unwrap();
            let count = connects.entry(destination).or_default();
            *count += 1;
            *count
        };
        let step = self
            .scripts
            .lock()
            .unwrap()
            .get_mut(&destination)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Step::Connect(Script::default()));
        match step {
            Step::Fail(error) => Err(error),
            Step::Hang => {
                let _ = abort.token().receiver().recv();
                Err(PublishError::fatal(StreamFailure::ConnectionLost))
            }
            Step::Connect(script) => Ok(Box::new(MockConnection {
                destination,
                number,
                script,
                abort: abort.clone(),
                sends: 0,
                bytes: 0,
                events: Arc::clone(&self.events),
                held: Arc::clone(&self.held),
            })),
        }
    }
}

#[derive(Debug)]
struct MockConnection {
    destination: u64,
    number: usize,
    script: Script,
    abort: AbortSignal,
    sends: usize,
    bytes: u64,
    events: Arc<Mutex<HashMap<u64, Vec<Event>>>>,
    held: Arc<AtomicBool>,
}

impl MockConnection {
    fn record(&self, event: Event) {
        self.events
            .lock()
            .unwrap()
            .entry(self.destination)
            .or_default()
            .push(event);
    }
}

impl PublishConnection for MockConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let index = self.sends;
        self.sends += 1;
        if self.script.block {
            self.held.store(true, Ordering::Release);
            let _ = self.abort.token().receiver().recv();
            return Err(PublishError::fatal(StreamFailure::ConnectionLost));
        }
        if let Some((at, error)) = self.script.fail_at {
            if index == at {
                return Err(error);
            }
        }
        if !self.script.send_delay.is_zero() {
            std::thread::sleep(self.script.send_delay);
        }
        self.bytes += packet.packet.data.len() as u64;
        self.record(Event::Sent(
            self.number,
            packet.track,
            packet.packet.dts.ticks,
            packet.packet.is_keyframe,
        ));
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        self.record(Event::Finished(self.number));
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }

    fn take_keyframe_request(&mut self) -> bool {
        let asked = self.script.asks_keyframe_after == Some(self.sends);
        if asked {
            self.script.asks_keyframe_after = None;
        }
        asked
    }
}

impl Drop for MockConnection {
    fn drop(&mut self) {
        self.record(Event::Dropped(self.number));
    }
}

// ----- fixtures ---------------------------------------------------------------

fn layout(video: VideoCodec) -> StreamLayout {
    StreamLayout {
        video: VideoTrackInfo {
            codec: video,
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

fn target(destination: u64, protocol: Protocol) -> ResolvedTarget {
    (
        DestinationId::from_raw(destination),
        Ok(PublishTarget {
            destination: DestinationId::from_raw(destination),
            platform: PlatformId::custom(),
            protocol,
            server_url: format!("{}://127.0.0.1/app", protocol.scheme()),
            stream_key: Some(Secret::new("sk_unit_test")),
            srt_passphrase: None,
        }),
    )
}

fn rtmp(destination: u64) -> ResolvedTarget {
    target(destination, Protocol::Rtmp)
}

/// Millisecond backoff: 10, 20, 40 ms at most, 3 attempts.
const FAST: ReconnectPolicy = ReconnectPolicy {
    initial_delay: Duration::from_millis(10),
    max_delay: Duration::from_millis(40),
    max_attempts: 3,
};

fn config() -> StreamingConfig {
    StreamingConfig {
        reconnect: FAST,
        stop_drain: Duration::from_millis(500),
        status_interval: Duration::from_millis(50),
        idle_interval: Duration::from_millis(10),
        ..StreamingConfig::DEFAULT
    }
}

fn service(mock: &Arc<Mock>, config: StreamingConfig, jitter: u16) -> StreamingService {
    StreamingService::new(Arc::clone(mock) as Arc<dyn PublishTransport>, config)
        .with_jitter(Arc::new(FixedJitter(jitter)))
}

fn packet(ms: i64, keyframe: bool, size: usize) -> EncodedPacket {
    EncodedPacket {
        video_codec: Some(VideoCodec::H264),
        framing: PacketFraming::AnnexB,
        data: Bytes::from(vec![0; size]),
        pts: Timestamp::new(ms, 1_000),
        dts: Timestamp::new(ms, 1_000),
        is_keyframe: keyframe,
    }
}

fn frame(ms: i64, keyframe: bool) -> StreamPacket {
    StreamPacket::video(packet(ms, keyframe, if keyframe { 2_000 } else { 200 }))
}

fn sound(ms: i64) -> StreamPacket {
    let mut audio = packet(ms, true, 20);
    audio.video_codec = None;
    StreamPacket::audio(0, audio)
}

/// Statuses of `destination` from `receiver` until `done` holds for one,
/// which is returned last; consecutive duplicates are skipped.
fn statuses_until(
    receiver: &Receiver<DestinationStatus>,
    destination: u64,
    done: impl Fn(&LinkStatus) -> bool,
) -> Vec<LinkStatus> {
    let deadline = Instant::now() + WAIT;
    let mut seen: Vec<LinkStatus> = Vec::new();
    loop {
        match receiver.recv_deadline(deadline) {
            Ok(status) if status.destination.get() == destination => {
                if seen.last() != Some(&status.status) {
                    seen.push(status.status);
                }
                if done(&status.status) {
                    return seen;
                }
            }
            Ok(_) => {}
            Err(error) => {
                panic!("destination {destination} never got there ({error}): {seen:?}")
            }
        }
    }
}

/// Statuses of every destination from `receiver`, consecutive duplicates
/// skipped, until `done` holds for the last status of each destination in
/// `destinations`.
fn all_until(
    receiver: &Receiver<DestinationStatus>,
    destinations: &[u64],
    done: impl Fn(&LinkStatus) -> bool,
) -> HashMap<u64, Vec<LinkStatus>> {
    let deadline = Instant::now() + WAIT;
    let mut seen: HashMap<u64, Vec<LinkStatus>> = HashMap::new();
    while !destinations.iter().all(|destination| {
        seen.get(destination)
            .and_then(|statuses| statuses.last())
            .is_some_and(&done)
    }) {
        let Ok(status) = receiver.recv_deadline(deadline) else {
            panic!("the destinations never got there: {seen:?}");
        };
        let statuses = seen.entry(status.destination.get()).or_default();
        if statuses.last() != Some(&status.status) {
            statuses.push(status.status);
        }
    }
    seen
}

fn is_live(status: &LinkStatus) -> bool {
    matches!(status, LinkStatus::Live { .. })
}

fn is_failed(status: &LinkStatus) -> bool {
    matches!(status, LinkStatus::Failed { .. })
}

/// Collapse Live updates, which differ by bitrate, into one entry.
fn phases(statuses: &[LinkStatus]) -> Vec<LinkStatus> {
    let mut phases: Vec<LinkStatus> = Vec::new();
    for status in statuses {
        let status = match status {
            LinkStatus::Live { .. } => LinkStatus::Live {
                bitrate_kbps: 0,
                dropped_frames: 0,
                congested: false,
            },
            other => *other,
        };
        if phases.last() != Some(&status) {
            phases.push(status);
        }
    }
    phases
}

const LIVE: LinkStatus = LinkStatus::Live {
    bitrate_kbps: 0,
    dropped_frames: 0,
    congested: false,
};

fn status_of(report: &StreamReport, destination: u64) -> DestinationStatus {
    *report
        .destinations
        .iter()
        .find(|status| status.destination.get() == destination)
        .unwrap()
}

/// Push frames `step_ms` apart, a keyframe every 10, with one audio
/// packet per frame, pausing `pause` between frames, until `done` or the
/// wait runs out. Returns the longest single push and the frames pushed.
fn push_until(
    session: &StreamSession,
    step_ms: i64,
    pause: Duration,
    mut done: impl FnMut(usize) -> bool,
) -> (Duration, usize) {
    let deadline = Instant::now() + WAIT;
    let mut slowest = Duration::ZERO;
    let mut frames = 0;
    while !done(frames) {
        assert!(Instant::now() < deadline, "gave up after {frames} frames");
        let ms = i64::try_from(frames).unwrap() * step_ms;
        let started = Instant::now();
        session.push(frame(ms, frames % 10 == 0));
        session.push(sound(ms));
        slowest = slowest.max(started.elapsed());
        frames += 1;
        std::thread::sleep(pause);
    }
    (slowest, frames)
}

// ----- reconnects and failures --------------------------------------------------

#[test]
fn refused_connections_back_off_with_exact_jitter_then_fail() {
    for (jitter, delays) in [(0_u16, [5, 10, 20]), (u16::MAX, [10, 20, 40])] {
        let mock = Arc::new(Mock::default());
        let refused = Step::Fail(PublishError::retryable(StreamFailure::ConnectionRefused));
        mock.script(1, vec![refused; 4]);
        let service = service(&mock, config(), jitter);
        let updates = service.subscribe();
        let session = service
            .start(vec![rtmp(1)], layout(VideoCodec::H264))
            .unwrap();
        let seen = statuses_until(&updates, 1, is_failed);
        let reconnecting = |attempt, ms| LinkStatus::Reconnecting {
            attempt,
            next_delay: Duration::from_millis(ms),
            reason: StreamFailure::ConnectionRefused,
        };
        assert_eq!(
            seen,
            [
                LinkStatus::Connecting,
                reconnecting(1, delays[0]),
                reconnecting(2, delays[1]),
                reconnecting(3, delays[2]),
                LinkStatus::Failed {
                    reason: StreamFailure::ConnectionRefused
                },
            ]
        );
        assert_eq!(mock.connects(1), 4, "one attempt, then three retries");
        let report = session.stop();
        assert_eq!(
            status_of(&report, 1).status,
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionRefused
            }
        );
    }
}

#[test]
fn rejections_are_fatal_until_the_destination_was_live() {
    let mock = Arc::new(Mock::default());
    let rejected = Step::Fail(PublishError::fatal(StreamFailure::Rejected));
    // Rejected at once: a wrong key.
    mock.script(1, vec![rejected.clone()]);
    // Refused, then rejected: still never live, still a wrong key.
    mock.script(
        2,
        vec![
            Step::Fail(PublishError::retryable(StreamFailure::ConnectionRefused)),
            rejected.clone(),
        ],
    );
    // Live, lost, then rejected while the server still holds the stream
    // name, then live again.
    mock.script(
        3,
        vec![
            Step::Connect(Script {
                fail_at: Some((2, PublishError::retryable(StreamFailure::ConnectionLost))),
                ..Script::default()
            }),
            rejected,
        ],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1), rtmp(2), rtmp(3)], layout(VideoCodec::H264))
        .unwrap();
    let mut live3 = 0;
    push_until(&session, 33, Duration::from_millis(2), |_| {
        let status = session.statuses()[2].status;
        if is_live(&status) && session.statuses()[2].counters.reconnects == 1 {
            live3 += 1;
        }
        live3 > 3
    });
    let report = session.stop();
    assert_eq!(
        status_of(&report, 1).status,
        LinkStatus::Failed {
            reason: StreamFailure::Rejected
        }
    );
    assert_eq!(mock.connects(1), 1);
    assert_eq!(
        status_of(&report, 2).status,
        LinkStatus::Failed {
            reason: StreamFailure::Rejected
        }
    );
    assert_eq!(mock.connects(2), 2);
    assert_eq!(status_of(&report, 3).status, LinkStatus::Stopped);
    assert_eq!(mock.connects(3), 3, "live, rejected, live again");
    let seen = phases(&statuses_until(&updates, 3, |s| *s == LinkStatus::Stopped));
    assert_eq!(
        seen,
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_millis(5),
                reason: StreamFailure::ConnectionLost
            },
            LinkStatus::Reconnecting {
                attempt: 2,
                next_delay: Duration::from_millis(10),
                reason: StreamFailure::Rejected
            },
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped,
        ]
    );
}

#[test]
fn a_server_that_accepts_then_drops_is_not_retried_forever() {
    let mock = Arc::new(Mock::default());
    let drops = Step::Connect(Script {
        fail_at: Some((1, PublishError::retryable(StreamFailure::ConnectionLost))),
        ..Script::default()
    });
    // More accepting connections than the budget allows.
    mock.script(1, vec![drops; 6]);
    let service = service(
        &mock,
        StreamingConfig {
            stable_after: Duration::from_secs(60),
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    push_until(&session, 33, Duration::from_millis(2), |_| {
        is_failed(&session.statuses()[0].status)
    });
    let report = session.stop();
    let lost = |attempt, ms| LinkStatus::Reconnecting {
        attempt,
        next_delay: Duration::from_millis(ms),
        reason: StreamFailure::ConnectionLost,
    };
    let seen = phases(&statuses_until(&updates, 1, is_failed));
    assert_eq!(
        seen,
        [
            LinkStatus::Connecting,
            LIVE,
            lost(1, 5),
            LIVE,
            lost(2, 10),
            LIVE,
            lost(3, 20),
            LIVE,
            LinkStatus::Failed {
                reason: StreamFailure::ConnectionLost
            },
        ]
    );
    assert_eq!(mock.connects(1), 4, "the first connection and 3 retries");
    let status = status_of(&report, 1);
    assert_eq!(
        status.status,
        LinkStatus::Failed {
            reason: StreamFailure::ConnectionLost
        }
    );
    assert_eq!(status.counters.reconnects, 3);
}

#[test]
fn a_connection_that_stayed_live_starts_the_count_again() {
    let mock = Arc::new(Mock::default());
    // Each live connection sends 30 packets, 15 frames 2 ms or more
    // apart, so it stays live for at least 28 ms before it drops.
    let drops_late = Step::Connect(Script {
        fail_at: Some((30, PublishError::retryable(StreamFailure::ConnectionLost))),
        ..Script::default()
    });
    let refused = Step::Fail(PublishError::retryable(StreamFailure::ConnectionRefused));
    mock.script(
        1,
        vec![
            drops_late.clone(),
            refused.clone(),
            drops_late,
            refused,
            Step::Connect(Script::default()),
        ],
    );
    let service = service(
        &mock,
        StreamingConfig {
            stable_after: Duration::from_millis(20),
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    push_until(&session, 33, Duration::from_millis(2), |_| {
        mock.connects(1) == 5 && is_live(&session.statuses()[0].status)
    });
    let report = session.stop();
    let reconnecting = |attempt, ms, reason| LinkStatus::Reconnecting {
        attempt,
        next_delay: Duration::from_millis(ms),
        reason,
    };
    let seen = phases(&statuses_until(&updates, 1, |s| *s == LinkStatus::Stopped));
    // Counted on from attempt 2, the second loss would have been attempt
    // 3, and the refusal after it would have used up the budget.
    assert_eq!(
        seen,
        [
            LinkStatus::Connecting,
            LIVE,
            reconnecting(1, 5, StreamFailure::ConnectionLost),
            reconnecting(2, 10, StreamFailure::ConnectionRefused),
            LIVE,
            reconnecting(1, 5, StreamFailure::ConnectionLost),
            reconnecting(2, 10, StreamFailure::ConnectionRefused),
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped,
        ]
    );
    let status = status_of(&report, 1);
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.reconnects, 2);
}

#[test]
fn certificate_failures_are_never_retried() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Fail(PublishError::fatal(StreamFailure::Certificate))],
    );
    // Even when a transport calls it retryable.
    mock.script(
        2,
        vec![Step::Fail(PublishError::retryable(
            StreamFailure::Certificate,
        ))],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(
            vec![rtmp(1), target(2, Protocol::Rtmps)],
            layout(VideoCodec::H264),
        )
        .unwrap();
    let seen = all_until(&updates, &[1, 2], is_failed);
    for destination in [1, 2] {
        assert_eq!(
            seen[&destination],
            [
                LinkStatus::Connecting,
                LinkStatus::Failed {
                    reason: StreamFailure::Certificate
                }
            ]
        );
        assert_eq!(mock.connects(destination), 1);
    }
    drop(session);
}

#[test]
fn unusable_destinations_fail_without_connecting() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let resolved = vec![
        (
            DestinationId::from_raw(1),
            Err(DestinationError::MissingStreamKey(DestinationId::from_raw(
                1,
            ))),
        ),
        target(2, Protocol::Srt),
        target(3, Protocol::Whip),
        rtmp(4),
    ];
    let session = service.start(resolved, layout(VideoCodec::H264)).unwrap();
    let statuses = service.statuses();
    let failed = |reason| LinkStatus::Failed { reason };
    assert_eq!(statuses[0].status, failed(StreamFailure::NotConfigured));
    assert_eq!(
        statuses[1].status,
        failed(StreamFailure::UnsupportedProtocol)
    );
    assert_eq!(
        statuses[2].status,
        failed(StreamFailure::UnsupportedProtocol)
    );
    let report = session.stop();
    for destination in 1..=3 {
        assert_eq!(mock.connects(destination), 0);
        assert!(is_failed(&status_of(&report, destination).status));
    }
    assert_eq!(status_of(&report, 4).status, LinkStatus::Stopped);

    // A codec the transport cannot carry fails every destination of it.
    let session = service
        .start(vec![rtmp(5)], layout(VideoCodec::Vp9))
        .unwrap();
    assert_eq!(
        service.statuses()[0].status,
        failed(StreamFailure::UnsupportedCodec)
    );
    let report = session.stop();
    assert_eq!(mock.connects(5), 0);
    assert_eq!(
        report.destinations[0].status,
        failed(StreamFailure::UnsupportedCodec)
    );
}

#[test]
fn invalid_starts_are_refused_before_anything_runs() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let mut broken = layout(VideoCodec::H264);
    broken.video.width = 0;
    assert!(matches!(
        service.start(vec![rtmp(1)], broken),
        Err(StreamingError::InvalidLayout(
            LayoutProblem::EmptyVideoFrame
        ))
    ));
    assert!(matches!(
        service.start(vec![rtmp(1), rtmp(2), rtmp(1)], layout(VideoCodec::H264)),
        Err(StreamingError::DuplicateDestination(id)) if id.get() == 1
    ));
    assert_eq!(mock.connects(1), 0);
    assert!(!service.is_streaming());

    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    assert!(service.is_streaming());
    assert!(matches!(
        service.start(vec![rtmp(2)], layout(VideoCodec::H264)),
        Err(StreamingError::AlreadyStreaming)
    ));
    drop(session);
    assert!(!service.is_streaming());
    let again = service.start(vec![rtmp(2)], layout(VideoCodec::H264));
    assert!(again.is_ok(), "a dropped session frees the service");
}

// ----- isolation, resume and stop -----------------------------------------------

#[test]
fn a_blocked_destination_never_holds_up_the_others() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            block: true,
            ..Script::default()
        })],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1), rtmp(2), rtmp(3)], layout(VideoCodec::H264))
        .unwrap();
    all_until(&updates, &[1, 2, 3], is_live);
    // 10 ms of media every 5 ms: a healthy worker would have to stall
    // for about 350 ms before its queue reached the 700 ms threshold.
    let (slowest, frames) = push_until(&session, 10, Duration::from_millis(5), |frames| {
        frames == 200
    });
    eprintln!("slowest push with one destination blocked: {slowest:?}");
    assert!(
        slowest < Duration::from_millis(100),
        "a push took {slowest:?}"
    );
    // The healthy destinations receive every packet.
    for destination in [2, 3] {
        let deadline = Instant::now() + WAIT;
        while mock.sent(destination).len() < 2 * frames {
            assert!(Instant::now() < deadline, "{destination} fell behind");
            std::thread::sleep(Duration::from_millis(5));
        }
        let sent = mock.sent(destination);
        assert_eq!(sent.len(), 2 * frames);
        assert_eq!(
            sent.iter()
                .filter(|(_, track, _, _)| *track == Track::Video)
                .count(),
            frames
        );
        let status = session.statuses()[usize::try_from(destination - 1).unwrap()];
        assert_eq!(status.counters.dropped_frames(), 0);
        assert_eq!(
            status.counters.video_frames_sent,
            u64::try_from(frames).unwrap()
        );
    }
    // The blocked one dropped whole groups of pictures instead.
    let blocked = session.statuses()[0];
    assert!(blocked.counters.dropped_gop > 0, "{blocked:?}");
    assert!(blocked.counters.congestion_events > 0);
    assert!(matches!(
        blocked.status,
        LinkStatus::Live {
            congested: true,
            ..
        }
    ));
    assert_eq!(mock.sent(1), []);

    // Stop waits for the blocked send up to the drain time, then
    // interrupts it; the others unpublish.
    let started = Instant::now();
    let report = session.stop();
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(500) && took < Duration::from_secs(5),
        "{took:?}"
    );
    for destination in 1..=3 {
        assert_eq!(status_of(&report, destination).status, LinkStatus::Stopped);
    }
    assert!(
        !mock.events(1).contains(&Event::Finished(1)),
        "an interrupted connection is not unpublished"
    );
    assert!(mock.events(1).contains(&Event::Dropped(1)));
    for destination in [2, 3] {
        assert!(mock.events(destination).contains(&Event::Finished(1)));
    }
}

#[test]
fn a_keyframe_a_receiver_asks_for_is_asked_of_the_encoder() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            asks_keyframe_after: Some(5),
            ..Script::default()
        })],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_live);
    assert!(session.wants_keyframe(), "going live asks for a keyframe");
    let mut asked = 0;
    push_until(&session, 33, Duration::from_millis(2), |_| {
        asked += usize::from(session.wants_keyframe());
        mock.sent(1).len() >= 20
    });
    session.stop();
    assert_eq!(asked, 1);
}

#[test]
fn a_lost_connection_resumes_at_the_next_keyframe() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            fail_at: Some((5, PublishError::retryable(StreamFailure::ConnectionLost))),
            ..Script::default()
        })],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_live);
    assert!(session.wants_keyframe(), "going live asks for a keyframe");
    assert!(!session.wants_keyframe(), "reading clears the request");
    push_until(&session, 33, Duration::from_millis(2), |_| {
        mock.sent(1)
            .iter()
            .filter(|(connection, _, _, key)| *connection == 2 && *key)
            .count()
            >= 2
    });
    assert!(session.wants_keyframe(), "going live again asks again");
    let report = session.stop();
    let sent = mock.sent(1);
    let first = |connection: usize| {
        *sent
            .iter()
            .find(|(number, _, _, _)| *number == connection)
            .unwrap()
    };
    assert!(first(1).3, "the first connection starts at a keyframe");
    let second = first(2);
    assert_eq!(second.1, Track::Video);
    assert!(second.3, "the second connection starts at a keyframe");
    assert_eq!(second.2 % 330, 0, "keyframes are every 10 frames of 33 ms");
    let status = status_of(&report, 1);
    assert_eq!(status.status, LinkStatus::Stopped);
    assert_eq!(status.counters.reconnects, 1);
    let video = sent
        .iter()
        .filter(|(_, track, _, _)| *track == Track::Video)
        .count();
    assert_eq!(
        status.counters.video_frames_sent,
        u64::try_from(video).unwrap()
    );
    let bytes: u64 = sent
        .iter()
        .map(|(_, track, _, key)| match (track, key) {
            (Track::Video, true) => 2_000,
            (Track::Video, false) => 200,
            (Track::Audio(_), _) => 20,
        })
        .sum();
    assert_eq!(
        status.counters.bytes_sent, bytes,
        "bytes add up over connections"
    );
    let seen = phases(&statuses_until(&updates, 1, |s| *s == LinkStatus::Stopped));
    assert!(seen.contains(&LinkStatus::Reconnecting {
        attempt: 1,
        next_delay: Duration::from_millis(5),
        reason: StreamFailure::ConnectionLost
    }));
}

#[test]
fn a_graceful_stop_sends_what_is_queued_then_unpublishes() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            send_delay: Duration::from_millis(5),
            ..Script::default()
        })],
    );
    // An unbounded drain: stop waits for the worker however long it
    // takes, and must not overflow computing a deadline.
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: Duration::MAX,
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_live);
    // 40 packets, about 200 ms of sending, pushed at once: most of them
    // are still queued when stop is called. One millisecond apart, they
    // stay far below the drop thresholds.
    for ms in 0..20 {
        session.push(frame(ms, ms == 0));
        session.push(sound(ms));
    }
    let report = session.stop();
    let events = mock.events(1);
    let sent = events
        .iter()
        .filter(|event| matches!(event, Event::Sent(..)))
        .count();
    assert_eq!(sent, 40);
    assert_eq!(events[events.len() - 2], Event::Finished(1));
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
    assert_eq!(status_of(&report, 1).counters.discarded_offline, 0);
    let seen = phases(&statuses_until(&updates, 1, |s| *s == LinkStatus::Stopped));
    assert_eq!(
        seen[seen.len() - 2..],
        [LinkStatus::Stopping, LinkStatus::Stopped]
    );
}

#[test]
fn abort_interrupts_a_blocked_send_and_a_hanging_connect() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            block: true,
            ..Script::default()
        })],
    );
    mock.script(2, vec![Step::Hang]);
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: Duration::from_secs(30),
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_live);
    session.push(frame(0, true));
    let deadline = Instant::now() + WAIT;
    while mock.connects(2) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let started = Instant::now();
    let report = session.abort();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(2), "abort took {took:?}");
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
    assert_eq!(mock.events(1), [Event::Dropped(1)]);
}

#[test]
fn an_abort_never_unpublishes_a_destination_idle_on_its_queue() {
    // Live destinations with nothing queued wait on their lane: the lane
    // closing wakes them, and the abort must already be visible then.
    const DESTINATIONS: u64 = 24;
    let mock = Arc::new(Mock::default());
    let service = service(
        &mock,
        StreamingConfig {
            idle_interval: Duration::from_secs(3_600),
            ..config()
        },
        0,
    );
    let ids: Vec<u64> = (1..=DESTINATIONS).collect();
    let session = service
        .start(
            ids.iter().map(|&id| rtmp(id)).collect(),
            layout(VideoCodec::H264),
        )
        .unwrap();
    let deadline = Instant::now() + WAIT;
    while !session
        .statuses()
        .iter()
        .all(|status| is_live(&status.status))
    {
        assert!(Instant::now() < deadline, "{:?}", session.statuses());
        std::thread::sleep(Duration::from_millis(1));
    }
    let report = session.abort();
    for id in ids {
        assert_eq!(status_of(&report, id).status, LinkStatus::Stopped);
        assert_eq!(mock.events(id), [Event::Dropped(1)], "destination {id}");
    }
}

#[test]
fn a_stop_during_a_connection_attempt_or_a_backoff_is_immediate() {
    let mock = Arc::new(Mock::default());
    mock.script(1, vec![Step::Hang]);
    mock.script(
        2,
        vec![Step::Fail(PublishError::retryable(StreamFailure::TimedOut))],
    );
    // A one-hour backoff.
    let slow = StreamingConfig {
        reconnect: ReconnectPolicy {
            initial_delay: Duration::from_secs(3_600),
            max_delay: Duration::from_secs(3_600),
            max_attempts: 3,
        },
        stop_drain: Duration::from_secs(30),
        ..config()
    };
    let service = service(&mock, slow, 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    let seen = all_until(&updates, &[2], |status| {
        matches!(status, LinkStatus::Reconnecting { .. })
    });
    assert_eq!(
        seen[&2][1],
        LinkStatus::Reconnecting {
            attempt: 1,
            next_delay: Duration::from_mins(30),
            reason: StreamFailure::TimedOut
        }
    );
    let deadline = Instant::now() + WAIT;
    while mock.connects(1) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let started = Instant::now();
    let report = session.stop();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(2), "stop took {took:?}");
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
    assert_eq!(mock.connects(2), 1, "no attempt after the stop");
}

#[test]
fn dropping_a_session_joins_its_workers() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            block: true,
            ..Script::default()
        })],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    let sink = session.sink();
    statuses_until(&updates, 1, is_live);
    sink.push(frame(0, true));
    drop(session);
    // The worker ended and released its connection before `drop`
    // returned.
    assert_eq!(mock.events(1), [Event::Dropped(1)]);
    assert_eq!(service.statuses()[0].status, LinkStatus::Stopped);
    // A sink that outlives its session is harmless.
    sink.push(frame(33, false));
    assert_eq!(sink.destinations(), [DestinationId::from_raw(1)]);
}

// ----- status ---------------------------------------------------------------------

#[test]
fn statuses_report_live_bitrate_and_survive_the_session() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let before = service.subscribe();
    assert_eq!(service.statuses(), []);
    let session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    assert_eq!(session.destinations().len(), 2);
    let snapshot = service.statuses();
    assert_eq!(snapshot.len(), 2);
    assert_eq!(snapshot[0].destination.get(), 1);
    assert_eq!(snapshot[1].destination.get(), 2);
    let first = statuses_until(&before, 1, is_live);
    assert_eq!(first[0], LinkStatus::Connecting);
    push_until(&session, 10, Duration::from_millis(5), |frames| {
        frames == 40
    });
    statuses_until(
        &before,
        1,
        |status| matches!(status, LinkStatus::Live { bitrate_kbps, .. } if *bitrate_kbps > 0),
    );

    // A subscriber that went away does not stop the others.
    let later = service.subscribe();
    drop(before);
    let report = session.stop();
    let mut last = None;
    while let Ok(status) = later.recv_timeout(Duration::from_millis(100)) {
        if status.destination.get() == 2 {
            last = Some(status.status);
        }
    }
    assert_eq!(last, Some(LinkStatus::Stopped));
    assert_eq!(service.statuses(), report.destinations);
    assert!(report.destinations[0].counters.bytes_sent > 0);
    assert!(matches!(
        later.recv_timeout(Duration::from_millis(10)),
        Err(RecvTimeoutError::Timeout)
    ));

    // The next start replaces them.
    let session = service
        .start(vec![rtmp(3)], layout(VideoCodec::H264))
        .unwrap();
    let ids: Vec<u64> = service
        .statuses()
        .iter()
        .map(|status| status.destination.get())
        .collect();
    assert_eq!(ids, [3]);
    drop(session);
}

#[test]
fn packets_past_the_carried_tracks_and_invalid_ones_are_counted_apart() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let mut two_tracks = layout(VideoCodec::H264);
    two_tracks.audio.push(two_tracks.audio[0].clone());
    let session = service.start(vec![rtmp(1)], two_tracks).unwrap();
    statuses_until(&updates, 1, is_live);
    session.push(frame(0, true));
    session.push(sound(0));
    let mut second = sound(0);
    second.track = Track::Audio(1);
    session.push(second);
    let mut unknown = sound(0);
    unknown.track = Track::Audio(2);
    session.push(unknown);
    session.push(frame(-33, false));
    let report = session.stop();
    let status = status_of(&report, 1);
    assert_eq!(status.counters.rejected, 2);
    assert_eq!(status.counters.video_frames_sent, 1);
    assert_eq!(status.counters.audio_packets_sent, 1);
    assert_eq!(mock.sent(1).len(), 2);
}

#[test]
fn debug_output_never_shows_a_key() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    let texts = [
        format!("{service:?}"),
        format!("{session:?}"),
        format!("{:?}", session.sink()),
    ];
    for text in texts {
        assert!(!text.contains("sk_unit_test"), "{text}");
    }
    let error = StreamingError::DuplicateDestination(DestinationId::from_raw(7));
    assert_eq!(error.to_string(), "destination 7 appears twice");
    drop(session);
}

// ----- retrying one destination ---------------------------------------------------

/// A gate that refuses nothing.
const ACCEPT_ALL: &TargetGate<'static> = &|_, _| Ok(());

#[test]
fn a_retry_connects_a_failed_destination_again_and_leaves_the_others_alone() {
    let mock = Arc::new(Mock::default());
    // A wrong key: rejected at once, never retried on its own. The next
    // connection, after the key was fixed, is accepted.
    mock.script(
        1,
        vec![Step::Fail(PublishError::fatal(StreamFailure::Rejected))],
    );
    // A long drain, so that a stop that waits for it shows, however late
    // a shared runner is.
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: Duration::from_secs(30),
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let mut session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_failed);
    let mut pushed = 0;
    // Until the second destination sent pictures: it drops everything
    // before its first keyframe once live.
    let (_, frames) = push_until(&session, 33, Duration::from_millis(2), |frames| {
        frames >= 20
            && is_live(&session.statuses()[1].status)
            && session.statuses()[1].counters.video_frames_sent > 0
    });
    pushed += frames;

    let retried = DestinationId::from_raw(1);
    session.retry(retried, rtmp(1).1, ACCEPT_ALL).unwrap();
    // A second press before the first one's connection ends starts
    // nothing.
    assert!(matches!(
        session.retry(retried, rtmp(1).1, ACCEPT_ALL),
        Err(RetryError::NotFailed)
    ));
    let second = session.statuses()[1];
    let mut ms = i64::try_from(pushed).unwrap() * 33;
    let deadline = Instant::now() + WAIT;
    let mut live_pushes = 0;
    while live_pushes < 20 {
        assert!(
            Instant::now() < deadline,
            "the retried destination never went live"
        );
        session.push(frame(ms, pushed % 10 == 0));
        pushed += 1;
        ms += 33;
        if is_live(&session.statuses()[0].status) {
            live_pushes += 1;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let live = session.statuses()[0];
    assert!(live.live_for.is_some());
    assert_eq!(live.counters.reconnects, 0, "a retry is a new start");

    let stopping = Instant::now();
    let report = session.stop();
    let stopped_in = stopping.elapsed();
    assert!(
        stopped_in < Duration::from_secs(5),
        "stopped in {stopped_in:?}: every worker was waited for, none for the drain"
    );
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
    assert_eq!(mock.connects(1), 2, "rejected, then connected on the retry");
    assert_eq!(
        mock.connects(2),
        1,
        "the other destination never reconnected"
    );
    assert_eq!(status_of(&report, 2).counters.reconnects, 0);
    assert!(second.counters.video_frames_sent > 0);
    let other: Vec<_> = mock.sent(2);
    assert!(other.iter().all(|(connection, ..)| *connection == 1));
    let retried_sent = mock.sent(1);
    assert!(
        retried_sent[0].3,
        "the retried destination starts at a keyframe"
    );
    assert!(
        mock.events(1).contains(&Event::Finished(2)),
        "it unpublished"
    );
}

#[test]
fn a_refused_server_url_is_not_called_a_missing_one() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let refused = || Err(DestinationError::InvalidIngestUrl(UrlProblem::Fragment));
    let id = DestinationId::from_raw;
    let resolved = vec![
        (id(1), refused()),
        (id(2), Err(DestinationError::IngestUrlRequired)),
    ];
    let mut session = service.start(resolved, layout(VideoCodec::H264)).unwrap();
    let statuses = || -> Vec<_> { service.statuses().iter().map(|one| one.status).collect() };
    let failed = |reason| LinkStatus::Failed { reason };
    let expected = [
        failed(StreamFailure::InvalidServerUrl),
        failed(StreamFailure::NotConfigured),
    ];
    assert_eq!(statuses(), expected);

    session.retry(id(1), refused(), ACCEPT_ALL).unwrap();
    assert_eq!(statuses(), expected);
    assert_eq!(mock.connects(1), 0);
}

#[test]
fn a_retry_reads_the_destination_again_and_reports_a_refusal() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let missing = || {
        Err(DestinationError::MissingStreamKey(DestinationId::from_raw(
            1,
        )))
    };
    let mut session = service
        .start(
            vec![(DestinationId::from_raw(1), missing()), rtmp(2)],
            layout(VideoCodec::H264),
        )
        .unwrap();
    let failed = |reason| LinkStatus::Failed { reason };
    let id = DestinationId::from_raw(1);
    assert_eq!(
        service.statuses()[0].status,
        failed(StreamFailure::NotConfigured)
    );

    // Still no key: it fails again at once, with no connection.
    session.retry(id, missing(), ACCEPT_ALL).unwrap();
    assert_eq!(
        service.statuses()[0].status,
        failed(StreamFailure::NotConfigured)
    );
    // Moved to a protocol the transport lacks, then to a platform the
    // gate refuses: each refusal is the new reason.
    session
        .retry(id, target(1, Protocol::Srt).1, ACCEPT_ALL)
        .unwrap();
    assert_eq!(
        service.statuses()[0].status,
        failed(StreamFailure::UnsupportedProtocol)
    );
    session
        .retry(id, rtmp(1).1, &|_, _| Err(StreamFailure::UnsupportedCodec))
        .unwrap();
    assert_eq!(
        service.statuses()[0].status,
        failed(StreamFailure::UnsupportedCodec)
    );
    assert_eq!(mock.connects(1), 0);

    // Not a destination of this stream, or not failed.
    assert!(matches!(
        session.retry(DestinationId::from_raw(9), rtmp(9).1, ACCEPT_ALL),
        Err(RetryError::UnknownDestination(other)) if other.get() == 9
    ));
    statuses_until(&service.subscribe(), 2, |_| true);
    let deadline = Instant::now() + WAIT;
    while !is_live(&service.statuses()[1].status) {
        assert!(
            Instant::now() < deadline,
            "the second destination never went live"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(
        session.retry(DestinationId::from_raw(2), rtmp(2).1, ACCEPT_ALL),
        Err(RetryError::NotFailed)
    ));
    let report = session.stop();
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
}

#[test]
fn retries_never_pile_up_worker_handles() {
    let mock = Arc::new(Mock::default());
    let refused = Step::Fail(PublishError::fatal(StreamFailure::Certificate));
    mock.script(1, vec![refused; 6]);
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: Duration::from_secs(30),
            ..config()
        },
        0,
    );
    let updates = service.subscribe();
    let mut session = service
        .start(vec![rtmp(1)], layout(VideoCodec::H264))
        .unwrap();
    let id = DestinationId::from_raw(1);
    // A failed worker says so before it ends: wait until its handle is
    // reaped, so each retry adds one handle to none.
    let reaped = |session: &mut StreamSession| {
        let deadline = Instant::now() + WAIT;
        loop {
            session.reap();
            if session.workers.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "a failed worker never ended");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    for _ in 0..5 {
        statuses_until(&updates, 1, is_failed);
        reaped(&mut session);
        session.retry(id, rtmp(1).1, ACCEPT_ALL).unwrap();
        assert_eq!(
            session.workers.len(),
            1,
            "{} handles after a retry",
            session.workers.len()
        );
    }
    statuses_until(&updates, 1, is_failed);
    assert_eq!(mock.connects(1), 6);
    let stopping = Instant::now();
    let report = session.stop();
    assert!(stopping.elapsed() < Duration::from_secs(5));
    assert_eq!(
        report.destinations[0].status,
        LinkStatus::Failed {
            reason: StreamFailure::Certificate
        }
    );
}

// ----- audio per destination ----------------------------------------------------

/// The mock, with transports that carry two audio tracks; it keeps the
/// layout of every connection.
#[derive(Debug, Default)]
struct TwoTracks {
    mock: Arc<Mock>,
    layouts: Mutex<HashMap<u64, Vec<StreamLayout>>>,
}

impl PublishTransport for TwoTracks {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        self.mock.capabilities(protocol).map(|caps| TransportCaps {
            max_audio_tracks: 2,
            ..caps
        })
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        self.layouts
            .lock()
            .unwrap()
            .entry(target.destination.get())
            .or_default()
            .push(layout.clone());
        self.mock.connect(target, layout, abort)
    }
}

/// Three stream audio tracks told apart by their bitrates: 160 the
/// streaming mix, 96 destination 1's own mix, 128 the VOD track.
fn three_tracks() -> StreamLayout {
    let mut stream = layout(VideoCodec::H264);
    for bitrate in [96, 128] {
        let mut track = stream.audio[0].clone();
        track.bitrate_kbps = bitrate;
        stream.audio.push(track);
    }
    stream
}

/// Destination 1 publishes its own mix and the VOD track; the others the
/// streaming mix and the VOD track.
fn per_destination() -> AudioSelection {
    AudioSelection {
        default: Some(vec![0, 2]),
        destinations: vec![(DestinationId::from_raw(1), vec![1, 2])],
        ..AudioSelection::default()
    }
}

/// A keyframe, then one packet of each stream audio track `k` at `k` ms,
/// so what a destination sent tells which track it was.
fn push_every_track(session: &StreamSession) {
    session.push(frame(0, true));
    for track in 0..3_u8 {
        let mut packet = sound(i64::from(track));
        packet.track = Track::Audio(track);
        session.push(packet);
    }
}

#[test]
fn each_destination_publishes_its_own_audio_tracks() {
    let transport = Arc::new(TwoTracks::default());
    let service = StreamingService::new(
        Arc::clone(&transport) as Arc<dyn PublishTransport>,
        config(),
    )
    .with_jitter(Arc::new(FixedJitter(0)));
    let updates = service.subscribe();
    let session = service
        .start_routed(
            vec![rtmp(1), rtmp(2)],
            three_tracks(),
            &per_destination(),
            ACCEPT_ALL,
        )
        .unwrap();
    all_until(&updates, &[1, 2], is_live);
    push_every_track(&session);
    let report = session.stop();

    let bitrates = |destination: u64| -> Vec<Vec<u32>> {
        transport.layouts.lock().unwrap()[&destination]
            .iter()
            .map(|layout| layout.audio.iter().map(|t| t.bitrate_kbps).collect())
            .collect()
    };
    assert_eq!(bitrates(1), [vec![96, 128]]);
    assert_eq!(bitrates(2), [vec![160, 128]]);
    // (connection, track, dts in ms, keyframe): each destination's own
    // mix is its audio track 0 and the VOD track its track 1.
    assert_eq!(
        transport.mock.sent(1),
        [
            (1, Track::Video, 0, true),
            (1, Track::Audio(0), 1, true),
            (1, Track::Audio(1), 2, true),
        ]
    );
    assert_eq!(
        transport.mock.sent(2),
        [
            (1, Track::Video, 0, true),
            (1, Track::Audio(0), 0, true),
            (1, Track::Audio(1), 2, true),
        ]
    );
    for destination in [1, 2] {
        let counters = status_of(&report, destination).counters;
        assert_eq!(counters.audio_packets_sent, 2);
        assert_eq!(counters.rejected, 0);
    }
}

#[test]
fn a_transport_with_one_audio_track_publishes_only_the_destination_mix() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let session = service
        .start_routed(
            vec![rtmp(1), rtmp(2)],
            three_tracks(),
            &per_destination(),
            ACCEPT_ALL,
        )
        .unwrap();
    all_until(&updates, &[1, 2], is_live);
    push_every_track(&session);
    session.stop();
    // No VOD track over a transport that carries one audio track.
    assert_eq!(
        mock.sent(1),
        [(1, Track::Video, 0, true), (1, Track::Audio(0), 1, true)]
    );
    assert_eq!(
        mock.sent(2),
        [(1, Track::Video, 0, true), (1, Track::Audio(0), 0, true)]
    );
}

/// The mock, carrying two audio tracks to destination 1 only, as RTMP
/// does for a platform that takes a second track (ADR-0181).
#[derive(Debug, Default)]
struct SecondTrackForOne {
    mock: Arc<Mock>,
}

impl PublishTransport for SecondTrackForOne {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        self.mock.capabilities(protocol)
    }

    fn target_capabilities(&self, target: &PublishTarget) -> Option<TransportCaps> {
        let caps = self.capabilities(target.protocol)?;
        Some(if target.destination.get() == 1 {
            TransportCaps {
                max_audio_tracks: 2,
                ..caps
            }
        } else {
            caps
        })
    }

    fn connect(
        &self,
        target: &PublishTarget,
        layout: &StreamLayout,
        abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        self.mock.connect(target, layout, abort)
    }
}

#[test]
fn each_destination_is_planned_with_what_the_transport_carries_to_it() {
    let transport = Arc::new(SecondTrackForOne::default());
    let service = StreamingService::new(
        Arc::clone(&transport) as Arc<dyn PublishTransport>,
        config(),
    )
    .with_jitter(Arc::new(FixedJitter(0)));
    let updates = service.subscribe();
    let session = service
        .start_routed(
            vec![rtmp(1), rtmp(2)],
            three_tracks(),
            &per_destination(),
            ACCEPT_ALL,
        )
        .unwrap();
    all_until(&updates, &[1, 2], is_live);
    push_every_track(&session);
    let report = session.stop();
    // Destination 1 is carried its mix and the VOD track, destination 2
    // over the same protocol its mix alone.
    assert_eq!(
        transport.mock.sent(1),
        [
            (1, Track::Video, 0, true),
            (1, Track::Audio(0), 1, true),
            (1, Track::Audio(1), 2, true),
        ]
    );
    assert_eq!(
        transport.mock.sent(2),
        [(1, Track::Video, 0, true), (1, Track::Audio(0), 0, true)]
    );
    assert_eq!(status_of(&report, 1).counters.audio_packets_sent, 2);
    assert_eq!(status_of(&report, 2).counters.audio_packets_sent, 1);
}

#[test]
fn a_selection_of_a_missing_track_is_refused_before_anything_runs() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let selection = AudioSelection {
        default: None,
        destinations: vec![(DestinationId::from_raw(2), vec![0, 3])],
        ..AudioSelection::default()
    };
    assert!(matches!(
        service.start_routed(vec![rtmp(1), rtmp(2)], three_tracks(), &selection, ACCEPT_ALL),
        Err(StreamingError::InvalidAudioSelection(SelectionProblem {
            destination: Some(id),
            track: 3,
        })) if id.get() == 2
    ));
    assert!(!service.is_streaming());
    assert_eq!(mock.connects(1) + mock.connects(2), 0);

    // Without a selection every destination publishes the whole layout,
    // as `start` does.
    let updates = service.subscribe();
    let session = service
        .start_routed(
            vec![rtmp(1)],
            three_tracks(),
            &AudioSelection::all(),
            ACCEPT_ALL,
        )
        .unwrap();
    statuses_until(&updates, 1, is_live);
    push_every_track(&session);
    session.stop();
    assert_eq!(
        mock.sent(1),
        [(1, Track::Video, 0, true), (1, Track::Audio(0), 0, true)]
    );
}

#[test]
fn a_routing_document_gives_each_destination_its_own_mix() {
    use crate::ports::audio_engine::TapId;
    use crate::ports::encoding::BackendId;
    use crate::services::audio_plan::outputs::add_stream_outputs;
    use crate::services::recording_audio::AudioRecordingPlan;
    use openrecord_domain::audio_routing::{
        default_document, validate, CustomMixEntry, DestinationMix, MixRef, TapPoint,
    };

    // Destination 1 has a mix of its own, destination 2 follows track 2,
    // destination 3 has none: it gets the streaming mix, the Master bus.
    // Track 4 is the VOD track.
    let mut document = default_document();
    let (second, fourth) = (document.tracks[1].id, document.tracks[3].id);
    document.routes.vod = Some(fourth);
    document.routes.destination_mixes = vec![
        (
            DestinationId::from_raw(1),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: document.inputs[0].id,
                gain: 0.5,
                muted: false,
                tap: TapPoint::PostFader,
            }]),
        ),
        (
            DestinationId::from_raw(2),
            DestinationMix::Follow(MixRef::Track(second)),
        ),
    ];
    let routing = validate(&document).unwrap();
    let mut plan = AudioRecordingPlan::from_routing(&routing, BackendId::new("aac")).unwrap();
    let audio = add_stream_outputs(&mut plan, &routing);
    let mut stream = layout(VideoCodec::H264);
    stream.audio = audio
        .tracks
        .iter()
        .map(|index| {
            let encoder = &plan.tracks[*index].encoder;
            AudioTrackInfo {
                codec: encoder.codec,
                sample_rate: encoder.sample_rate,
                channels: encoder.channels,
                bitrate_kbps: encoder.bitrate_kbps,
                decoder_config: Bytes::from_static(&[0x11, 0x90]),
            }
        })
        .collect();
    // The stream index of the track that reads `tap`, as a dts in ms.
    let at = |tap: TapId| -> i64 {
        let index = audio
            .tracks
            .iter()
            .position(|t| plan.tracks[*t].tap == tap)
            .unwrap();
        i64::try_from(index).unwrap()
    };
    let master = document.master().unwrap().id;

    let transport = Arc::new(TwoTracks::default());
    let service = StreamingService::new(
        Arc::clone(&transport) as Arc<dyn PublishTransport>,
        config(),
    )
    .with_jitter(Arc::new(FixedJitter(0)));
    let updates = service.subscribe();
    let session = service
        .start_routed(
            vec![rtmp(1), rtmp(2), rtmp(3)],
            stream,
            &audio.audio_selection(),
            ACCEPT_ALL,
        )
        .unwrap();
    all_until(&updates, &[1, 2, 3], is_live);
    // One packet of each stream track, at its own index in ms.
    session.push(frame(0, true));
    for index in 0..audio.tracks.len() {
        let mut packet = sound(i64::try_from(index).unwrap());
        packet.track = Track::Audio(u8::try_from(index).unwrap());
        session.push(packet);
    }
    session.stop();

    let vod = at(TapId::Track(fourth));
    for (destination, own) in [
        (1, at(TapId::Destination(DestinationId::from_raw(1)))),
        (2, at(TapId::Track(second))),
        (3, at(TapId::Bus(master))),
    ] {
        // Sent in the order pushed, which is the stream's track order.
        let mut sent = transport.mock.sent(destination);
        sent.sort_by_key(|(_, track, _, _)| match track {
            Track::Video => 0,
            Track::Audio(index) => 1 + u16::from(*index),
        });
        assert_eq!(
            sent,
            [
                (1, Track::Video, 0, true),
                (1, Track::Audio(0), own, true),
                (1, Track::Audio(1), vod, true),
            ],
            "destination {destination}"
        );
    }
}

// ----- one destination stopped and started alone --------------------------------

mod one_destination;
