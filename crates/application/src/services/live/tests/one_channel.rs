//! One channel stopped and started again while the stream runs (ADR-0234),
//! over the fake pipeline and transport: nothing opens a socket.

use super::*;

fn custom(rig: &Rig, name: &str) -> DestinationId {
    rig.destinations
        .add(
            &draft("custom", Some(&format!("rtmp://127.0.0.1/{name}"))),
            Some(Secret::new(format!("key-{name}"))),
        )
        .unwrap()
}

#[test]
fn one_channel_stops_and_starts_again_while_the_other_stays_live() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let kept = custom(&rig, "kept");
    let toggled = custom(&rig, "toggled");
    assert_eq!(rig.live.start(), Ok(2));
    wait_until("both channels to go live", || {
        [kept, toggled]
            .iter()
            .all(|id| matches!(status_of(&rig, *id), LinkStatus::Live { .. }))
    });
    feed_in_steps(&rig, 10, &[kept, toggled], 0);

    assert_eq!(rig.live.stop_destination(toggled), Ok(()));
    assert_eq!(status_of(&rig, toggled), LinkStatus::Stopped);
    let received_at_stop = rig.transport.received(toggled.get()).len();
    assert_eq!(received_at_stop, 10, "what was queued was sent");
    feed_in_steps(&rig, 20, &[kept], 10);
    assert_eq!(
        rig.transport.received(toggled.get()).len(),
        received_at_stop,
        "nothing after the stop"
    );
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
    assert_eq!(rig.transport.connects(toggled.get()), 1);
    // A stopped channel has not failed, and a live one is already on.
    assert_eq!(rig.live.retry(toggled), Err(LiveError::NotFailed));
    assert_eq!(
        rig.live.start_destination(kept),
        Err(LiveError::Failed(ALREADY_ON.into()))
    );

    // Started again: a new connection, from a keyframe asked for at once.
    assert_eq!(rig.live.start_destination(toggled), Ok(()));
    wait_until("the started channel to go live", || {
        matches!(status_of(&rig, toggled), LinkStatus::Live { .. })
    });
    // The first frame after it went live finds it waiting for a keyframe,
    // which the fan-out then asks of the encoder.
    assert_eq!(rig.launcher.capture.feed(1), 1);
    wait_until("31 frames on the kept channel", || {
        rig.transport.received(kept.get()).len() == 31
    });
    feed_in_steps(&rig, 14, &[kept], 31);
    wait_until("the started channel to receive frames", || {
        rig.transport.received(toggled.get()).len() > received_at_stop
    });
    let after = rig.transport.received(toggled.get());
    assert!(
        after[received_at_stop].1,
        "the started channel resumes at a keyframe: {after:?}"
    );
    assert_eq!(rig.transport.connects(toggled.get()), 2);
    assert_eq!(rig.transport.connects(kept.get()), 1, "never reconnected");

    // With every channel stopped, the stream stays live until Go Live is
    // pressed again.
    assert_eq!(rig.live.stop_destination(kept), Ok(()));
    assert_eq!(rig.live.stop_destination(toggled), Ok(()));
    assert_eq!(rig.live.status(), LiveStatus::Live { destinations: 2 });
    assert_eq!(rig.live.stop(), Ok(()));
    assert_eq!(rig.live.status(), LiveStatus::Ready { problem: None });
    assert!(rig
        .streaming
        .statuses()
        .iter()
        .all(|status| status.status == LinkStatus::Stopped));
    assert_eq!(rig.live.stop_destination(kept), Err(LiveError::NotLive));
    assert_eq!(rig.live.start_destination(kept), Err(LiveError::NotLive));
}

#[test]
fn a_channel_the_stream_was_not_started_for_joins_at_the_next_go_live() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let on = custom(&rig, "on");
    let off = custom(&rig, "off");
    rig.destinations.set_enabled(off, false).unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    wait_until("the channel on to go live", || {
        matches!(status_of(&rig, on), LinkStatus::Live { .. })
    });
    let refused = Err(LiveError::Failed(NOT_IN_STREAM.into()));
    assert_eq!(rig.live.stop_destination(off), refused);
    assert_eq!(rig.live.start_destination(off), refused);
    assert_eq!(rig.transport.connects(off.get()), 0);
    assert_eq!(rig.live.stop(), Ok(()));
}

#[test]
fn a_failed_channel_starts_again_with_its_key_read_again() {
    let rig = rig(FakeLauncher::new(VideoCodec::H264));
    let keyless = rig.destinations.add(&draft("twitch", None), None).unwrap();
    assert_eq!(rig.live.start(), Ok(1));
    assert_eq!(
        status_of(&rig, keyless),
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    // Still no key: the start reads it again and the channel fails again.
    assert_eq!(rig.live.start_destination(keyless), Ok(()));
    assert_eq!(
        status_of(&rig, keyless),
        LinkStatus::Failed {
            reason: StreamFailure::NotConfigured
        }
    );
    // Turned off, then on with its key set: it connects.
    assert_eq!(rig.live.stop_destination(keyless), Ok(()));
    assert_eq!(status_of(&rig, keyless), LinkStatus::Stopped);
    rig.destinations
        .edit(
            keyless,
            &draft("twitch", None),
            StreamKeyChange::Replace(Secret::new("key-two")),
        )
        .unwrap();
    assert_eq!(rig.live.start_destination(keyless), Ok(()));
    wait_until("the channel to go live", || {
        matches!(status_of(&rig, keyless), LinkStatus::Live { .. })
    });
    assert_eq!(rig.transport.connects(keyless.get()), 1);
    assert_eq!(rig.live.stop(), Ok(()));
}
