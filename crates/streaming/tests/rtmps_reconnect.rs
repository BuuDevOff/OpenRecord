//! RTMPS reconnection through `StreamingService` and `RtmpTransport`
//! (TASK.md 9.2, ADR-0023): every new connection verifies the server's
//! certificate again, a connection lost over TLS comes back over TLS from
//! a keyframe, and a server whose certificate no longer verifies on the
//! way back fails at once, without spending the attempt budget, while a
//! healthy destination of the same stream keeps every frame.
//!
//! Everything runs on loopback against in-process fake servers with
//! throw-away certificate authorities. A small TCP relay in front of two
//! servers stands for a host whose certificate changes between two
//! connections.
#![allow(clippy::too_many_lines)]

mod support;

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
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
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::certs::TestCa;
use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, audio, config, h264_layout, video, KEY};

const SECURE: u64 = 1;
const HEALTHY: u64 = 2;

/// Frames between keyframes: half a second at 30 fps.
const GOP: usize = 15;

/// Media messages the first secure connection carries before the server
/// drops it: the metadata is not one, the two sequence headers are.
const DROP_AFTER: usize = 40;

/// The first byte of a TLS handshake record.
const TLS_HANDSHAKE: u8 = 0x16;

const WAIT: Duration = Duration::from_secs(20);

const LIVE: LinkStatus = LinkStatus::Live {
    bitrate_kbps: 0,
    dropped_frames: 0,
    congested: false,
};

fn resolved(destination: u64, protocol: Protocol, url: String) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol,
            server_url: url,
            stream_key: Some(Secret::new(KEY)),
            srt_passphrase: None,
        }),
    )
}

/// 50 ms then 100 ms between attempts, three attempts, full delays; only
/// `ca` is trusted.
fn service(ca: &TestCa) -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Roots(ca.roots())))),
        StreamingConfig {
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_millis(50),
                max_delay: Duration::from_millis(200),
                max_attempts: 3,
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
}

impl History {
    fn drain(&mut self, updates: &Receiver<DestinationStatus>) {
        while let Ok(status) = updates.try_recv() {
            let phase = match status.status {
                LinkStatus::Live { .. } => LIVE,
                other => other,
            };
            let phases = self.phases.entry(status.destination.get()).or_default();
            if phases.last() != Some(&phase) {
                phases.push(phase);
            }
        }
    }

