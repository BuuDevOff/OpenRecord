//! Video device sessions over a fake catalog and a fake capture port
//! that deliver synthetic frames. No real device is opened.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_media_core::FrameRate;

use super::*;
use crate::ports::video_devices::DevicePixelFormat;
use crate::services::video_devices::fakes::{feeds_of, mode, FakeCapture, FakeCatalog, CAMERA};

/// Wait until `done`, polling `feed`; generous for a loaded machine.
pub(super) fn wait_for(feed: &mut DeviceFeed, what: &str, done: impl Fn(&DeviceFeed) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        feed.poll();
        if done(feed) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub(super) fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn subscribe(feeds: &VideoDeviceFeeds) -> DeviceFeed {
    feeds.subscribe(VideoDeviceId::new(CAMERA), None)
}

#[test]
fn nothing_is_listed_or_opened_before_a_subscription() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(feeds.open_sessions(), 0);
    assert_eq!(catalog.calls.load(Ordering::SeqCst), 0);
    assert_eq!(capture.device().opened.len(), 0);
}

#[test]
fn a_subscription_opens_the_negotiated_mode_and_hands_its_frames() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    assert_eq!(feed.problem(), None);
    // Automatic: near 1920×1080 at 30 fps, NV12 before Motion JPEG.
    assert_eq!(
        capture.device().opened,
        vec![mode(1920, 1080, DevicePixelFormat::Nv12)]
    );
    assert_eq!(feeds.open_sessions(), 1);
    assert_eq!(feed.frame().unwrap().size(), (4, 2));
}

#[test]
fn a_chosen_mode_is_opened_as_chosen() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let choice = ModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    let mut feed = feeds.subscribe(VideoDeviceId::new(CAMERA), Some(choice));
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    assert_eq!(
        capture.device().opened,
        vec![mode(640, 480, DevicePixelFormat::Yuy2)]
    );
}

#[test]
fn every_view_of_a_device_shares_one_session() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut preview = subscribe(&feeds);
    let mut program = subscribe(&feeds);
    wait_for(&mut preview, "a frame", |feed| feed.frame().is_some());
    wait_for(&mut program, "a frame", |feed| feed.frame().is_some());
    assert_eq!(capture.device().opened.len(), 1);
    assert_eq!(capture.device().most_held, 1);
    assert_eq!(feeds.open_sessions(), 1);
}

#[test]
fn the_device_is_closed_when_the_last_view_goes() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut preview = subscribe(&feeds);
    let program = subscribe(&feeds);
    wait_for(&mut preview, "a frame", |feed| feed.frame().is_some());
    drop(preview);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(capture.device().held, 1, "one view still shows it");
    drop(program);
    wait_until("the device closed", || capture.device().held == 0);
    assert_eq!(feeds.open_sessions(), 0);
}

#[test]
fn a_new_session_waits_for_the_previous_one_to_let_the_device_go() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    for _ in 0..5 {
        // Reconnect: the input closes and opens again at once.
        let mut feed = subscribe(&feeds);
        wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
        drop(feed);
    }
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    let device = capture.device();
    assert_eq!(device.most_held, 1);
    assert_eq!(device.opened.len(), 6, "no open was refused as busy");
}

#[test]
fn a_new_format_waits_for_the_session_of_the_old_one_to_let_the_device_go() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    // The old session is in a read when its last view goes.
    capture.device().read_time = Duration::from_millis(200);
    let reads = capture.device().reads;
    wait_until("a slow read", || capture.device().reads != reads);
    drop(feed);
    let choice = ModeChoice {
        width: 640,
        height: 480,
        frame_rate: FrameRate::FPS_30,
    };
    let mut feed = feeds.subscribe(VideoDeviceId::new(CAMERA), Some(choice));
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    assert_eq!(
        capture.device().opened,
        vec![
            mode(1920, 1080, DevicePixelFormat::Nv12),
            mode(640, 480, DevicePixelFormat::Yuy2),
        ],
        "no open was refused as busy"
    );
}

#[test]
fn an_unplugged_device_is_waited_for_and_opened_again_in_its_mode() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    catalog.unplug();
    capture.device().fail = Some(VideoDeviceError::NotFound);
    wait_for(&mut feed, "the device missed", |feed| {
        feed.problem() == Some(DeviceProblem::NotConnected)
    });
    assert!(feed.frame().is_none(), "no stale frame is kept");
    assert_eq!(
        DeviceProblem::NotConnected.reason(),
        "The camera or capture card is not connected."
    );
    catalog.plug();
    wait_for(&mut feed, "frames again", |feed| feed.frame().is_some());
    assert_eq!(feed.problem(), None);
    let opened = capture.device().opened.clone();
    assert_eq!(opened.len(), 2);
    assert_eq!(opened[0], opened[1], "the last mode is opened again");
}

