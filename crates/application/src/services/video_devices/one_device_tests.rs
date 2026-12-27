//! One camera or capture card asked for in two formats (ADR-0296), over
//! the fake catalog and capture of one device that a second open would
//! find busy. No real device is opened.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use openrecord_media_core::FrameRate;

use super::tests::{wait_for, wait_until};
use super::*;
use crate::ports::video_devices::DevicePixelFormat;
use crate::services::video_devices::fakes::{feeds_of, mode, FakeCapture, FakeCatalog, CAMERA};

struct Rig {
    catalog: Arc<FakeCatalog>,
    capture: Arc<FakeCapture>,
    feeds: VideoDeviceFeeds,
}

impl Rig {
    fn new() -> Self {
        let catalog = FakeCatalog::with_camera();
        let capture = Arc::new(FakeCapture::default());
        let feeds = feeds_of(&catalog, &capture);
        Self {
            catalog,
            capture,
            feeds,
        }
    }

    fn view(&self, choice: Option<ModeChoice>) -> DeviceFeed {
        self.feeds.subscribe(VideoDeviceId::new(CAMERA), choice)
    }

    /// The modes the device was asked to open in, in order.
    fn opened(&self) -> Vec<VideoDeviceMode> {
        self.capture.device().opened.clone()
    }
}

fn choice(width: u32, height: u32) -> ModeChoice {
    ModeChoice {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
    }
}

/// What Automatic opens the fake camera in.
const LARGE: fn() -> VideoDeviceMode = || mode(1920, 1080, DevicePixelFormat::Nv12);
const SMALL: fn() -> VideoDeviceMode = || mode(640, 480, DevicePixelFormat::Yuy2);

fn pictured(feed: &DeviceFeed) -> bool {
    feed.frame().is_some()
}

#[test]
fn a_view_in_another_format_shows_the_running_picture_and_says_its_format() {
    let rig = Rig::new();
    let mut program = rig.view(None);
    wait_for(&mut program, "a frame", pictured);
    let mut preview = rig.view(Some(choice(640, 480)));
    wait_for(&mut preview, "the program's picture", pictured);
    assert_eq!(preview.other_format(), Some(choice(1920, 1080)));
    assert_eq!(preview.problem(), None);

    // The program is never touched: the device is opened once, and goes
    // on sending through many polls of the session that waits.
    let from = rig.capture.device().reads;
    wait_until("fifty more frames", || {
        rig.capture.device().reads.wrapping_sub(from) >= 50
    });
    program.poll();
    assert!(pictured(&program));
    assert_eq!(program.other_format(), None, "it runs as it asked");
    assert_eq!(rig.opened(), [LARGE()]);
    assert_eq!(rig.catalog.mode_reads.load(Ordering::SeqCst), 1);
}

#[test]
fn the_view_that_waits_opens_its_own_format_once_the_other_goes() {
    let rig = Rig::new();
    let mut first = rig.view(None);
    wait_for(&mut first, "a frame", pictured);
    let mut second = rig.view(Some(choice(640, 480)));
    wait_for(&mut second, "the first one's picture", pictured);
    drop(first);
    wait_for(&mut second, "its own format", |feed| {
        pictured(feed) && feed.other_format().is_none()
    });
    assert_eq!(rig.opened(), [LARGE(), SMALL()]);
    assert_eq!(rig.capture.device().most_held, 1);
    drop(second);
    wait_until("the device closed", || rig.capture.device().held == 0);
}

#[test]
fn a_program_that_reconnects_keeps_its_device_from_a_preview_that_waits() {
    let rig = Rig::new();
    let mut program = rig.view(None);
    wait_for(&mut program, "a frame", pictured);
    let mut preview = rig.view(Some(choice(640, 480)));
    wait_for(&mut preview, "the program's picture", pictured);
    // Its session is in a read when Reconnect closes and opens the source.
    rig.capture.device().read_time = Duration::from_millis(100);
    let reads = rig.capture.device().reads;
    wait_until("a slow read", || rig.capture.device().reads != reads);
    drop(program);
    let mut program = rig.view(None);
    rig.capture.device().read_time = Duration::ZERO;
    wait_until("the second open", || rig.opened().len() == 2);
    wait_for(&mut program, "a frame", pictured);
    assert_eq!(rig.opened(), [LARGE(), LARGE()], "never the preview's");
    assert_eq!(program.other_format(), None);
    wait_for(&mut preview, "the program's picture again", |feed| {
        pictured(feed) && feed.other_format() == Some(choice(1920, 1080))
    });
}

#[test]
fn an_unplugged_device_goes_back_to_the_view_that_had_it() {
    let rig = Rig::new();
    let mut program = rig.view(None);
    wait_for(&mut program, "a frame", pictured);
    let mut preview = rig.view(Some(choice(640, 480)));
    wait_for(&mut preview, "the program's picture", pictured);
    rig.catalog.unplug();
    rig.capture.device().fail = Some(VideoDeviceError::NotFound);
    for feed in [&mut program, &mut preview] {
        wait_for(feed, "the unplug", |feed| {
            feed.problem() == Some(DeviceProblem::NotConnected)
        });
        assert!(feed.frame().is_none(), "no stale frame is kept");
    }
    rig.catalog.plug();
    wait_for(&mut program, "the replug", pictured);
    wait_for(&mut preview, "the replug", pictured);
    assert_eq!(rig.opened(), [LARGE(), LARGE()]);
    assert_eq!(preview.other_format(), Some(choice(1920, 1080)));
}

