//! One camera asked for in two formats, one of them on air (ADR-0314): the
//! format on air wins, the preview shows its picture, and a transition
//! changes the format. Over the fake catalog and capture of one device: no
//! real device is opened.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_media_core::FrameRate;

use super::tests::{wait_for, wait_until};
use super::*;
use crate::ports::video_devices::DevicePixelFormat;
use crate::services::video_devices::fakes::{feeds_of, mode, FakeCapture, FakeCatalog, CAMERA};

struct Rig {
    capture: Arc<FakeCapture>,
    /// What the previews subscribe to.
    staged: VideoDeviceFeeds,
    /// What the program and the Program view subscribe to.
    on_air: VideoDeviceFeeds,
}

impl Rig {
    fn new() -> Self {
        let catalog = FakeCatalog::with_camera();
        let capture = Arc::new(FakeCapture::default());
        // Longer than the tests wait: a session that is given the device
        // is woken, it does not find out at its next poll.
        let staged = feeds_of(&catalog, &capture).with_poll_interval(Duration::from_secs(60));
        let on_air = staged.on_air();
        Self {
            capture,
            staged,
            on_air,
        }
    }

    fn opened(&self) -> Vec<VideoDeviceMode> {
        self.capture.device().opened.clone()
    }
}

fn view(feeds: &VideoDeviceFeeds, choice: Option<ModeChoice>) -> DeviceFeed {
    feeds.subscribe(VideoDeviceId::new(CAMERA), choice)
}

fn choice(width: u32, height: u32) -> ModeChoice {
    ModeChoice {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
    }
}

fn large() -> VideoDeviceMode {
    mode(1920, 1080, DevicePixelFormat::Nv12)
}

fn small() -> VideoDeviceMode {
    mode(640, 480, DevicePixelFormat::Yuy2)
}

fn pictured(feed: &DeviceFeed) -> bool {
    feed.frame().is_some()
}

/// Shown in the format the view asked for.
fn as_asked(feed: &DeviceFeed) -> bool {
    pictured(feed) && feed.other_format().is_none()
}

/// Shown in the format of another view.
fn lent(width: u32, height: u32) -> impl Fn(&DeviceFeed) -> bool {
    move |feed| pictured(feed) && feed.other_format() == Some(choice(width, height))
}