#[test]
fn a_device_held_by_another_application_is_said_in_words_and_left_after_some_tries() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    capture.device().refuse = Some(VideoDeviceError::Busy);
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "the busy device", |feed| {
        feed.problem() == Some(DeviceProblem::Busy)
    });
    assert_eq!(
        DeviceProblem::Busy.reason(),
        "Another application is using the camera or capture card."
    );
    // Five tries, then the session stops trying.
    wait_until("five tries", || capture.device().opened.len() == 5);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(capture.device().opened.len(), 5);
    feed.poll();
    assert_eq!(feed.problem(), Some(DeviceProblem::Busy));
    // The other application lets go; Reconnect opens a view again.
    capture.device().refuse = None;
    let mut again = subscribe(&feeds);
    wait_for(&mut again, "a frame", |feed| feed.frame().is_some());
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
}

#[test]
fn a_refusal_by_the_privacy_settings_is_not_retried() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    capture.device().refuse = Some(VideoDeviceError::AccessDenied);
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "the refusal", |feed| {
        feed.problem() == Some(DeviceProblem::AccessDenied)
    });
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(capture.device().opened.len(), 1);
}

#[test]
fn a_device_plugged_in_later_is_opened_when_it_comes() {
    let catalog = FakeCatalog::with_camera();
    catalog.unplug();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "the missing device", |feed| {
        feed.problem() == Some(DeviceProblem::NotConnected)
    });
    assert_eq!(capture.device().opened.len(), 0);
    catalog.plug();
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
}

#[test]
fn a_device_without_a_usable_format_says_so_and_stops_reading_modes() {
    let catalog = FakeCatalog::with_camera();
    *catalog.modes.lock().unwrap() = Ok(vec![mode(1920, 1080, DevicePixelFormat::H264)]);
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "the refusal", |feed| {
        feed.problem() == Some(DeviceProblem::NoCompatibleMode)
    });
    let polls = catalog.calls.load(Ordering::SeqCst);
    // Polls go on (they list attributes only and notice a replug); the
    // device is not activated again to read its modes. The second poll
    // from here began after the first ended.
    wait_until("two more polls", || {
        catalog.calls.load(Ordering::SeqCst) >= polls + 2
    });
    assert_eq!(catalog.mode_reads.load(Ordering::SeqCst), 1);
    assert_eq!(capture.device().opened.len(), 0);
}

#[test]
fn a_stream_that_fails_before_its_first_frame_counts_as_a_failed_open() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture);
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    capture.device().fail = Some(VideoDeviceError::Backend {
        backend: "fake",
        message: "stream ended".to_owned(),
    });
    // The stable session is lost, then opened again on the next poll.
    wait_until("a second open", || capture.device().opened.len() == 2);
    wait_for(&mut feed, "frames again", |feed| feed.frame().is_some());
}

#[test]
fn a_device_that_sends_nothing_is_opened_again_until_it_does() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let feeds = feeds_of(&catalog, &capture).with_silence_limit(Duration::from_millis(20));
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
    // The driver stalls: reads neither fail nor bring a picture.
    capture.device().silent = true;
    wait_for(&mut feed, "the stop said", |feed| {
        feed.problem() == Some(DeviceProblem::Stopped)
    });
    assert!(feed.frame().is_none(), "no stale frame is kept");
    // More opens than a device that refuses them gets, still said.
    wait_until("eight more opens", || capture.device().opened.len() >= 9);
    feed.poll();
    assert_eq!(feed.problem(), Some(DeviceProblem::Stopped));
    assert_eq!(capture.device().most_held, 1, "closed before each open");
    capture.device().silent = false;
    wait_for(&mut feed, "frames again", |feed| feed.frame().is_some());
    assert_eq!(feed.problem(), None);
}

#[test]
fn every_problem_has_its_own_sentence() {
    let mut reasons: Vec<&str> = DeviceProblem::ALL.iter().map(|p| p.reason()).collect();
    for problem in DeviceProblem::ALL {
        assert_eq!(DeviceProblem::of_reason(problem.reason()), Some(problem));
    }
    reasons.sort_unstable();
    reasons.dedup();
    assert_eq!(reasons.len(), DeviceProblem::ALL.len());
    assert_eq!(DeviceProblem::of_reason("Choose a display."), None);
}

/// A camera the program before still held as this one started: once the
/// tries are used up, the view does not wait for a Reconnect.
#[test]
fn a_device_that_would_not_open_is_tried_again_later() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    capture.device().refuse = Some(VideoDeviceError::Busy);
    let feeds = feeds_of(&catalog, &capture).with_second_wind(Duration::from_millis(50));
    let mut feed = subscribe(&feeds);
    wait_for(&mut feed, "the refusal", |feed| {
        feed.problem() == Some(DeviceProblem::Busy)
    });
    // Long enough for every try, and for several later ones.
    std::thread::sleep(Duration::from_millis(300));
    capture.device().refuse = None;
    wait_for(&mut feed, "a frame", |feed| feed.frame().is_some());
}
