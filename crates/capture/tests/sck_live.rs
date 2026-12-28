//! Live tests of the macOS capture (ADR-0385), on a real desktop.
//!
//! Ignored: they record the screen, put a window on it, and need the Screen
//! Recording permission for the program that starts them. Run them with:
//!
//! ```text
//! cargo build -p openrecord-capture --example mac_window
//! cargo test -p openrecord-capture --test sck_live -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Without the permission the tests of frames fail and say so; none waits
//! for a prompt. Titles of windows are never printed.

#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureEvent, CaptureRegion, CapturedVideoFrame, PermissionKind, PermissionState,
    RegionCapturePort, VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort,
    VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::system_capabilities::CaptureCapabilities;
use openrecord_application::ports::video_devices::capture::VideoDeviceCapture;
use openrecord_application::ports::video_devices::VideoDeviceCatalog;
use openrecord_application::services::video_devices::resolve_mode;
use openrecord_capture::macos::device_capture::AvFoundationVideoCapture;
use openrecord_capture::macos::video_devices::AvFoundationVideoDevices;
use openrecord_capture::macos::{permissions, MacOsCaptureCapabilities, MacOsCapturePort};
use openrecord_media_core::{MediaClock, PixelFormat, SystemMediaClock, VideoFrame};

/// How long an answer may take on a loaded machine.
const PATIENCE: Duration = Duration::from_secs(20);

fn port() -> (Arc<SystemMediaClock>, MacOsCapturePort) {
    let clock = Arc::new(SystemMediaClock::new());
    (clock.clone(), MacOsCapturePort::new(clock))
}

fn sources(port: &MacOsCapturePort, kind: VideoSourceKind) -> Vec<VideoCaptureSourceDescriptor> {
    let mut sources = block_on(port.enumerate()).expect("listing");
    sources.retain(|source| source.kind == kind);
    sources
}

fn allowed() {
    assert_eq!(
        permissions::screen_recording(),
        PermissionState::Granted,
        "this machine does not allow recording the screen: {}",
        permissions::SCREEN_RECORDING_HELP
    );
}

struct Picture {
    width: u32,
    height: u32,
    data: Arc<[u8]>,
}

impl Picture {
    fn of(captured: &CapturedVideoFrame) -> Self {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            ..
        } = &captured.frame
        else {
            panic!("this backend gives CPU frames");
        };
        assert_eq!(*format, PixelFormat::Bgra8);
        assert_eq!(*stride, width * 4, "rows are tightly packed");
        assert_eq!(data.len(), (stride * height) as usize);
        Self {
            width: *width,
            height: *height,
            data: Arc::clone(data),
        }
    }

    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Blue, green, red and opacity.
    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        self.data[at..at + 4].try_into().unwrap()
    }
}

/// The first frame `wanted` accepts.
fn wait_for(
    opened: &VideoCaptureOpenResult,
    what: &str,
    wanted: impl Fn(&Picture) -> bool,
) -> CapturedVideoFrame {
    let deadline = Instant::now() + PATIENCE;
    let mut last = None;
    while Instant::now() < deadline {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(100)) {
            let picture = Picture::of(&frame);
            if wanted(&picture) {
                return frame;
            }
            last = Some(picture.size());
        }
    }
    panic!("{what}: no such frame, the last was {last:?}");
}

/// The window of `examples/mac_window.rs`, closed on drop.
struct TestWindow {
    process: Child,
    orders: ChildStdin,
    number: u32,
}

impl TestWindow {
    fn open() -> Self {
        // In target/<profile>/examples, somewhere above this test program.
        let here = std::env::current_exe().unwrap();
        let program = here
            .ancestors()
            .map(|folder| folder.join("examples/mac_window"))
            .find(|program| program.is_file())
            .expect("cargo build -p openrecord-capture --example mac_window");
        let mut process = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the test window starts");
        let orders = process.stdin.take().unwrap();
        let mut line = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let number = line
            .trim()
            .strip_prefix("ready ")
            .and_then(|number| number.parse().ok())
            .expect("the window's number");
        Self {
            process,
            orders,
            number,
        }
    }

    fn order(&mut self, order: &str) {
        writeln!(self.orders, "{order}").unwrap();
    }

