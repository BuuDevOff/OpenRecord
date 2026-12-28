//! Live capture through a real portal and a real PipeWire.
//!
//! Needs sway without a screen (`WLR_BACKENDS=headless`), and
//! `xdg-desktop-portal-wlr` 0.9 with a user made of a script:
//!
//! ```text
//! # ~/.config/xdg-desktop-portal-wlr/config
//! [screencast]
//! chooser_type=dmenu
//! chooser_cmd=/tmp/chooser.sh
//!
//! # /tmp/chooser.sh: note the question, and take the line of the choice.
//! #!/bin/sh
//! echo asked >> "$OPENRECORD_CHOICE.asked"
//! grep -m1 "^$(cat "$OPENRECORD_CHOICE")"
//!
//! # For the portal too, which otherwise never remembers a choice:
//! export XDPW_PERSIST_MODE=permanent
//! export OPENRECORD_CHOICE=/tmp/choice
//! cargo test -p openrecord-capture --test portal_live -- --ignored --test-threads=1
//! ```
//!
//! `swaybg` paints the desktop, `foot` is the window, and the changes are
//! made with `swaymsg`.

#![cfg(target_os = "linux")]

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    open_with_consent, CaptureError, CaptureEvent, CaptureRegion, CaptureSourceId, PermissionKind,
    PermissionState, RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult,
    VideoCapturePort, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::services::window_keys::find_window_source;
use openrecord_capture::linux::portal::{MemoryTokens, PortalTokens};
use openrecord_capture::linux::x11::{X11CapturePort, X11Problem};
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
    let done = Command::new("swaymsg")
        .args(["-q", command])
        .status()
        .unwrap();
    assert!(done.success(), "{command}");
}

fn swaybg(colour: &str) -> Command {
    let mut command = Command::new("swaybg");
    command.args(["-c", colour]).stderr(Stdio::null());
    command
}

/// A desktop of one colour, or a window, until dropped.
struct Background(Child);

impl Background {
    fn paint(colour: &str) -> Self {
        let child = swaybg(colour).spawn().unwrap();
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

fn first(port: &LinuxCapturePort, kind: VideoSourceKind) -> VideoCaptureSourceDescriptor {
    block_on(port.enumerate())
        .unwrap()
        .into_iter()
        .find(|source| source.kind == kind)
        .unwrap()
}

fn first_display(port: &LinuxCapturePort) -> VideoCaptureSourceDescriptor {
    first(port, VideoSourceKind::Display)
}

fn choice_file(suffix: &str) -> String {
    std::env::var("OPENRECORD_CHOICE").unwrap() + suffix
}

/// What the user picks from now on: the first line that starts so. Forgets
/// the questions asked until now.
fn choose(line: &str) {
    std::fs::write(choice_file(""), line).unwrap();
    std::fs::write(choice_file(".asked"), "").unwrap();
}

/// How many times the user was asked.
fn asked() -> usize {
    let asked = std::fs::read_to_string(choice_file(".asked"));
    asked.unwrap().lines().count()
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
    choose("Monitor:");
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

    assert_eq!(asked(), 1);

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
    choose("Monitor:");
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
    assert_eq!(asked(), 1);
    drop(background);
}

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn frames_keep_the_asked_rate_live() {
    choose("Monitor:");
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
            let child = swaybg(colour).spawn();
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

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn a_window_is_captured_until_it_closes_live() {
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    let foot = ["-o", "colors-dark.background=00ff00", "sleep", "60"];
    let mut window = Background(Command::new("foot").args(foot).spawn().unwrap());
    std::thread::sleep(Duration::from_secs(1));
    choose("Window:");
    let port = port(&Arc::default());
    let source = first(&port, VideoSourceKind::Window);
    assert_eq!(source.id, CaptureSourceId::new("linux.portal.window:1"));
    // As a scene opens it: found by its key alone, then with consent.
    let listed = block_on(port.enumerate()).unwrap();
    let found = find_window_source(&listed, source.id.as_str(), "an old title").unwrap();
    assert_eq!(found.id, source.id);
    let opening = open_with_consent(&port, found, VideoCaptureConfig::default());
    let mut opened = block_on(opening).unwrap();
    opened.session.start().unwrap();
    assert_eq!(opened.events.recv().unwrap(), CaptureEvent::Started);
    let size = first(&port, VideoSourceKind::Window).native_resolution;
    println!("a window of {size:?}");
    wait_for(&opened, size.unwrap(), GREEN);
    window.0.kill().unwrap();
    assert_eq!(
        opened.events.recv_timeout(Duration::from_secs(5)),
        Ok(CaptureEvent::SourceClosed)
    );
    opened.session.stop().unwrap();
}

#[test]
#[ignore = "needs a Wayland desktop with a portal and PipeWire; run with --ignored"]
fn a_refusal_is_for_those_who_waited_and_not_for_ever_live() {
    choose("nothing");
    let port = port(&Arc::default());
    let source = first_display(&port);
    let refused = std::thread::scope(|scope| {
        let open = || block_on(port.open(&source, VideoCaptureConfig::default())).err();
        let opens = [scope.spawn(open), scope.spawn(open)];
        opens.map(|open| open.join().unwrap())
    });
    for error in refused {
        assert!(
            matches!(error, Some(CaptureError::PermissionDenied(_))),
            "{error:?}"
        );
    }
    println!("asked {} times for two captures", asked());
    choose("Monitor:");
    assert!(block_on(port.open(&source, VideoCaptureConfig::default())).is_ok());
}

/// The X server a Wayland desktop keeps for X11 programs shows nothing of
/// the desktop.
#[test]
#[ignore = "needs a Wayland desktop with Xwayland; run with --ignored"]
fn xwayland_is_not_taken_for_an_x11_desktop_live() {
    assert_eq!(X11CapturePort::check(), Err(X11Problem::Xwayland));
}

/// Last by its name: it ends PipeWire.
#[test]
#[ignore = "ends the PipeWire server; run with --ignored in a container"]
fn z_a_server_that_ends_closes_the_source_live() {
    if std::env::var_os("OPENRECORD_MAY_END_PIPEWIRE").is_none() {
        return;
    }
    choose("Monitor:");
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