/// Wait until `done` says so, and count the times one of the views had no
/// picture meanwhile. Only within the first two seconds: a picture is held
/// for three while the device is opened again, which a busy machine can
/// outlast.
fn dark_until(what: &str, mut done: impl FnMut() -> (bool, bool)) -> usize {
    let began = Instant::now();
    let mut dark = 0;
    loop {
        let (over, all_pictured) = done();
        if over {
            return dark;
        }
        if !all_pictured && began.elapsed() < Duration::from_secs(2) {
            dark += 1;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_program_takes_its_format_from_a_preview_that_came_first() {
    let rig = Rig::new();
    let mut preview = view(&rig.staged, None);
    wait_for(&mut preview, "the preview's picture", as_asked);

    let mut program = view(&rig.on_air, Some(choice(640, 480)));
    wait_for(&mut program, "the program's own format", as_asked);
    wait_for(&mut preview, "the program's picture", lent(640, 480));
    assert_eq!(preview.problem(), None);
    assert_eq!(rig.opened(), [large(), small()]);
    assert_eq!(rig.capture.device().most_held, 1, "never opened twice");

    // Off the air again: the preview gets the format it asked for.
    drop(program);
    wait_for(&mut preview, "its own format again", as_asked);
    assert_eq!(rig.opened(), [large(), small(), large()]);
    assert_eq!(rig.capture.device().most_held, 1);
}

#[test]
fn a_transition_brings_the_new_format_on_air_without_a_view_going_dark() {
    let rig = Rig::new();
    let mut program = view(&rig.on_air, None);
    wait_for(&mut program, "the program's picture", as_asked);
    let mut preview = view(&rig.staged, Some(choice(640, 480)));
    wait_for(&mut preview, "the program's picture", lent(1920, 1080));
    assert_eq!(rig.opened(), [large()], "the preview changes nothing");

    // The scenes swap: each view opens what it shows now, then closes
    // what it showed.
    let mut next_program = view(&rig.on_air, Some(choice(640, 480)));
    let mut next_preview = view(&rig.staged, None);
    drop((program, preview));
    let dark = dark_until("both views in the new format", || {
        next_program.poll();
        next_preview.poll();
        (
            as_asked(&next_program) && lent(640, 480)(&next_preview),
            pictured(&next_program) && next_preview.problem().is_none(),
        )
    });
    assert_eq!(dark, 0);
    assert_eq!(rig.opened(), [large(), small()]);
    assert_eq!(rig.capture.device().most_held, 1);
}

#[test]
fn a_picture_stays_on_air_while_the_device_changes_hands() {
    let rig = Rig::new();
    let mut preview = view(&rig.staged, None);
    wait_for(&mut preview, "the preview's picture", as_asked);
    let mut program = view(&rig.on_air, Some(choice(640, 480)));
    wait_for(&mut program, "a first picture", pictured);
    let dark = dark_until("the program's own format", || {
        program.poll();
        preview.poll();
        (
            as_asked(&program) && lent(640, 480)(&preview),
            pictured(&program) && pictured(&preview),
        )
    });
    assert_eq!(dark, 0);
}

#[test]
fn two_views_on_air_leave_the_device_to_the_one_that_runs() {
    let rig = Rig::new();
    let mut program = view(&rig.on_air, None);
    wait_for(&mut program, "the program's picture", as_asked);
    let mut camera = view(&rig.on_air, Some(choice(640, 480)));
    wait_for(&mut camera, "the program's picture", lent(1920, 1080));
    let from = rig.capture.device().reads;
    wait_until("fifty more pictures", || {
        rig.capture.device().reads.wrapping_sub(from) >= 50
    });
    assert_eq!(rig.opened(), [large()]);

    // The first goes off the air but stays in a preview: the other one is
    // the only one on air, and gets its format.
    let mut preview = view(&rig.staged, None);
    drop(program);
    wait_for(&mut camera, "its own format", as_asked);
    wait_for(&mut preview, "the picture on air", lent(640, 480));
    assert_eq!(rig.opened(), [large(), small()]);
}

#[test]
fn the_same_format_asked_in_two_ways_is_not_opened_again_for_the_program() {
    let rig = Rig::new();
    let mut preview = view(&rig.staged, None);
    wait_for(&mut preview, "the preview's picture", as_asked);
    let mut program = view(&rig.on_air, Some(choice(1920, 1080)));
    wait_for(&mut program, "the same picture", as_asked);
    let from = rig.capture.device().reads;
    wait_until("fifty more pictures", || {
        rig.capture.device().reads.wrapping_sub(from) >= 50
    });
    assert_eq!(rig.opened(), [large()]);
}

#[test]
fn a_view_that_shares_its_session_with_the_program_loses_nothing() {
    let rig = Rig::new();
    let mut preview = view(&rig.staged, None);
    wait_for(&mut preview, "the preview's picture", as_asked);
    // Go Live on the scene the preview shows: one session, now on air.
    let program = view(&rig.on_air, None);
    let mut other = view(&rig.staged, Some(choice(640, 480)));
    wait_for(&mut other, "the picture on air", lent(1920, 1080));
    drop(program);
    drop(other);
    assert_eq!(rig.opened(), [large()]);
}

#[test]
fn a_format_on_air_the_device_refuses_does_not_take_it_again_and_again() {
    let catalog = FakeCatalog::with_camera();
    let capture = Arc::new(FakeCapture::default());
    let staged = feeds_of(&catalog, &capture);
    let on_air = staged.on_air();
    capture.device().refuse_mode = Some(small());
    let mut preview = view(&staged, None);
    wait_for(&mut preview, "the preview's picture", as_asked);
    let mut program = view(&on_air, Some(choice(640, 480)));
    let opens = |wanted: VideoDeviceMode| {
        let device = capture.device();
        device.opened.iter().filter(|mode| **mode == wanted).count()
    };
    // Five refused tries, then the device goes back to the preview's
    // format, which the program shows.
    wait_until("the preview's format again", || opens(large()) == 2);
    wait_for(&mut program, "the preview's picture", lent(1920, 1080));
    let from = capture.device().reads;
    wait_until("a hundred more pictures", || {
        capture.device().reads.wrapping_sub(from) >= 100
    });
    assert_eq!((opens(small()), opens(large())), (5, 2));
    program.poll();
    assert!(lent(1920, 1080)(&program), "the program keeps a picture");

    // Asked again by one more view on air, it tries: the device takes the
    // format now.
    capture.device().refuse_mode = None;
    let again = view(&on_air, Some(choice(640, 480)));
    wait_for(&mut program, "the program's own format", as_asked);
    wait_for(&mut preview, "the picture on air", lent(640, 480));
    assert_eq!((opens(small()), opens(large())), (6, 2));
    drop(again);
}
