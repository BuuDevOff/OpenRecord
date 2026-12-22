//! What a view shows while its device goes from one session to another
//! (ADR-0296), over sessions the test publishes for itself: no thread, no
//! device.

use openrecord_media_core::FrameRate;

use super::*;
use crate::ports::video_devices::DevicePixelFormat;
use crate::services::video_devices::fakes::{frame, mode};

fn session() -> (Arc<Session>, crossbeam_channel::Receiver<()>) {
    let (stop, stopped) = crossbeam_channel::bounded(0);
    let session = Session {
        published: Arc::default(),
        retry: Arc::default(),
        on_air: OnAir::default(),
        wake: crossbeam_channel::bounded(1).0,
        _stop: stop,
    };
    (Arc::new(session), stopped)
}

fn publish(published: &Mutex<Published>, change: impl FnOnce(&mut Published)) {
    let mut published = lock(published);
    published.sequence += 1;
    change(&mut published);
}

/// A session with the camera open at 1920×1080, showing a picture.
fn lender() -> Arc<Mutex<Published>> {
    let modes = [
        mode(640, 480, DevicePixelFormat::Yuy2),
        mode(1920, 1080, DevicePixelFormat::Nv12),
    ];
    Arc::new(Mutex::new(Published {
        sequence: 1,
        frame: Some(frame(1)),
        format: Some(Arc::new(RunningFormat {
            mode: modes[1],
            modes: Arc::from(modes),
        })),
        ..Published::default()
    }))
}

fn choice(width: u32, height: u32) -> ModeChoice {
    ModeChoice {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
    }
}

#[test]
fn the_last_picture_stays_until_the_device_opens_in_the_other_format() {
    let (session, _stopped) = session();
    let own = Arc::clone(&session.published);
    let mut feed = DeviceFeed::new(session, Some(choice(640, 480)));
    let lender = lender();
    publish(&own, |own| own.lender = Some(Arc::clone(&lender)));
    assert!(feed.poll());
    assert!(feed.frame().is_some());
    assert_eq!(feed.other_format(), Some(choice(1920, 1080)));

    // The other session ended: this one opens the device now.
    publish(&own, |own| {
        own.lender = None;
        own.handover = true;
    });
    feed.poll();
    assert!(feed.frame().is_some(), "the picture does not go away");
    publish(&own, |own| {
        own.frame = Some(frame(9));
        own.handover = false;
    });
    assert!(feed.poll());
    assert_eq!(feed.other_format(), None, "it runs as asked now");

    // A session that says why it has no picture is believed at once.
    publish(&own, |own| {
        own.frame = None;
        own.problem = Some(DeviceProblem::NotConnected);
    });
    assert!(feed.poll());
    assert!(feed.frame().is_none());
}

#[test]
fn a_picture_kept_during_a_handover_is_dropped_in_the_end() {
    let (session, _stopped) = session();
    let own = Arc::clone(&session.published);
    let mut feed = DeviceFeed::new(session, None);
    publish(&own, |own| own.frame = Some(frame(1)));
    feed.poll();
    publish(&own, |own| {
        own.frame = None;
        own.handover = true;
    });
    feed.poll();
    feed.held_since = Instant::now().checked_sub(HANDOVER_HOLD);
    assert!(feed.poll(), "said as a change");
    assert!(feed.frame().is_none());
}

#[test]
fn the_format_a_source_would_run_in_anyway_is_not_another_one() {
    let lender = lender();
    let running = lock(&lender).format.clone().unwrap();
    assert_eq!(running.other_than(Some(choice(1920, 1080))), None);
    // Automatic picks that mode, and so does a size the device lacks.
    assert_eq!(running.other_than(None), None);
    assert_eq!(running.other_than(Some(choice(3840, 2160))), None);
    assert_eq!(
        running.other_than(Some(choice(640, 480))),
        Some(choice(1920, 1080))
    );
}
