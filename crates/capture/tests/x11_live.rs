//! Live capture of an X11 desktop.
//!
//! Needs an X server with a window manager and nothing else on it, so it is
//! ignored by default. In a container:
//!
//! ```text
//! Xvfb :99 -screen 0 1280x720x24 & DISPLAY=:99 openbox &
//! DISPLAY=:99 cargo test -p openrecord-capture --test x11_live -- --ignored --test-threads=1
//! ```
//!
//! The tests open windows of known colours, move the pointer and change the
//! size of the screen: never run them on a desktop in use.

#![cfg(target_os = "linux")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    CaptureError, CaptureEvent, CaptureRegion, CapturedVideoFrame, RegionCapturePort,
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort, VideoCaptureSourceDescriptor,
    VideoSourceKind,
};
use openrecord_capture::linux::x11::X11CapturePort;
use openrecord_media_core::{FrameRate, SystemMediaClock, VideoFrame};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask,
    PropMode, Rectangle, StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const RED: u32 = 0x00C8_1020;
const GREEN: u32 = 0x0010_C030;
const BLUE: u32 = 0x0020_30D0;
/// Longest wait for something to arrive.
const SOON: Duration = Duration::from_secs(5);

/// A window filled with one colour, on a connection of its own.
struct TestWindow {
    conn: RustConnection,
    root: Window,
    id: Window,
}

impl TestWindow {
    fn open(title: &str, at: (i16, i16), size: (u16, u16), colour: u32) -> Self {
        let (conn, screen) = x11rb::connect(None).expect("an X server");
        let screen = &conn.setup().roots[screen];
        let (root, visual) = (screen.root, screen.root_visual);
        let id = conn.generate_id().unwrap();
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            id,
            root,
            at.0,
            at.1,
            size.0,
            size.1,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &CreateWindowAux::new()
                .background_pixel(colour)
                .event_mask(EventMask::STRUCTURE_NOTIFY),
        )
        .unwrap();
        for (name, value) in [
            (AtomEnum::WM_NAME, title.to_owned()),
            (AtomEnum::WM_CLASS, format!("{title}\0OpenRecordTest\0")),
        ] {
            conn.change_property8(
                PropMode::REPLACE,
                id,
                name,
                AtomEnum::STRING,
                value.as_bytes(),
            )
            .unwrap();
        }
        conn.map_window(id).unwrap();
        conn.sync().unwrap();
        let window = Self { conn, root, id };
        window.settle();
        window
    }

    /// Let the window manager do its part.
    fn settle(&self) {
        self.conn.sync().unwrap();
        std::thread::sleep(Duration::from_millis(300));
    }

    fn configure(&self, change: &ConfigureWindowAux) {
        self.conn.configure_window(self.id, change).unwrap();
        self.settle();
    }

    fn fill(&self, area: (i16, i16, u16, u16), colour: u32) {
        let gc = self.conn.generate_id().unwrap();
        self.conn
            .create_gc(gc, self.id, &CreateGCAux::new().foreground(colour))
            .unwrap();
        let (x, y, width, height) = area;
        let area = Rectangle {
            x,
            y,
            width,
            height,
        };
        self.conn.poly_fill_rectangle(self.id, gc, &[area]).unwrap();
        self.conn.free_gc(gc).unwrap();
        self.conn.sync().unwrap();
    }

    /// The window's top-left corner on the desktop.
    fn corner(&self) -> (i16, i16) {
        let at = self
            .conn
            .translate_coordinates(self.id, self.root, 0, 0)
            .unwrap()
            .reply()
            .unwrap();
        (at.dst_x, at.dst_y)
    }

    fn move_pointer(&self, x: i16, y: i16) {
        self.conn
            .warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x, y)
            .unwrap();
        self.conn.sync().unwrap();
    }

    fn source(&self) -> VideoCaptureSourceDescriptor {
        X11CapturePort::describe_window(self.id).expect("the window is open")
    }
}

