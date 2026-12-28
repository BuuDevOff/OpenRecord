//! Live capture through a real portal and a real PipeWire.
//!
//! Needs a Wayland desktop whose portal answers without a dialog. That is
//! sway without a screen, with `xdg-desktop-portal-wlr` told to take the
//! output `HEADLESS-1`:
//!
//! ```text
//! cargo test -p openrecord-capture --test portal_live -- --ignored --test-threads=1
//! ```
//!
//! The background is painted by `swaybg`, the changes are made with
//! `swaymsg`.

#![cfg(target_os = "linux")]

use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureEvent, CaptureRegion, CaptureSourceId, PermissionKind, PermissionState,
    RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort,
    VideoSourceKind,
};
use openrecord_capture::linux::portal::{MemoryTokens, PortalTokens};
use openrecord_capture::linux::{display_capture_port_with, LinuxCapturePort};
use openrecord_media_core::{FrameRate, SystemMediaClock, VideoFrame};

const RED: [u8; 4] = [0, 0, 255, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];

fn port(tokens: &Arc<MemoryTokens>) -> LinuxCapturePort {
    let tokens: Arc<dyn PortalTokens> = Arc::clone(tokens) as _;
    let port = display_capture_port_with(Arc::new(SystemMediaClock::new()), tokens).unwrap();
    assert!(matches!(port, LinuxCapturePort::Portal(_)));
    port
}

fn sway(command: &str) {
    let done = Command::new("swaymsg").arg(command).status().unwrap();
    assert!(done.success(), "{command}");
}

/// A desktop of one colour, until dropped.
struct Background(Child);

