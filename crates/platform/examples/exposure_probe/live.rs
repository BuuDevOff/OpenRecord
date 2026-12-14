//! The Win32 side of the probe: finding the instance's window, the probe's
//! own covering windows, and the steps.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::ports::exposure::{
    ClientRect, Exposure, ExposureTracker, ExposureWatch, NativeWindow,
};
use openrecord_platform::SystemExposureTracker;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateSolidBrush};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GetClientRect,
    GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PeekMessageW,
    RegisterClassExW, SetWindowPos, ShowWindow, GW_OWNER, HWND_BOTTOM, HWND_TOP, MSG, PM_REMOVE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_MINIMIZE,
    SW_SHOWNOACTIVATE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// How long a step waits for the answer it expects.
const TIMEOUT: Duration = Duration::from_secs(3);
/// How long a step that expects no change watches for one.
const SETTLE: Duration = Duration::from_millis(500);

type Changes = mpsc::Receiver<(Instant, Exposure)>;

pub fn run(pid: u32, cost: bool) -> Result<(), String> {
    // SAFETY: changes this thread's DPI awareness only, so that rectangles
    // of other processes' windows are read in physical pixels.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let app = app_window(pid).ok_or("no visible top-level window of that process")?;
    let (width, height) = client_size(app);
    let region = ClientRect::new(width / 4, height / 4, width * 3 / 4, height * 3 / 4);
    let window = NativeWindow::from_raw(app.0 as isize);
    println!(
        "window client {width}x{height} px, region {}x{} px at ({}, {}) of the client area",
        region.right - region.left,
        region.bottom - region.top,
        region.left,
        region.top
    );
    if cost {
        measure_cost(app, window, region);
        return Ok(());
    }
    transitions(app, window, region);
    Ok(())
}

/// The largest visible, unowned top-level window of `pid`.
fn app_window(pid: u32) -> Option<HWND> {
    struct Search {
        pid: u32,
        best: Option<(i64, HWND)>,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Search below, alive during EnumWindows.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let mut process = 0;
        // SAFETY: plain reads of window state into valid buffers.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            if process != search.pid
                || !IsWindowVisible(window).as_bool()
                || GetWindow(window, GW_OWNER).is_ok()
            {
                return BOOL::from(true);
            }
            let mut rect = RECT::default();
            if GetWindowRect(window, &raw mut rect).is_ok() {
                let area = i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top);
                if search.best.is_none_or(|(best, _)| area > best) {
                    search.best = Some((area, window));
                }
            }
        }
        BOOL::from(true)
    }
    let mut search = Search { pid, best: None };
    // SAFETY: the procedure only writes to `search` during the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
    search.best.map(|(_, window)| window)
}

