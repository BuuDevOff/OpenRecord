//! One destination stopped and started again while another stays live
//! (ADR-0234), through `StreamingService` and `RtmpTransport` to two
//! in-process fake servers on the loopback.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::streaming::{DestinationStatus, LinkStatus, StreamStatusPort};
use openrecord_application::services::destinations::{PublishTarget, ResolvedTarget};
use openrecord_application::services::streaming::{
    FixedJitter, StreamSession, StreamingConfig, StreamingService,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::{Protocol, ReconnectPolicy};
use openrecord_streaming::{RtmpTransport, TlsTrust};

use support::fake_rtmp::{Behavior, FakeRtmp, Message, Session};
use support::{annex_b_frame, audio, config, h264_layout, video, KEY};

const KEPT: u64 = 1;
const TOGGLED: u64 = 2;

/// Frames between keyframes: half a second at 30 fps.
const GOP: usize = 15;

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

fn service() -> StreamingService {
    StreamingService::new(
        Arc::new(RtmpTransport::new(config(TlsTrust::Platform))),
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

fn status_of(statuses: &[DestinationStatus], destination: u64) -> LinkStatus {
    statuses
        .iter()
        .find(|status| status.destination.get() == destination)
        .map(|status| status.status)
        .unwrap()
}

/// Video messages carrying a frame, not a sequence header.
fn frames(session: &Session) -> Vec<&Message> {
    session
        .of_type(9)
        .into_iter()
        .filter(|message| message.payload.get(1) == Some(&1))
        .collect()
}

/// Video frames a server's connection `index` received so far.
fn received(server: &FakeRtmp, index: usize) -> usize {
    server
        .sessions()
        .get(index)
        .map_or(0, |session| frames(session).len())
}

/// What the test pushed so far.
#[derive(Default)]
struct Feed {
    frames: usize,
}

impl Feed {
    /// Push 30 fps of video and audio, a keyframe every [`GOP`] frames,
    /// one frame time apart and never in a burst, until `done` holds.
    fn until(&mut self, session: &StreamSession, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(
                Instant::now() < deadline,
                "gave up after {} frames",
                self.frames
            );
            let ms = i64::try_from(self.frames).unwrap() * 1_000 / 30;
            let keyframe = self.frames.is_multiple_of(GOP);
            let size = if keyframe { 16 * 1024 } else { 2 * 1024 };
            session.push(video(ms, ms, keyframe, annex_b_frame(keyframe, size, 0x5A)));
            session.push(audio(0, ms, vec![0x21; 300]));
            self.frames += 1;
            std::thread::sleep(Duration::from_millis(33));
        }
    }
}

fn wait_for(service: &StreamingService, destination: u64, wanted: fn(&LinkStatus) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !wanted(&status_of(&service.statuses(), destination)) {
        assert!(Instant::now() < deadline, "{:#?}", service.statuses());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn one_destination_unpublishes_and_publishes_again_while_the_other_stays_live() {
    let kept = FakeRtmp::start(vec![Behavior::default()]);
    let toggled = FakeRtmp::start(vec![Behavior::default(), Behavior::default()]);
    let service = service();
    let toggled_url = toggled.url("rtmp", "127.0.0.1", "live");
    let mut session = service
        .start(
            vec![
                resolved(KEPT, kept.url("rtmp", "127.0.0.1", "live")),
                resolved(TOGGLED, toggled_url.clone()),
            ],
            h264_layout(true),
        )
        .unwrap();
    for destination in [KEPT, TOGGLED] {
        wait_for(&service, destination, |status| {
            matches!(status, LinkStatus::Live { .. })
        });
    }
    let mut feed = Feed::default();
    feed.until(&session, || {
        received(&kept, 0) >= 20 && received(&toggled, 0) >= 20
    });

    // Stopped alone: it unpublishes and its connection closes.
    let stopped = session
        .stop_destination(DestinationId::from_raw(TOGGLED))
        .unwrap();
    assert_eq!(stopped.status, LinkStatus::Stopped);
    let first = toggled.wait_until(Duration::from_secs(10), |sessions| sessions[0].ended);
    let names = first[0].command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
    let toggled_frames = frames(&first[0]).len();

    // The other destination goes on, on its only connection.
    let kept_before = received(&kept, 0);
    feed.until(&session, || received(&kept, 0) >= kept_before + 30);
    assert_eq!(toggled.sessions().len(), 1, "no new connection");
    assert_eq!(
        received(&toggled, 0),
        toggled_frames,
        "nothing after the stop"
    );
    assert_eq!(status_of(&service.statuses(), TOGGLED), LinkStatus::Stopped);

    // Started again: a new connection that restarts at timestamp 0 with
    // the metadata, both sequence headers and a keyframe.
    session
        .start_destination(
            DestinationId::from_raw(TOGGLED),
            resolved(TOGGLED, toggled_url).1,
            &|_, _| Ok(()),
        )
        .unwrap();
    wait_for(&service, TOGGLED, |status| {
        matches!(status, LinkStatus::Live { .. })
    });
    feed.until(&session, || received(&toggled, 1) >= 10);
    let second = &toggled.sessions()[1];
    assert_eq!(
        second.command_names()[..6],
        [
            "connect",
            "releaseStream",
            "FCPublish",
            "createStream",
            "publish",
            "@setDataFrame"
        ]
    );
    let start: Vec<(u8, u8, u8, u32)> = second
        .media()
        .iter()
        .take(3)
        .map(|m| (m.type_id, m.payload[0], m.payload[1], m.timestamp))
        .collect();
    assert_eq!(
        start,
        [(9, 0x17, 0, 0), (8, 0xAF, 0, 0), (9, 0x17, 1, 0)],
        "headers, then a keyframe at 0"
    );

    let pushed = feed.frames;
    let report = session.stop();
    for destination in [KEPT, TOGGLED] {
        assert_eq!(
            status_of(&report.destinations, destination),
            LinkStatus::Stopped
        );
    }
    let kept_sessions = kept.wait_until(Duration::from_secs(10), |s| s[0].ended);
    assert_eq!(kept_sessions.len(), 1, "never reconnected");
    assert_eq!(
        frames(&kept_sessions[0]).len(),
        pushed,
        "every frame reached the destination that stayed live"
    );
    let toggled_sessions =
        toggled.wait_until(Duration::from_secs(10), |s| s.len() == 2 && s[1].ended);
    let names = toggled_sessions[1].command_names();
    assert_eq!(names[names.len() - 2..], ["FCUnpublish", "deleteStream"]);
}