    fn of(&self, destination: u64) -> &[LinkStatus] {
        self.phases.get(&destination).map_or(&[], Vec::as_slice)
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

/// Wait until every destination of `ids` is live.
fn wait_live(service: &StreamingService, ids: &[u64]) {
    let deadline = Instant::now() + WAIT;
    while !ids.iter().all(|&destination| {
        matches!(
            status_of(&service.statuses(), destination).status,
            LinkStatus::Live { .. }
        )
    }) {
        assert!(Instant::now() < deadline, "{:#?}", service.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Push video frame `index` and its audio frame, at 30 fps from `started`.
fn push_paced(session: &StreamSession, started: Instant, index: usize) {
    let ms = i64::try_from(index).unwrap() * 1_000 / 30;
    let keyframe = index.is_multiple_of(GOP);
    let size = if keyframe { 16 * 1024 } else { 2 * 1024 };
    session.push(video(ms, ms, keyframe, annex_b_frame(keyframe, size, 0x5A)));
    session.push(audio(0, ms, vec![0x21; 300]));
    let next = started + Duration::from_millis(u64::try_from(index + 1).unwrap() * 1_000 / 30);
    if let Some(wait) = next.checked_duration_since(Instant::now()) {
        std::thread::sleep(wait);
    }
}

/// Every session went through TLS and its certificate verified.
fn assert_verified(sessions: &[Session]) {
    for session in sessions {
        assert_eq!(session.first_byte, Some(TLS_HANDSHAKE), "{session:?}");
        assert_eq!(session.tls_error, None, "{session:?}");
        assert_eq!(session.c0, Some(3), "{session:?}");
    }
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
    let first: Vec<(u8, u8, u8, u32)> = session
        .media()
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
fn a_lost_rtmps_connection_comes_back_verified_and_resumes_at_a_keyframe() {
    let ca = TestCa::new("Open Record Test CA");
    let secure = FakeRtmp::start_tls(
        vec![
            Behavior {
                close_after_media: Some(DROP_AFTER),
                ..Behavior::default()
            },
            Behavior::default(),
        ],
        ca.server(&["127.0.0.1", "localhost"]).server_config(),
    );
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    let service = service(&ca);
    let updates = service.subscribe();
    let session = service
        .start(
            vec![
                resolved(
                    SECURE,
                    Protocol::Rtmps,
                    secure.url("rtmps", "127.0.0.1", "live"),
                ),
                resolved(
                    HEALTHY,
                    Protocol::Rtmp,
                    healthy.url("rtmp", "127.0.0.1", "live"),
                ),
            ],
            h264_layout(true),
        )
        .unwrap();
    let mut history = History::default();
    wait_live(&service, &[SECURE, HEALTHY]);

    let started = Instant::now();
    let deadline = started + WAIT;
    let mut frames = 0_usize;
    loop {
        history.drain(&updates);
        let resumed = secure
            .sessions()
            .get(1)
            .is_some_and(|session| coded(session, 9).len() >= GOP);
        if frames >= 90 && resumed {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "after {frames} frames: {history:#?} {:#?}",
            service.statuses()
        );
        push_paced(&session, started, frames);
        frames += 1;
    }
    let report = session.stop();
    history.drain(&updates);

    assert_eq!(
        history.of(SECURE),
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
    let secure_status = status_of(&report.destinations, SECURE);
    assert_eq!(secure_status.counters.reconnects, 1);
    let sessions = secure.wait_until(WAIT, |s| s.len() == 2 && s[1].ended);
    assert_verified(&sessions);
    assert_eq!(sessions[0].media().len(), DROP_AFTER);
    assert_restarts_cleanly(&sessions[1]);
    let names = sessions[1].command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);

    // The healthy destination never noticed.
    let healthy_status = status_of(&report.destinations, HEALTHY);
    let frames_u64 = u64::try_from(frames).unwrap();
    assert_eq!(healthy_status.status, LinkStatus::Stopped);
    assert_eq!(healthy_status.counters.video_frames_sent, frames_u64);
    assert_eq!(healthy_status.counters.audio_packets_sent, frames_u64);
    assert_eq!(healthy_status.counters.dropped_frames(), 0);
    assert_eq!(healthy_status.counters.reconnects, 0);
    let received = healthy.wait_until(WAIT, |s| s.len() == 1 && s[0].ended);
    assert_eq!(coded(&received[0], 9).len(), frames);
    assert_eq!(coded(&received[0], 8).len(), frames);
}

#[test]
fn a_certificate_that_no_longer_verifies_on_the_way_back_fails_at_once() {
    let trusted = TestCa::new("Trusted CA");
    let other = TestCa::new("Other CA");
    let first = FakeRtmp::start_tls(
        vec![Behavior {
            close_after_media: Some(DROP_AFTER),
            ..Behavior::default()
        }],
        trusted.server(&["127.0.0.1"]).server_config(),
    );
    let impostor = FakeRtmp::start_tls(
        vec![Behavior::default()],
        other.server(&["127.0.0.1"]).server_config(),
    );
    // One address: the first connection reaches the trusted server, every
    // later one the other.
    let relay = Relay::start(first.port(), impostor.port());
    let healthy = FakeRtmp::start(vec![Behavior::default()]);
    let service = service(&trusted);
    let updates = service.subscribe();
    let session = service
        .start(
            vec![
                resolved(
                    SECURE,
                    Protocol::Rtmps,
                    format!("rtmps://127.0.0.1:{}/live", relay.port()),
                ),
                resolved(
                    HEALTHY,
                    Protocol::Rtmp,
                    healthy.url("rtmp", "127.0.0.1", "live"),
                ),
            ],
            h264_layout(true),
        )
        .unwrap();
    let mut history = History::default();
    wait_live(&service, &[SECURE, HEALTHY]);

    let started = Instant::now();
    let deadline = started + WAIT;
    let mut frames = 0_usize;
    let mut failed_at = None;
    loop {
        history.drain(&updates);
        let failed = matches!(
            status_of(&service.statuses(), SECURE).status,
            LinkStatus::Failed { .. }
        );
        if failed {
            failed_at.get_or_insert(frames);
        }
        // A second's worth of frames after the failure.
        if failed_at.is_some_and(|at| frames >= at + 30) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "after {frames} frames: {history:#?} {:#?}",
            service.statuses()
        );
        push_paced(&session, started, frames);
        frames += 1;
    }
    let report = session.stop();
    history.drain(&updates);

    // Lost, one wait, then the certificate: no second attempt.
    assert_eq!(
        history.of(SECURE),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Reconnecting {
                attempt: 1,
                next_delay: Duration::from_millis(50),
                reason: StreamFailure::ConnectionLost
            },
            LinkStatus::Failed {
                reason: StreamFailure::Certificate
            }
        ]
    );
    assert_eq!(
        status_of(&report.destinations, SECURE).status,
        LinkStatus::Failed {
            reason: StreamFailure::Certificate
        }
    );
    assert_eq!(relay.accepted(), 2, "one connection, then one attempt");
    let trusted_sessions = first.wait_until(WAIT, |s| s.len() == 1 && s[0].ended);
    assert_verified(&trusted_sessions);
    assert_eq!(trusted_sessions[0].media().len(), DROP_AFTER);
    let refused = impostor.wait_until(WAIT, |s| s.len() == 1 && s[0].ended);
    let refused = &refused[0];
    assert_eq!(refused.first_byte, Some(TLS_HANDSHAKE));
    assert!(refused.tls_error.is_some(), "{refused:?}");
    assert_eq!(refused.c0, None, "no RTMP byte after a failed verification");
    assert!(refused.messages.is_empty());

    // The healthy destination kept every frame.
    let healthy_status = status_of(&report.destinations, HEALTHY);
    let frames_u64 = u64::try_from(frames).unwrap();
    assert_eq!(healthy_status.status, LinkStatus::Stopped);
    assert_eq!(healthy_status.counters.video_frames_sent, frames_u64);
    assert_eq!(healthy_status.counters.dropped_frames(), 0);
    let received = healthy.wait_until(WAIT, |s| s.len() == 1 && s[0].ended);
    assert_eq!(coded(&received[0], 9).len(), frames);
    assert_eq!(coded(&received[0], 8).len(), frames);
}

/// A loopback TCP relay: its first accepted connection goes to `first`,
/// every later one to `later`. Bytes are copied both ways unchanged.
struct Relay {
    addr: SocketAddr,
    accepted: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl Relay {
    fn start(first: u16, later: u16) -> Self {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let accepted = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let accept = {
            let accepted = Arc::clone(&accepted);
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut pipes = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((client, _)) => {
                            let index = accepted.fetch_add(1, Ordering::SeqCst);
                            let port = if index == 0 { first } else { later };
                            client.set_nonblocking(false).unwrap();
                            let server =
                                TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port)))
                                    .unwrap();
                            pipes.push(pipe(
                                client.try_clone().unwrap(),
                                server.try_clone().unwrap(),
                            ));
                            pipes.push(pipe(server, client));
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
                for pipe in pipes {
                    let _ = pipe.join();
                }
            })
        };
        Self {
            addr,
            accepted,
            stop,
            accept: Some(accept),
        }
    }

    fn port(&self) -> u16 {
        self.addr.port()
    }

    fn accepted(&self) -> usize {
        self.accepted.load(Ordering::SeqCst)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

/// Copy `from` to `to` until either side ends, then close both, so the
/// other direction ends too.
fn pipe(mut from: TcpStream, mut to: TcpStream) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 16 * 1024];
        loop {
            match from.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if to.write_all(&buffer[..read]).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = from.shutdown(Shutdown::Both);
        let _ = to.shutdown(Shutdown::Both);
    })
}
