//! What Open Record reads of a real X11 desktop (ADR-0398): whether a
//! window can be seen as others cover it, as it is minimised, moved away
//! and closed, the displays, and whether windows are composed. These tests
//! open windows, so they run by hand on a desktop made for them (Xvfb and
//! a window manager without a compositor):
//!
//! `cargo test -p openrecord-platform --test x11_desktop_live -- --ignored --test-threads=1`

#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
};
use openrecord_application::ports::system_capabilities::{Availability, PlatformCapabilities};
use openrecord_platform::{Computer, SystemExposureTracker, SystemPlatformCapabilities};
use x11rb::connection::Connection as _;
use x11rb::protocol::dpms::{ConnectionExt as _, DPMSMode};
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask,
    StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// How long a change may take to be told.
const PATIENCE: Duration = Duration::from_secs(10);

/// The preview's place in the window.
const REGION: ClientRect = ClientRect::new(20, 20, 220, 170);

struct Desktop {
    connection: RustConnection,
    root: Window,
}

impl Desktop {
    fn open() -> Self {
        let (connection, screen) = x11rb::connect(None).expect("an X server");
        let root = connection.setup().roots[screen].root;
        Self { connection, root }
    }

    /// A shown, opaque window.
    fn window(&self, [x, y]: [i16; 2], [width, height]: [u16; 2], managed: bool) -> Window {
        let window = self.connection.generate_id().unwrap();
        let look = CreateWindowAux::new()
            .background_pixel(0x0040_4040)
            .override_redirect(u32::from(!managed));
        self.connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                self.root,
                x,
                y,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &look,
            )
            .unwrap();
        self.connection.map_window(window).unwrap();
        self.connection.sync();
        window
    }

    fn configure(&self, window: Window, change: ConfigureWindowAux) {
        self.connection.configure_window(window, &change).unwrap();
        self.connection.sync();
    }

    /// Ask the window manager something about `window`.
    fn ask(&self, window: Window, name: &str, data: [u32; 5]) {
        let name = self
            .connection
            .intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom;
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ClientMessageEvent::new(32, window, name, data),
            )
            .unwrap();
        self.connection.sync();
    }
}

trait Sync {
    fn sync(&self);
}

impl Sync for RustConnection {
    /// Until the server has done what was asked.
    fn sync(&self) {
        self.get_input_focus().unwrap().reply().unwrap();
    }
}

fn native(window: Window) -> NativeWindow {
    NativeWindow::from_raw(isize::try_from(window).unwrap())
}

fn expect(watch: &ExposureWatch, wanted: Exposure, when: &str) {
    let began = Instant::now();
    while watch.exposure() != wanted {
        assert!(
            began.elapsed() < PATIENCE,
            "{when}: {:?}, not {wanted:?}",
            watch.exposure()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("{when}: {wanted:?} after {:?}", began.elapsed());
}

#[test]
#[ignore = "opens windows on an X11 desktop with a window manager"]
fn a_window_is_followed_as_it_is_covered_minimised_moved_and_closed_live() {
    let desktop = Desktop::open();
    let window = desktop.window([100, 100], [400, 300], true);
    let tracker = SystemExposureTracker::new();
    let watch = tracker.watch(native(window), REGION);
    std::thread::sleep(Duration::from_millis(300));
    expect(&watch, Exposure::Visible, "shown");

    // Over its frame too, and out of the window manager's hands.
    let cover = desktop.window([0, 0], [900, 700], false);
    expect(&watch, Exposure::Covered, "under another window");
    desktop.configure(
        cover,
        ConfigureWindowAux::new().stack_mode(StackMode::BELOW),
    );
    expect(&watch, Exposure::Visible, "raised above it");
    desktop.connection.destroy_window(cover).unwrap();

    // IconicState.
    desktop.ask(window, "WM_CHANGE_STATE", [3, 0, 0, 0, 0]);
    expect(&watch, Exposure::Minimized, "minimised");
    desktop.ask(window, "_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]);
    expect(&watch, Exposure::Visible, "restored");

    // Another virtual desktop, then back.
    desktop.ask(window, "_NET_WM_DESKTOP", [1, 2, 0, 0, 0]);
    expect(&watch, Exposure::Cloaked, "on another desktop");
    desktop.ask(window, "_NET_WM_DESKTOP", [0, 2, 0, 0, 0]);
    expect(&watch, Exposure::Visible, "back");

    // A region that leaves the screen while the window still shows.
    desktop.configure(window, ConfigureWindowAux::new().x(-250).y(100));
    expect(&watch, Exposure::OffScreen, "moved off the screen");
    watch.set_region(ClientRect::new(300, 20, 390, 120));
    expect(&watch, Exposure::Visible, "with a region that shows");

    // Two watches of one window, one ended.
    let second = tracker.watch(native(window), REGION);
    expect(&second, Exposure::OffScreen, "a second region");
    drop(second);

    desktop.connection.destroy_window(window).unwrap();
    desktop.connection.sync();
    expect(&watch, Exposure::Hidden, "closed");
    assert_eq!(
        SystemExposureTracker::check_now(native(window), REGION),
        Exposure::Unknown
    );
    drop(watch);

    // The thread ended with the last watch; another one starts.
    let again = desktop.window([100, 100], [400, 300], true);
    let watch = tracker.watch(native(again), REGION);
    // Until the window manager has put it in a frame.
    std::thread::sleep(Duration::from_millis(300));
    expect(&watch, Exposure::Visible, "another one");
    desktop.connection.unmap_window(again).unwrap();
    desktop.connection.sync();
    expect(&watch, Exposure::Hidden, "not shown");
}

#[test]
#[ignore = "turns the displays of an X11 desktop off, with DPMS 1.2"]
fn displays_turned_off_and_on_are_told_live() {
    let desktop = Desktop::open();
    let window = desktop.window([100, 100], [400, 300], true);
    let tracker = SystemExposureTracker::new();
    let watch = tracker.watch(native(window), REGION);
    std::thread::sleep(Duration::from_millis(300));
    expect(&watch, Exposure::Visible, "shown");
    desktop.connection.dpms_enable().unwrap();
    for level in [DPMSMode::OFF, DPMSMode::STANDBY] {
        desktop.connection.dpms_force_level(level).unwrap();
        desktop.connection.sync();
        expect(&watch, Exposure::DisplayOff, "displays off");
        desktop.connection.dpms_force_level(DPMSMode::ON).unwrap();
        desktop.connection.sync();
        expect(&watch, Exposure::Visible, "displays on");
    }
}

#[test]
#[ignore = "needs an X11 desktop without a compositor"]
fn a_compositor_is_found_by_its_selection_live() {
    let probe = SystemPlatformCapabilities;
    assert_eq!(probe.window_transparency(), Availability::Unavailable);
    // Any program that owns the selection is the compositor.
    let desktop = Desktop::open();
    let owner = desktop.window([0, 0], [10, 10], false);
    let selection = desktop
        .connection
        .intern_atom(false, b"_NET_WM_CM_S0")
        .unwrap()
        .reply()
        .unwrap()
        .atom;
    desktop
        .connection
        .set_selection_owner(owner, selection, x11rb::CURRENT_TIME)
        .unwrap();
    desktop.connection.sync();
    assert_eq!(probe.window_transparency(), Availability::Available);
}

#[test]
#[ignore = "needs an X11 desktop"]
fn the_displays_are_counted_live() {
    let read = Computer::read();
    println!("{read:?}");
    assert!(read.displays.is_some_and(|count| count >= 1));
}