#[test]
fn a_view_that_stopped_trying_leaves_the_device_to_the_other_and_shows_it() {
    let rig = Rig::new();
    rig.capture.device().refuse = Some(VideoDeviceError::Busy);
    let mut program = rig.view(None);
    wait_for(&mut program, "the busy device", |feed| {
        feed.problem() == Some(DeviceProblem::Busy)
    });
    wait_until("five tries", || rig.opened().len() == 5);
    // Another application held it; it lets go, and a view in another
    // format opens it.
    rig.capture.device().refuse = None;
    let mut preview = rig.view(Some(choice(640, 480)));
    wait_for(&mut preview, "its picture", pictured);
    assert_eq!(rig.opened().last(), Some(&SMALL()));
    assert_eq!(preview.other_format(), None);
    wait_for(&mut program, "that picture", pictured);
    assert_eq!(program.problem(), None);
    assert_eq!(program.other_format(), Some(choice(640, 480)));
    assert_eq!(rig.opened().len(), 6, "the device is not opened beside it");
}

#[test]
fn a_device_held_by_another_application_is_still_said_so_to_both() {
    let rig = Rig::new();
    rig.capture.device().refuse = Some(VideoDeviceError::Busy);
    let mut program = rig.view(None);
    let mut preview = rig.view(Some(choice(640, 480)));
    for feed in [&mut program, &mut preview] {
        wait_for(feed, "the busy device", |feed| {
            feed.problem() == Some(DeviceProblem::Busy)
        });
        assert_eq!(feed.other_format(), None);
    }
}

#[test]
fn the_same_format_asked_in_two_ways_is_one_open_and_nothing_to_say() {
    let rig = Rig::new();
    let mut automatic = rig.view(None);
    wait_for(&mut automatic, "a frame", pictured);
    let mut chosen = rig.view(Some(choice(1920, 1080)));
    wait_for(&mut chosen, "the same picture", pictured);
    assert_eq!(chosen.other_format(), None);
    assert_eq!(rig.opened(), [LARGE()]);
}

#[test]
fn the_modes_of_a_device_that_runs_are_told_without_opening_it_again() {
    let rig = Rig::new();
    let id = VideoDeviceId::new(CAMERA);
    let listed = rig.feeds.modes(&id).unwrap();
    assert_eq!(rig.catalog.mode_reads.load(Ordering::SeqCst), 1);
    let mut feed = rig.view(None);
    wait_for(&mut feed, "a frame", pictured);
    // The device would answer that it is busy.
    *rig.catalog.modes.lock().unwrap() = Err(VideoDeviceError::Busy);
    let reads = rig.catalog.mode_reads.load(Ordering::SeqCst);
    assert_eq!(rig.feeds.modes(&id), Ok(listed.clone()));
    assert_eq!(rig.feeds.known_modes(&id), Some(listed));
    assert_eq!(rig.catalog.mode_reads.load(Ordering::SeqCst), reads);
    drop(feed);
    wait_until("the device let go", || {
        rig.feeds.modes(&id) == Err(VideoDeviceError::Busy)
    });
}

#[test]
fn a_view_told_to_try_again_while_another_has_the_device_tries_once_it_is_free() {
    let rig = Rig::new();
    rig.capture.device().refuse = Some(VideoDeviceError::Busy);
    let mut stopped = rig.view(None);
    wait_until("five tries", || rig.opened().len() == 5);
    wait_for(&mut stopped, "the busy device", |feed| {
        feed.problem() == Some(DeviceProblem::Busy)
    });
    rig.capture.device().refuse = None;
    let mut other = rig.view(Some(choice(640, 480)));
    wait_for(&mut other, "its picture", pictured);
    wait_for(&mut stopped, "that picture", pictured);

    // A second view of the first format, as a recording that starts, asks
    // its session to try again: it cannot while the other has the device.
    let second = rig.view(None);
    let calls = rig.catalog.calls.load(Ordering::SeqCst);
    let reads = rig.capture.device().reads;
    wait_until("the request seen", || {
        rig.capture.device().reads.wrapping_sub(reads) >= 20
    });
    assert_eq!(rig.catalog.calls.load(Ordering::SeqCst), calls);
    drop(other);
    wait_for(&mut stopped, "its own format", |feed| {
        pictured(feed) && feed.other_format().is_none()
    });
    assert_eq!(rig.opened().last(), Some(&LARGE()));
    drop(second);
}

#[test]
fn the_modes_told_are_those_of_the_device_as_it_came_back() {
    let rig = Rig::new();
    let id = VideoDeviceId::new(CAMERA);
    let mut feed = rig.view(None);
    wait_for(&mut feed, "a frame", pictured);
    rig.catalog.unplug();
    rig.capture.device().fail = Some(VideoDeviceError::NotFound);
    wait_for(&mut feed, "the unplug", |feed| {
        feed.problem() == Some(DeviceProblem::NotConnected)
    });
    // On a slower port it offers only its small mode.
    *rig.catalog.modes.lock().unwrap() = Ok(vec![SMALL()]);
    rig.catalog.plug();
    wait_for(&mut feed, "the replug", pictured);
    assert_eq!(rig.opened(), [LARGE(), SMALL()]);
    assert_eq!(rig.feeds.modes(&id), Ok(vec![SMALL()]));
    assert_eq!(rig.feeds.known_modes(&id), Some(vec![SMALL()]));
    // The mode every choice runs in now: nothing to say.
    let mut chosen = rig.view(Some(choice(1920, 1080)));
    wait_for(&mut chosen, "the same picture", pictured);
    assert_eq!(chosen.other_format(), None);
}