fn port() -> X11CapturePort {
    X11CapturePort::new(Arc::new(SystemMediaClock::new()))
}

fn config(capture_cursor: bool) -> VideoCaptureConfig {
    VideoCaptureConfig {
        capture_cursor,
        ..VideoCaptureConfig::default()
    }
}

fn start(source: &VideoCaptureSourceDescriptor, cursor: bool) -> VideoCaptureOpenResult {
    let mut opened = block_on(port().open(source, config(cursor))).expect("open");
    opened.session.start().expect("start");
    opened
}

fn primary() -> VideoCaptureSourceDescriptor {
    let sources = block_on(port().enumerate()).expect("enumerate");
    let first = sources.into_iter().next().expect("a monitor");
    assert_eq!(first.kind, VideoSourceKind::Display);
    first
}

fn size(frame: &CapturedVideoFrame) -> (u32, u32) {
    let VideoFrame::Cpu { width, height, .. } = &frame.frame else {
        panic!("not a CPU frame");
    };
    (*width, *height)
}

/// The colour of a pixel, as `0xAARRGGBB`.
fn pixel(frame: &CapturedVideoFrame, x: u32, y: u32) -> u32 {
    let VideoFrame::Cpu { stride, data, .. } = &frame.frame else {
        panic!("not a CPU frame");
    };
    let at = (y * stride + x * 4) as usize;
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

const fn opaque(colour: u32) -> u32 {
    colour | 0xFF00_0000
}

/// The first frame that passes `wanted`.
fn wait_for(
    opened: &VideoCaptureOpenResult,
    what: &str,
    wanted: impl Fn(&CapturedVideoFrame) -> bool,
) -> CapturedVideoFrame {
    let begun = Instant::now();
    let mut seen = 0;
    while begun.elapsed() < SOON {
        if let Ok(frame) = opened.frames.recv_timeout(Duration::from_millis(100)) {
            seen += 1;
            if wanted(&frame) {
                return frame;
            }
        }
    }
    panic!("no frame with {what} among {seen}");
}

fn wait_for_event(opened: &VideoCaptureOpenResult, wanted: CaptureEvent) -> Duration {
    let begun = Instant::now();
    while begun.elapsed() < SOON {
        if opened.events.recv_timeout(Duration::from_millis(100)) == Ok(wanted) {
            return begun.elapsed();
        }
    }
    panic!("no {wanted:?}");
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn the_desktop_is_captured_with_its_true_colours_live() {
    assert_eq!(X11CapturePort::check(), Ok(()));
    let window = TestWindow::open("Colours", (200, 150), (300, 200), RED);
    window.fill((0, 0, 150, 200), GREEN);
    window.move_pointer(0, 0);
    let (x, y) = window.corner();
    let (x, y) = (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
    let shared = port();
    let plain = port().without_shared_memory();
    for port in [shared, plain] {
        let display = primary();
        let mut opened = block_on(port.open(&display, config(false))).unwrap();
        opened.session.start().unwrap();
        let frame = opened.frames.recv_timeout(SOON).expect("a frame");
        assert_eq!(Some(size(&frame)), display.native_resolution);
        assert_eq!(pixel(&frame, x + 1, y + 1), opaque(GREEN));
        assert_eq!(pixel(&frame, x + 149, y + 100), opaque(GREEN));
        assert_eq!(pixel(&frame, x + 150, y + 100), opaque(RED));
        assert_eq!(pixel(&frame, x + 299, y + 199), opaque(RED));
        opened.session.stop().unwrap();
        // The stream ends with the session.
        while opened.frames.recv_timeout(SOON).is_ok() {}
        assert!(opened.frames.is_empty());
    }
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn windows_are_listed_with_an_identity_and_captured_under_others_live() {
    let window = TestWindow::open("Below", (100, 100), (240, 160), BLUE);
    let above = TestWindow::open("Above", (100, 100), (400, 300), RED);
    let sources = block_on(port().enumerate()).unwrap();
    let listed: Vec<_> = sources
        .iter()
        .filter(|source| source.kind == VideoSourceKind::Window)
        .collect();
    let names: Vec<_> = listed
        .iter()
        .map(|source| source.display_name.as_str())
        .collect();
    assert_eq!(names, ["Above", "Below"], "front to back");
    assert!(listed[1].id.as_str().ends_with("&class=OpenRecordTest"));
    assert_eq!(listed[1].id, window.source().id);
    assert_eq!(listed[1].native_resolution, Some((240, 160)));

    let opened = start(listed[1], false);
    let frame = opened.frames.recv_timeout(SOON).expect("a frame");
    assert_eq!(size(&frame), (240, 160));
    for (x, y) in [(0, 0), (239, 0), (0, 159), (239, 159), (120, 80)] {
        assert_eq!(pixel(&frame, x, y), opaque(BLUE), "at {x}, {y}");
    }
    // Partly outside the screen, it is still captured whole.
    drop(above);
    window.configure(&ConfigureWindowAux::new().x(-120).y(60));
    window.fill((0, 0, 240, 160), GREEN);
    let frame = wait_for(&opened, "the new colour", |frame| {
        pixel(frame, 0, 0) == opaque(GREEN)
    });
    assert_eq!(pixel(&frame, 239, 159), opaque(GREEN));
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn a_window_is_followed_through_sizes_minimizing_and_its_end_live() {
    let window = TestWindow::open("Sizes", (80, 80), (200, 120), RED);
    let opened = start(&window.source(), false);
    wait_for(&opened, "the first size", |frame| size(frame) == (200, 120));

    window.configure(&ConfigureWindowAux::new().width(333).height(217));
    let frame = wait_for(&opened, "the new size", |frame| size(frame) == (333, 217));
    assert_eq!(pixel(&frame, 332, 216), opaque(RED));

    // Minimized: nothing comes, and nothing is lost.
    window.conn.unmap_window(window.id).unwrap();
    window.settle();
    while opened.frames.try_recv().is_ok() {}
    assert!(opened
        .frames
        .recv_timeout(Duration::from_millis(500))
        .is_err());
    window.conn.map_window(window.id).unwrap();
    window.settle();
    window.fill((0, 0, 333, 217), BLUE);
    wait_for(&opened, "the window back", |frame| {
        pixel(frame, 10, 10) == opaque(BLUE)
    });

    let source = window.source();
    window.conn.destroy_window(window.id).unwrap();
    window.conn.sync().unwrap();
    let waited = wait_for_event(&opened, CaptureEvent::SourceClosed);
    println!("closed after {waited:?}");
    assert!(matches!(
        block_on(port().open(&source, config(false))),
        Err(CaptureError::SourceClosed)
    ));
}

/// Window managers put a window in a frame, and may hide and show the
/// frame alone: the window itself is told nothing.
#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn a_window_whose_frame_is_hidden_comes_back_live() {
    let window = TestWindow::open("Framed", (80, 80), (200, 120), RED);
    let frame = window.conn.generate_id().unwrap();
    let unmanaged = CreateWindowAux::new().override_redirect(1);
    let (class, visual) = (WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT);
    window
        .conn
        .create_window(
            0,
            frame,
            window.root,
            50,
            50,
            300,
            200,
            0,
            class,
            visual,
            &unmanaged,
        )
        .unwrap();
    window.conn.reparent_window(window.id, frame, 0, 0).unwrap();
    // The window manager lets it go.
    window.settle();
    window.conn.map_window(window.id).unwrap();
    window.conn.map_window(frame).unwrap();
    window.settle();
    let opened = start(&window.source(), false);
    wait_for(&opened, "the window", |frame| size(frame) == (200, 120));
    window.conn.unmap_window(frame).unwrap();
    window.settle();
    window.conn.map_window(frame).unwrap();
    window.settle();
    window.fill((0, 0, 200, 120), BLUE);
    wait_for(&opened, "the new colour", |frame| {
        pixel(frame, 10, 10) == opaque(BLUE)
    });
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn the_pointer_is_drawn_only_when_asked_live() {
    let window = TestWindow::open("Pointer", (300, 200), (200, 200), GREEN);
    let (x, y) = window.corner();
    let (left, top) = (u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
    window.move_pointer(x + 50, y + 50);
    std::thread::sleep(Duration::from_millis(200));
    let painted = |frame: &CapturedVideoFrame, x: u32, y: u32| {
        (0..12)
            .flat_map(|row| (0..12).map(move |column| (column, row)))
            .any(|(column, row)| pixel(frame, x + column, y + row) != opaque(GREEN))
    };
    let display = primary();
    let without = start(&display, false);
    let frame = without.frames.recv_timeout(SOON).unwrap();
    assert!(!painted(&frame, left + 46, top + 46));

    let with = start(&display, true);
    let frame = with.frames.recv_timeout(SOON).unwrap();
    assert!(painted(&frame, left + 46, top + 46), "drawn on the desktop");
    let of_window = start(&window.source(), true);
    let frame = of_window.frames.recv_timeout(SOON).unwrap();
    assert!(painted(&frame, 46, 46), "drawn in the window");
    assert!(!painted(&frame, 126, 126));

    // A move alone is a new picture, and leaves nothing behind.
    window.move_pointer(x + 130, y + 130);
    let frame = wait_for(&of_window, "the pointer moved", |frame| {
        painted(frame, 126, 126)
    });
    assert!(!painted(&frame, 46, 46));
    // Out of the window it is drawn no more.
    window.move_pointer(5, 5);
    wait_for(&of_window, "no pointer", |frame| !painted(frame, 126, 126));
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn a_region_is_all_that_is_delivered_live() {
    let window = TestWindow::open("Region", (100, 100), (200, 100), RED);
    window.fill((100, 0, 100, 100), BLUE);
    let source = window.source();
    let region = CaptureRegion::new(90, 10, 20, 30);
    let too_big = CaptureRegion::new(190, 10, 20, 30);
    assert!(matches!(
        block_on(port().open_region(&source, config(false), too_big)),
        Err(CaptureError::UnsupportedConfig(_))
    ));
    let mut opened = block_on(port().open_region(&source, config(false), region)).unwrap();
    opened.session.start().unwrap();
    let frame = opened.frames.recv_timeout(SOON).unwrap();
    assert_eq!(size(&frame), (20, 30));
    assert_eq!(pixel(&frame, 9, 0), opaque(RED));
    assert_eq!(pixel(&frame, 10, 29), opaque(BLUE));

    window.configure(&ConfigureWindowAux::new().width(80));
    wait_for_event(&opened, CaptureEvent::SignalLost);
    window.configure(&ConfigureWindowAux::new().width(100));
    wait_for_event(&opened, CaptureEvent::SignalRestored);
    let frame = wait_for(&opened, "what is left of the region", |frame| {
        size(frame) == (10, 30)
    });
    assert_eq!(size(&frame), (10, 30));

    let layout = block_on(port().display_layout()).unwrap();
    assert_eq!(layout[0].source, primary().id);
    assert!(layout[0].primary);
    assert_eq!((layout[0].bounds.x, layout[0].bounds.y), (0, 0));
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn frames_keep_the_asked_rate_and_are_dropped_when_nobody_reads_live() {
    let window = TestWindow::open("Rate", (50, 50), (400, 300), RED);
    window.configure(&ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    let change = |for_how_long: Duration| {
        let begun = Instant::now();
        let mut colour = 0;
        while begun.elapsed() < for_how_long {
            colour += 1;
            window.fill((0, 0, 400, 300), colour);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let mut opened = block_on(port().open(
        &window.source(),
        VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            frame_queue_capacity: 256,
            ..config(false)
        },
    ))
    .unwrap();
    opened.session.start().unwrap();
    change(Duration::from_secs(2));
    opened.session.stop().unwrap();
    let stamps: Vec<i64> = opened
        .frames
        .try_iter()
        .map(|frame| frame.capture_pts.as_nanos().unwrap())
        .collect();
    println!("{} frames in 2 s at 30 a second", stamps.len());
    assert!((54..=62).contains(&stamps.len()), "{}", stamps.len());
    assert!(stamps.is_sorted());

    let mut unread = start(&window.source(), false);
    change(Duration::from_millis(500));
    let metrics = unread.session.metrics();
    assert_eq!(metrics.frames_delivered, 3);
    assert!(metrics.frames_dropped > 10, "{metrics:?}");
    unread.session.stop().unwrap();
}

#[test]
#[ignore = "needs an X server for itself; run with --ignored"]
fn monitors_are_told_apart_and_one_taken_away_closes_its_source_live() {
    use x11rb::protocol::randr::{ConnectionExt as _, MonitorInfo};

    let left = TestWindow::open("Left", (100, 100), (200, 200), RED);
    left.move_pointer(0, 0);
    let conn = &left.conn;
    let atom = |name: &str| {
        let cookie = conn.intern_atom(false, name.as_bytes()).unwrap();
        cookie.reply().unwrap().atom
    };
    let monitor = |name, primary, x| MonitorInfo {
        name,
        primary,
        automatic: false,
        x,
        y: 0,
        width: 640,
        height: 720,
        width_in_millimeters: 100,
        height_in_millimeters: 100,
        outputs: Vec::new(),
    };
    let (first, second) = (atom("TEST-LEFT"), atom("TEST-RIGHT"));
    // The screen's own output goes to the first one.
    let resources = conn.randr_get_screen_resources_current(left.root).unwrap();
    let outputs = resources.reply().unwrap().outputs;
    let one = MonitorInfo {
        outputs,
        ..monitor(first, false, 0)
    };
    conn.randr_set_monitor(left.root, one)
        .unwrap()
        .check()
        .unwrap();
    conn.randr_set_monitor(left.root, monitor(second, true, 640))
        .unwrap()
        .check()
        .unwrap();

    let right = TestWindow::open("Right", (740, 100), (200, 200), BLUE);
    right.configure(&ConfigureWindowAux::new().x(740).y(100));

    let layout = block_on(port().display_layout()).unwrap();
    let placed: Vec<_> = layout
        .iter()
        .map(|display| (display.source.as_str(), display.bounds.x, display.primary))
        .collect();
    assert_eq!(
        placed,
        [
            ("linux.x11.display:TEST-RIGHT", 0, true),
            ("linux.x11.display:TEST-LEFT", -640, false)
        ]
    );
    let source = primary();
    assert_eq!(source.id, layout[0].source);
    let opened = start(&source, false);
    let frame = opened.frames.recv_timeout(SOON).unwrap();
    assert_eq!(size(&frame), (640, 720));
    let (x, y) = right.corner();
    let (x, y) = (u32::try_from(x - 640).unwrap(), u32::try_from(y).unwrap());
    assert_eq!(pixel(&frame, x + 5, y + 5), opaque(BLUE));

    conn.randr_delete_monitor(left.root, second)
        .unwrap()
        .check()
        .unwrap();
    wait_for_event(&opened, CaptureEvent::SignalLost);
    let waited = wait_for_event(&opened, CaptureEvent::SourceClosed);
    println!("closed {waited:?} after the signal was lost");
    assert!(waited > Duration::from_millis(1500));
    conn.randr_delete_monitor(left.root, first)
        .unwrap()
        .check()
        .unwrap();
}

#[test]
#[ignore = "needs an X server; run with --ignored"]
fn an_x11_desktop_is_captured_from_its_server_live() {
    use openrecord_capture::linux::{
        display_capture_port, DesktopSession, LinuxCaptureCapabilities, LinuxCapturePort,
    };
    let port = display_capture_port(Arc::new(SystemMediaClock::new())).unwrap();
    assert!(matches!(port, LinuxCapturePort::X11(_)));
    let facts = LinuxCaptureCapabilities.facts();
    println!("{facts:?}");
    assert_eq!(facts.session, DesktopSession::X11);
}