impl Background {
    fn paint(colour: &str) -> Self {
        let child = Command::new("swaybg").args(["-c", colour]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        Self(child)
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn first_display(
    port: &LinuxCapturePort,
) -> openrecord_application::ports::capture::VideoCaptureSourceDescriptor {
    block_on(port.enumerate())
        .unwrap()
        .into_iter()
        .find(|source| source.kind == VideoSourceKind::Display)
        .unwrap()
}

/// The first picture of `size` whose middle is `colour`, within five
/// seconds.
fn wait_for(opened: &VideoCaptureOpenResult, size: (u32, u32), colour: [u8; 4]) {
    let end = Instant::now() + Duration::from_secs(5);
    let mut seen = None;
    while let Ok(captured) = opened.frames.recv_deadline(end) {
        let VideoFrame::Cpu {
            width,
            height,
            data,
            ..
        } = &captured.frame
        else {
            panic!("not a CPU frame");
        };
        let pixels = data.as_chunks::<4>().0;
        assert_eq!(pixels.len(), *width as usize * *height as usize);
        let middle = pixels[(*height / 2 * *width + *width / 2) as usize];
        if ((*width, *height), middle) == (size, colour) {
            return;
        }
        seen = Some(((*width, *height), middle));
    }
    panic!("no picture of {size:?} in {colour:?}, last {seen:?}");
}

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn a_screen_is_captured_and_followed_through_the_portal_live() {
    sway("output HEADLESS-1 resolution 1280x720");
    let red = Background::paint("#ff0000");
    let tokens = Arc::new(MemoryTokens::default());
    let port = port(&tokens);
    let state = || block_on(port.permission_state(PermissionKind::ScreenCapture)).unwrap();
    assert_eq!(state(), PermissionState::NotDetermined);
    let source = first_display(&port);
    assert_eq!(source.id, CaptureSourceId::new("linux.portal.display:1"));
    let config = VideoCaptureConfig::default();
    let mut opened = block_on(port.open(&source, config.clone())).unwrap();
    println!(
        "the portal gave a token: {}",
        tokens.all().values().any(|token| !token.is_empty())
    );
    assert_eq!(state(), PermissionState::Granted);
    opened.session.start().unwrap();
    assert_eq!(opened.events.recv().unwrap(), CaptureEvent::Started);
    wait_for(&opened, (1280, 720), RED);

    // Listed with its size, and one more to choose.
    let listed: Vec<_> = block_on(port.enumerate())
        .unwrap()
        .into_iter()
        .filter(|source| source.kind == VideoSourceKind::Display)
        .collect();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, source.id);
    assert_eq!(listed[0].native_resolution, Some((1280, 720)));

    // A second capture shares the stream, and has the picture at once
    // though nothing on the screen changes.
    let region = CaptureRegion {
        x: 100,
        y: 50,
        width: 320,
        height: 200,
    };
    let begun = Instant::now();
    let mut cut = block_on(port.open_region(&source, config, region)).unwrap();
    cut.session.start().unwrap();
    wait_for(&cut, (320, 200), RED);
    println!("a second capture had a picture after {:?}", begun.elapsed());

    // What changes on the screen is seen by both.
    let blue = Background::paint("#0000ff");
    wait_for(&opened, (1280, 720), BLUE);
    wait_for(&cut, (320, 200), BLUE);
    cut.session.stop().unwrap();
    assert!(cut.frames.recv().is_err());

    // So is its size.
    sway("output HEADLESS-1 resolution 1024x600");
    wait_for(&opened, (1024, 600), BLUE);
    println!("{:?}", opened.session.metrics());
    opened.session.stop().unwrap();
    drop((red, blue));
}

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn a_choice_is_kept_for_the_next_time_live() {
    sway("output HEADLESS-1 resolution 1280x720");
    let background = Background::paint("#ff0000");
    let tokens = Arc::new(MemoryTokens::default());
    for _ in 0..3 {
        let port = port(&tokens);
        let source = first_display(&port);
        assert_eq!(source.id, CaptureSourceId::new("linux.portal.display:1"));
        let mut opened = block_on(port.open(&source, VideoCaptureConfig::default())).unwrap();
        opened.session.start().unwrap();
        wait_for(&opened, (1280, 720), RED);
    }
    assert_eq!(tokens.all().len(), 1);
    drop(background);
}

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn frames_keep_the_asked_rate_live() {
    sway("output HEADLESS-1 resolution 1280x720");
    let port = port(&Arc::default());
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 10, den: 1 },
        frame_queue_capacity: 60,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(port.open(&first_display(&port), config)).unwrap();
    opened.session.start().unwrap();
    // Something that moves: a background repainted without end.
    let end = Instant::now() + Duration::from_secs(3);
    let mut painted = Vec::new();
    while Instant::now() < end {
        for colour in ["#102030", "#302010"] {
            let child = Command::new("swaybg").args(["-c", colour]).spawn();
            painted.push(Background(child.unwrap()));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    drop(painted);
    opened.session.stop().unwrap();
    let stamps: Vec<i64> = opened
        .frames
        .iter()
        .map(|captured| captured.capture_pts.as_nanos().unwrap())
        .collect();
    println!("{} frames in 3 s at 10 a second", stamps.len());
    assert!((15..=40).contains(&stamps.len()), "{}", stamps.len());
    let shortest = stamps.windows(2).map(|pair| pair[1] - pair[0]).min();
    assert!(shortest.unwrap() > 50_000_000, "{shortest:?}");
}

/// Last by its name: it ends PipeWire.
#[test]
#[ignore = "ends the PipeWire server; run with --ignored in a container"]
fn z_a_server_that_ends_closes_the_source_live() {
    if std::env::var_os("OPENRECORD_MAY_END_PIPEWIRE").is_none() {
        return;
    }
    let port = port(&Arc::default());
    let mut opened =
        block_on(port.open(&first_display(&port), VideoCaptureConfig::default())).unwrap();
    opened.session.start().unwrap();
    assert_eq!(opened.events.recv().unwrap(), CaptureEvent::Started);
    assert!(Command::new("pkill")
        .args(["-x", "pipewire"])
        .status()
        .unwrap()
        .success());
    assert_eq!(
        opened.events.recv_timeout(Duration::from_secs(5)),
        Ok(CaptureEvent::SourceClosed)
    );
    opened.session.stop().unwrap();
}