fn client_size(window: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: a valid RECT to write to.
    let _ = unsafe { GetClientRect(window, &raw mut rect) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

/// `region` of `window`'s client area on the screen.
fn on_screen(window: HWND, region: ClientRect) -> RECT {
    let mut corners = [
        POINT {
            x: region.left,
            y: region.top,
        },
        POINT {
            x: region.right,
            y: region.bottom,
        },
    ];
    for corner in &mut corners {
        // SAFETY: a valid POINT converted in place.
        let _ = unsafe { ClientToScreen(window, corner) };
    }
    RECT {
        left: corners[0].x,
        top: corners[0].y,
        right: corners[1].x,
        bottom: corners[1].y,
    }
}

/// The top-level windows above `window`, and how many of them are visible.
fn above(window: HWND) -> (usize, usize) {
    struct Count {
        target: HWND,
        above: usize,
        visible: usize,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Count below, alive during EnumWindows.
        let count = unsafe { &mut *(data.0 as *mut Count) };
        if window == count.target {
            return BOOL::from(false);
        }
        count.above += 1;
        // SAFETY: reads the state of a window handle.
        if unsafe { IsWindowVisible(window) }.as_bool() {
            count.visible += 1;
        }
        BOOL::from(true)
    }
    let mut count = Count {
        target: window,
        above: 0,
        visible: 0,
    };
    // SAFETY: the procedure only writes to `count` during the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut count) as isize)) };
    (count.above, count.visible)
}

fn set_z(window: HWND, after: HWND) {
    // SAFETY: changes only the Z order of a window this probe may move.
    let _ = unsafe {
        SetWindowPos(
            window,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

fn measure_cost(app: HWND, window: NativeWindow, region: ClientRect) {
    for (placement, after) in [("top", HWND_TOP), ("bottom", HWND_BOTTOM)] {
        set_z(app, after);
        std::thread::sleep(Duration::from_millis(300));
        let (count, visible) = above(app);
        let answer = SystemExposureTracker::check_now(window, region);
        for _ in 0..50 {
            let _ = SystemExposureTracker::check_now(window, region);
        }
        let mut times: Vec<Duration> = (0..2000)
            .map(|_| {
                let start = Instant::now();
                let _ = SystemExposureTracker::check_now(window, region);
                start.elapsed()
            })
            .collect();
        times.sort();
        let at = |q: f64| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            let index = ((times.len() - 1) as f64 * q).round() as usize;
            times[index].as_secs_f64() * 1e6
        };
        println!(
            "instance at the {placement}: {count} top-level windows above it ({visible} visible), answer {answer:?}; one check over 2000: min {:.1} us, median {:.1} us, p99 {:.1} us, max {:.1} us",
            at(0.0),
            at(0.5),
            at(0.99),
            at(1.0)
        );
    }
    set_z(app, HWND_TOP);
}

/// A plain opaque window of this probe, destroyed on drop.
struct Cover(HWND);

impl Cover {
    fn new() -> Self {
        unsafe extern "system" fn procedure(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            // SAFETY: the arguments the procedure was called with.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        // SAFETY: null asks for this executable's module.
        let instance = unsafe { GetModuleHandleW(None) }.expect("module handle");
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(u32::MAX),
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            // SAFETY: a solid brush owned by the class for the process.
            hbrBackground: unsafe { CreateSolidBrush(COLORREF(0x0040_4040)) },
            lpszClassName: w!("OpenRecordExposureProbeCover"),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: a fully initialised class; registering it twice fails
        // harmlessly.
        unsafe { RegisterClassExW(&raw const class) };
        // SAFETY: the class above; the window is destroyed in drop.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("OpenRecordExposureProbeCover"),
                None,
                WS_POPUP,
                0,
                0,
                10,
                10,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }
        .expect("cover window");
        Self(window)
    }

    /// Show it over `rect`, at the top of the Z order or right below
    /// `below`.
    fn place(&self, rect: RECT, below: Option<HWND>) {
        // SAFETY: moves and shows this probe's own window.
        let _ = unsafe {
            SetWindowPos(
                self.0,
                Some(below.unwrap_or(HWND_TOP)),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    fn hide(&self) {
        // SAFETY: hides this probe's own window.
        let _ = unsafe { ShowWindow(self.0, SW_HIDE) };
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        // SAFETY: a window this thread created.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Run the messages of this thread's windows.
fn pump() {
    let mut message = MSG::default();
    // SAFETY: a valid MSG to write to; messages of this thread's windows.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

/// Forward the watch's changes, with the time each one arrived.
fn forward(watch: &ExposureWatch) -> Changes {
    let mut changes = watch.changes();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        while let Some(exposure) = block_on(changes.changed()) {
            if sender.send((Instant::now(), exposure)).is_err() {
                break;
            }
        }
    });
    receiver
}

/// Run `action`, then wait for `expected` (or, when it is the answer
/// already, watch for any change), printing every answer that arrives.
fn step(
    name: &str,
    watch: &ExposureWatch,
    changes: &Changes,
    expected: Exposure,
    action: impl FnOnce(),
) {
    let before = watch.exposure();
    let start = Instant::now();
    action();
    let wait = if before == expected { SETTLE } else { TIMEOUT };
    let mut seen = Vec::new();
    let mut reached = None;
    while start.elapsed() < wait {
        pump();
        if let Ok((at, exposure)) = changes.recv_timeout(Duration::from_millis(1)) {
            let after = at.saturating_duration_since(start);
            seen.push(format!(
                "{exposure:?} at +{:.1} ms",
                after.as_secs_f64() * 1e3
            ));
            if exposure == expected && before != expected {
                reached = Some(after);
                break;
            }
        }
    }
    let outcome = match (before == expected, reached) {
        (true, _) if seen.is_empty() => {
            format!("stayed {expected:?} for {} ms", SETTLE.as_millis())
        }
        (true, _) => format!("expected no change, saw {}", seen.join(", ")),
        (false, Some(after)) => format!(
            "{before:?} -> {expected:?} in {:.1} ms ({})",
            after.as_secs_f64() * 1e3,
            seen.join(", ")
        ),
        (false, None) => format!(
            "NOT reached {expected:?} within {} ms; now {:?} ({})",
            TIMEOUT.as_millis(),
            watch.exposure(),
            seen.join(", ")
        ),
    };
    println!("{name}: {outcome}");
    // Let the next step start from a quiet state, and report any change
    // that came later.
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(150) {
        pump();
        if let Ok((at, exposure)) = changes.recv_timeout(Duration::from_millis(1)) {
            let after = at.saturating_duration_since(start);
            println!(
                "  then {exposure:?} at +{:.1} ms",
                after.as_secs_f64() * 1e3
            );
        }
    }
}

fn grow(rect: RECT, by: i32) -> RECT {
    RECT {
        left: rect.left - by,
        top: rect.top - by,
        right: rect.right + by,
        bottom: rect.bottom + by,
    }
}

fn transitions(app: HWND, window: NativeWindow, region: ClientRect) {
    use Exposure::{Covered, Minimized, Visible};

    let tracker = SystemExposureTracker::new();
    let watch = tracker.watch(window, region);
    let changes = forward(&watch);
    // Start with the instance at the top of the Z order, so that only the
    // probe's windows cover it.
    set_z(app, HWND_TOP);
    std::thread::sleep(Duration::from_millis(300));
    while changes.try_recv().is_ok() {}
    println!("start: {:?}", watch.exposure());
    let probe = |name: &str, expected: Exposure, action: &dyn Fn()| {
        step(name, &watch, &changes, expected, action);
    };
    let screen = on_screen(app, region);
    let width = screen.right - screen.left;
    let (first, second) = (Cover::new(), Cover::new());
    let whole = grow(screen, 20);
    let left_half = RECT {
        right: screen.left + width / 2,
        ..whole
    };
    let right_half = RECT {
        left: screen.left + width / 2,
        ..whole
    };
    let beside = RECT {
        left: screen.right + 10,
        right: screen.right + 60,
        ..screen
    };
    probe("half covered", Visible, &|| first.place(left_half, None));
    probe("fully covered", Covered, &|| first.place(whole, None));
    probe("cover moved away", Visible, &|| first.place(beside, None));
    probe("covered again", Covered, &|| first.place(whole, None));
    probe("cover hidden", Visible, &|| first.hide());
    probe("left half by one window", Visible, &|| {
        first.place(left_half, None);
    });
    probe("right half by a second", Covered, &|| {
        second.place(right_half, None);
    });
    probe("second moved away", Visible, &|| second.place(beside, None));
    second.hide();
    probe("cover below the instance", Visible, &|| {
        first.place(whole, Some(app));
    });
    probe("cover raised, not moved", Covered, &|| {
        set_z(first.0, HWND_TOP);
    });
    println!(
        "  a single check now answers {:?}; the tracker holds {:?}",
        SystemExposureTracker::check_now(window, region),
        watch.exposure()
    );
    probe("cover hidden again", Visible, &|| first.hide());
    probe("instance minimised", Minimized, &|| {
        // SAFETY: minimises the window of the instance under test.
        let _ = unsafe { ShowWindow(app, SW_MINIMIZE) };
    });
    probe("instance restored", Visible, &|| {
        // SAFETY: restores the instance under test without activating it.
        let _ = unsafe { ShowWindow(app, SW_SHOWNOACTIVATE) };
        set_z(app, HWND_TOP);
    });
    drop((first, second));
    drop(watch);
    // The tracker's thread logs its counts as it stops.
    std::thread::sleep(Duration::from_millis(200));
}
