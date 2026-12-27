//! One destination stopped and started again while the others stay live
//! (ADR-0234), over the scripted transport.

use super::*;

/// What a test pushed so far: the next timestamp and the frame count.
#[derive(Debug, Default)]
struct Feed {
    ms: i64,
    frames: usize,
}

impl Feed {
    /// Push a frame and an audio packet 33 ms apart, a keyframe every 10
    /// frames, until `done` holds or the wait runs out.
    fn until(&mut self, session: &StreamSession, done: impl Fn(&StreamSession) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(session) {
            assert!(
                Instant::now() < deadline,
                "gave up after {} frames: {:?}",
                self.frames,
                session.statuses()
            );
            session.push(frame(self.ms, self.frames.is_multiple_of(10)));
            session.push(sound(self.ms));
            self.ms += 33;
            self.frames += 1;
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn frames_sent(session: &StreamSession, index: usize) -> u64 {
    session.statuses()[index].counters.video_frames_sent
}

/// The video packets connection `connection` of `destination` sent.
fn video_of(mock: &Mock, destination: u64, connection: usize) -> Vec<(i64, bool)> {
    mock.sent(destination)
        .into_iter()
        .filter(|(number, track, ..)| *number == connection && *track == Track::Video)
        .map(|(_, _, ms, key)| (ms, key))
        .collect()
}

#[test]
fn one_destination_stops_and_starts_again_while_the_other_stays_live() {
    let mock = Arc::new(Mock::default());
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let mut session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    let mut feed = Feed::default();
    feed.until(&session, |session| {
        frames_sent(session, 0) > 0 && frames_sent(session, 1) > 0
    });

    let stopped_id = DestinationId::from_raw(1);
    let stopped = session.stop_destination(stopped_id).unwrap();
    assert_eq!(stopped.status, LinkStatus::Stopped);
    assert!(
        mock.events(1).contains(&Event::Finished(1)),
        "it unpublished: {:?}",
        mock.events(1)
    );
    assert_eq!(
        phases(&statuses_until(&updates, 1, |status| *status == LinkStatus::Stopped)),
        [
            LinkStatus::Connecting,
            LIVE,
            LinkStatus::Stopping,
            LinkStatus::Stopped
        ]
    );
    let sent_at_stop = mock.sent(1).len();
    let ms_at_stop = feed.ms;

    // The other destination goes on with the same connection.
    let other_before = frames_sent(&session, 1);
    feed.until(&session, |session| {
        frames_sent(session, 1) >= other_before + 20
    });
    assert_eq!(mock.sent(1).len(), sent_at_stop, "nothing after the stop");
    assert_eq!(session.statuses()[0].status, LinkStatus::Stopped);
    assert!(is_live(&session.statuses()[1].status));
    assert_eq!(mock.connects(1), 1, "never reconnected on its own");
    assert_eq!(mock.connects(2), 1);

    // A stopped destination is not failed: Retry leaves it alone, and a
    // second stop changes nothing.
    assert!(matches!(
        session.retry(stopped_id, rtmp(1).1, ACCEPT_ALL),
        Err(RetryError::NotFailed)
    ));
    assert_eq!(
        session.stop_destination(stopped_id).unwrap().status,
        LinkStatus::Stopped
    );
    assert_eq!(mock.connects(1), 1);

    // Started again: a new connection that begins at a keyframe.
    session
        .start_destination(stopped_id, rtmp(1).1, ACCEPT_ALL)
        .unwrap();
    assert!(matches!(
        session.start_destination(stopped_id, rtmp(1).1, ACCEPT_ALL),
        Err(RetryError::NotFailed)
    ));
    feed.until(&session, |_| video_of(&mock, 1, 2).len() >= 5);
    let restarted = video_of(&mock, 1, 2);
    assert!(restarted[0].1, "starts at a keyframe: {restarted:?}");
    assert!(
        restarted[0].0 >= ms_at_stop,
        "with packets pushed after the stop: {restarted:?}"
    );
    assert_eq!(session.statuses()[0].counters.reconnects, 0);

    let report = session.stop();
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
    assert_eq!(mock.connects(1), 2);
    assert_eq!(
        mock.connects(2),
        1,
        "the other destination never reconnected"
    );
    assert!(mock.events(1).contains(&Event::Finished(2)));
    assert!(mock.events(2).contains(&Event::Finished(1)));
}

#[test]
fn a_stop_during_a_connection_attempt_or_a_backoff_does_not_wait() {
    let mock = Arc::new(Mock::default());
    mock.script(1, vec![Step::Hang]);
    mock.script(
        2,
        vec![Step::Fail(PublishError::retryable(
            StreamFailure::ConnectionRefused,
        ))],
    );
    // A drain and a backoff far longer than the test may take.
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: Duration::from_secs(30),
            reconnect: ReconnectPolicy {
                initial_delay: Duration::from_secs(30),
                max_delay: Duration::from_secs(30),
                max_attempts: 3,
            },
            ..config()
        },
        u16::MAX,
    );
    let updates = service.subscribe();
    let mut session = service
        .start(vec![rtmp(1), rtmp(2), rtmp(3)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 2, |status| {
        matches!(status, LinkStatus::Reconnecting { .. })
    });
    // The first destination's connection hangs until it is aborted.
    assert_eq!(session.statuses()[0].status, LinkStatus::Connecting);

    for id in [1, 2] {
        let started = Instant::now();
        let status = session
            .stop_destination(DestinationId::from_raw(id))
            .unwrap();
        assert_eq!(status.status, LinkStatus::Stopped);
        let took = started.elapsed();
        assert!(took < Duration::from_secs(10), "{id} stopped in {took:?}");
    }
    assert_eq!(
        mock.connects(2),
        1,
        "the backoff ended without a new attempt"
    );
    assert!(matches!(
        session.stop_destination(DestinationId::from_raw(9)),
        Err(RetryError::UnknownDestination(other)) if other.get() == 9
    ));
    statuses_until(&updates, 3, is_live);

    // The whole stop after them joins nothing twice.
    let started = Instant::now();
    let report = session.stop();
    assert!(started.elapsed() < Duration::from_secs(10));
    for id in [1, 2, 3] {
        assert_eq!(status_of(&report, id).status, LinkStatus::Stopped, "{id}");
    }
}

#[test]
fn a_failed_destination_stopped_reads_stopped_and_can_start_again() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Fail(PublishError::fatal(StreamFailure::Rejected))],
    );
    let service = service(&mock, config(), 0);
    let updates = service.subscribe();
    let mut session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    statuses_until(&updates, 1, is_failed);
    let id = DestinationId::from_raw(1);
    assert_eq!(
        session.stop_destination(id).unwrap().status,
        LinkStatus::Stopped
    );
    assert_eq!(
        statuses_until(&updates, 1, |status| *status == LinkStatus::Stopped),
        [LinkStatus::Stopped]
    );
    assert!(matches!(
        session.retry(id, rtmp(1).1, ACCEPT_ALL),
        Err(RetryError::NotFailed)
    ));

    // A refusal of the start leaves it failed with the new reason.
    session
        .start_destination(id, rtmp(1).1, &|_, _| Err(StreamFailure::UnsupportedCodec))
        .unwrap();
    assert_eq!(
        session.statuses()[0].status,
        LinkStatus::Failed {
            reason: StreamFailure::UnsupportedCodec
        }
    );
    session
        .start_destination(id, rtmp(1).1, ACCEPT_ALL)
        .unwrap();
    let mut feed = Feed::default();
    feed.until(&session, |session| frames_sent(session, 0) > 0);
    assert_eq!(mock.connects(1), 2, "rejected, then connected on the start");
    let report = session.stop();
    assert_eq!(status_of(&report, 1).status, LinkStatus::Stopped);
}