    fn listed(&self, port: &MacOsCapturePort) -> VideoCaptureSourceDescriptor {
        let prefix = format!("macos.window:{:x}:{}?", self.number, self.process.id());
        sources(port, VideoSourceKind::Window)
            .into_iter()
            .find(|source| source.id.as_str().starts_with(&prefix))
            .expect("the window is listed")
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
#[ignore = "reads the desktop of a real Mac; run with --ignored"]
fn what_this_mac_allows_is_said_live() {
    let (_, port) = port();
    let probe = MacOsCaptureCapabilities;
    println!("ScreenCaptureKit: {:?}", probe.screen_capture_kit());
    println!("screen recording: {:?}", permissions::screen_recording());
    println!("camera: {:?}", permissions::camera());
    for card in probe.adapters() {
        println!("card: {card:?}");
    }
    assert_eq!(
        block_on(port.permission_state(PermissionKind::Camera)).unwrap(),
        permissions::camera()
    );
}

#[test]
#[ignore = "reads the desktop of a real Mac; run with --ignored"]
fn displays_are_listed_primary_first_live() {
    let (_, port) = port();
    let displays = sources(&port, VideoSourceKind::Display);
    let layout = MacOsCapturePort::display_layout();
    println!("{displays:#?}\n{layout:#?}");
    assert!(!displays.is_empty(), "no display");
    assert_eq!(displays.len(), layout.len());
    assert!(layout[0].primary);
    for (display, place) in displays.iter().zip(&layout) {
        assert_eq!(display.id, place.source);
        assert_eq!(display.native_resolution, Some(place.pixel_size));
    }
    println!(
        "{} window(s) listed",
        sources(&port, VideoSourceKind::Window).len()
    );
}

#[test]
#[ignore = "records the screen; run with --ignored"]
fn a_display_is_captured_live() {
    allowed();
    let (clock, port) = port();
    // Something that changes, so that frames keep coming.
    let _window = TestWindow::open();
    let display = sources(&port, VideoSourceKind::Display).remove(0);
    let config = VideoCaptureConfig {
        frame_queue_capacity: 64,
        ..VideoCaptureConfig::default()
    };
    let before = clock.now().as_nanos().unwrap();
    let started = Instant::now();
    let mut opened = block_on(port.open(&display, config)).expect("opening");
    println!("opened after {:?}", started.elapsed());
    opened.session.start().expect("starting");
    println!("started after {:?}", started.elapsed());
    let first = wait_for(&opened, "a frame", |_| true);
    let picture = Picture::of(&first);
    println!(
        "first frame {:?} after {:?}",
        picture.size(),
        started.elapsed()
    );
    assert_eq!(Some(picture.size()), display.native_resolution);

    let mut stamps = vec![first.capture_pts.ticks];
    // How far behind its reception each picture is stamped.
    let mut behind = Vec::new();
    let until = Instant::now() + Duration::from_secs(2);
    while let Ok(frame) = opened
        .frames
        .recv_timeout(until.saturating_duration_since(Instant::now()))
    {
        stamps.push(frame.capture_pts.ticks);
        behind.push(clock.now().as_nanos().unwrap() - frame.capture_pts.ticks);
    }
    opened.session.stop().expect("stopping");
    let now = clock.now().as_nanos().unwrap();
    println!(
        "{} frame(s) in 2 s, {:?}",
        stamps.len(),
        opened.session.metrics()
    );
    println!(
        "stamped {:?} to {:?} us before reception",
        behind.iter().min().map(|nanos| nanos / 1_000),
        behind.iter().max().map(|nanos| nanos / 1_000)
    );
    assert!(stamps.len() > 1, "the window changes ten times a second");
    assert!(stamps.is_sorted(), "times go forward: {stamps:?}");
    // The first picture may be of a moment before the capture.
    println!(
        "first stamp {} ms after opening",
        (stamps[0] - before) / 1_000_000
    );
    // macOS stamps a picture with the moment the display shows it, a refresh
    // or two after handing it over: 14 to 27 ms were seen.
    let last = *stamps.last().unwrap();
    assert!(last > before && last <= now + 50_000_000, "{last} at {now}");

    let events: Vec<_> = opened.events.try_iter().collect();
    assert_eq!(events, [CaptureEvent::Started, CaptureEvent::Stopped]);
}

#[test]
#[ignore = "records the screen; run with --ignored"]
fn a_region_of_a_display_is_captured_live() {
    allowed();
    let (_, port) = port();
    let _window = TestWindow::open();
    let display = sources(&port, VideoSourceKind::Display).remove(0);
    let region = CaptureRegion::new(100, 80, 320, 200);
    let config = VideoCaptureConfig::default();
    let mut opened = block_on(port.open_region(&display, config.clone(), region)).expect("opening");
    opened.session.start().expect("starting");
    let frame = wait_for(&opened, "a region", |_| true);
    assert_eq!(Picture::of(&frame).size(), (320, 200));
    let outside = CaptureRegion::new(0, 0, 100_000, 10);
    assert!(block_on(port.open_region(&display, config, outside)).is_err());
}

#[test]
#[ignore = "records the screen and puts a window on it; run with --ignored"]
fn a_window_is_captured_resized_and_closed_live() {
    let mut window = TestWindow::open();
    allowed();
    let (_, port) = port();
    let source = window.listed(&port);
    let (width, height) = source.native_resolution.unwrap();
    println!("window of {width}x{height}");
    assert_eq!(source.display_name, "Open Record capture test");
    let config = VideoCaptureConfig {
        capture_cursor: false,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(port.open(&source, config)).expect("opening");
    opened.session.start().expect("starting");

    // Red in the middle, down to the window's own edges: no shadow around.
    let red = |picture: &Picture, x, y| {
        let [blue, green, red, opacity] = picture.pixel(x, y);
        red > 180 && green < 60 && blue < 60 && opacity == 255
    };
    let whole = |picture: &Picture| {
        let (width, height) = picture.size();
        red(picture, width / 2, height / 2)
            && red(picture, 1, height / 2)
            && red(picture, width - 2, height / 2)
    };
    let first = wait_for(&opened, "the window", |_| true);
    let first = Picture::of(&first);
    println!(
        "first frame {:?}: middle {:?}, left edge {:?}, right edge {:?}",
        first.size(),
        first.pixel(first.width / 2, first.height / 2),
        first.pixel(1, first.height / 2),
        first.pixel(first.width - 2, first.height / 2)
    );
    wait_for(&opened, "the red window", |picture| {
        picture.size() == (width, height) && whole(picture)
    });

    for (order, across, down) in [("size 700 420", 220, 100), ("size 300 200", -180, -120)] {
        let scale = width / 480;
        let wanted = (
            width.saturating_add_signed(across * i32::try_from(scale).unwrap()),
            height.saturating_add_signed(down * i32::try_from(scale).unwrap()),
        );
        window.order(order);
        let asked = Instant::now();
        wait_for(&opened, order, |picture| {
            picture.size() == wanted && whole(picture)
        });
        println!("{order}: {wanted:?} after {:?}", asked.elapsed());
    }

    window.order("close");
    let asked = Instant::now();
    let deadline = asked + PATIENCE;
    loop {
        match opened.events.recv_deadline(deadline) {
            Ok(CaptureEvent::SourceClosed) => break,
            Ok(event) => println!("{event:?}"),
            Err(error) => panic!("the closed window was not noticed: {error}"),
        }
    }
    println!("closed: noticed after {:?}", asked.elapsed());
    opened.session.stop().expect("stopping");
    assert!(block_on(port.open(&source, VideoCaptureConfig::default())).is_err());
}

#[test]
#[ignore = "opens the machine's first camera or capture card; run with --ignored"]
fn the_first_device_streams_live() {
    let catalog = AvFoundationVideoDevices::new();
    let devices = catalog.devices().expect("listing");
    println!("{} video device(s)", devices.len());
    let Some(device) = devices.first() else {
        return;
    };
    let modes = catalog.modes(&device.id).expect("reading the modes");
    println!("{} mode(s)", modes.len());
    if permissions::camera() != PermissionState::Granted {
        println!("the camera is not allowed: not opened");
        return;
    }
    let mode = resolve_mode(&modes, None).expect("a usable mode").mode();
    println!("{mode:?}");
    let mut stream = AvFoundationVideoCapture::new()
        .open(&device.id, mode)
        .expect("opening");
    let deadline = Instant::now() + PATIENCE;
    let frame = loop {
        assert!(Instant::now() < deadline, "no frame");
        if let Some(frame) = stream.next_frame().expect("reading") {
            break frame;
        }
    };
    let VideoFrame::Cpu { width, height, .. } = frame else {
        panic!("this backend gives CPU frames");
    };
    assert_eq!((width, height), (mode.width, mode.height));
}