#[test]
fn a_destination_stopped_while_its_send_is_blocked_ends_after_the_drain_time() {
    let mock = Arc::new(Mock::default());
    mock.script(
        1,
        vec![Step::Connect(Script {
            block: true,
            ..Script::default()
        })],
    );
    let drain = Duration::from_millis(300);
    let service = service(
        &mock,
        StreamingConfig {
            stop_drain: drain,
            ..config()
        },
        0,
    );
    let mut session = service
        .start(vec![rtmp(1), rtmp(2)], layout(VideoCodec::H264))
        .unwrap();
    let mut feed = Feed::default();
    feed.until(&session, |session| {
        // Live comes before the first send, and a stop then waits for nothing.
        mock.held.load(Ordering::Acquire)
            && is_live(&session.statuses()[0].status)
            && frames_sent(session, 1) > 0
    });

    let started = Instant::now();
    let stopped = session
        .stop_destination(DestinationId::from_raw(1))
        .unwrap();
    let took = started.elapsed();
    assert_eq!(stopped.status, LinkStatus::Stopped);
    assert!(took >= drain, "it waited for the drain: {took:?}");
    assert!(took < Duration::from_secs(5), "then interrupted: {took:?}");
    let events = mock.events(1);
    assert!(
        !events.contains(&Event::Finished(1)),
        "an interrupted connection never unpublishes: {events:?}"
    );
    assert!(events.contains(&Event::Dropped(1)), "{events:?}");

    // The other destination never noticed.
    let before = frames_sent(&session, 1);
    feed.until(&session, |session| frames_sent(session, 1) >= before + 10);
    assert!(is_live(&session.statuses()[1].status));
    assert_eq!(mock.connects(2), 1);
    let report = session.stop();
    assert_eq!(status_of(&report, 2).status, LinkStatus::Stopped);
}
