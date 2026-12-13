//! What the UI renders and allocates, measured headless (ADR-0040).
//!
//! The shell runs over in-memory services, with a fake program preview,
//! in a 1440 x 900 GPUI test window: drawn into memory, text laid out by
//! the test platform's no-op text system, nothing on screen. Time is
//! GPUI's fake clock, advanced one display frame (1/60 s) at a time, and
//! each step delivers the frame callbacks that animations wait for, as a
//! display would.
//!
//! The render counters of `openrecord_ui::probe` say which views each
//! scenario rendered. A counting global allocator gives the allocations
//! of each render (through the probe) and of each whole frame. The test
//! prints the table recorded in `docs/benchmarks.md` ("UI rendering");
//! it checks that each scenario did what it says, never the numbers.
//!
//! `cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{
    point, px, size, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};
use openrecord_ui::probe::{self, Allocations, Snapshot, View};
use openrecord_ui::{Shell, Tab, ThemeSettings, UiServices};

struct CountingAllocator;

thread_local! {
    // Const-initialised and without a destructor: reading or writing them
    // never allocates, so the allocator can use them.
    static COUNT: Cell<u64> = const { Cell::new(0) };
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

/// Count one allocation of `size` bytes on this thread. A thread being
/// torn down has no counters left; its allocations are not counted.
fn count(size: usize) {
    let bytes = u64::try_from(size).unwrap_or(u64::MAX);
    let _ = COUNT.try_with(|count| count.set(count.get() + 1));
    let _ = BYTES.try_with(|total| total.set(total.get().saturating_add(bytes)));
}

/// The allocations counted on this thread so far. GPUI's test executor
/// runs every task, foreground and background, on the test thread, so
/// that is every allocation the UI makes.
fn this_thread() -> Allocations {
    Allocations {
        count: COUNT.try_with(Cell::get).unwrap_or(0),
        bytes: BYTES.try_with(Cell::get).unwrap_or(0),
    }
}

// SAFETY: every method forwards to the system allocator with the same
// arguments, so its contract is the system allocator's. Counting only
// touches const thread-locals, which never allocate.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: forwarded unchanged; the caller upholds the contract.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which got it from
        // `System` with the same layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // A reallocation asks for a new block, as an allocation does.
        count(new_size);
        // SAFETY: `ptr` came from `System` with `layout`; the caller
        // upholds `realloc`'s contract for `new_size`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

/// The window, in logical pixels.
const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
/// Frames timed for the frame-time line, after the warm-up.
const TIMED_FRAMES: usize = 200;
const WARM_UP_FRAMES: usize = 20;

/// A program preview that draws nothing until it is switched on, then
/// runs and hands out whatever frame the test published last.
#[derive(Default)]
struct FakePreview {
    state: Mutex<FakeState>,
}

#[derive(Default)]
struct FakeState {
    /// Whether `start` runs the preview.
    on: bool,
    running: bool,
    frame: Option<Arc<PreviewFrame>>,
}

impl FakePreview {
    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn switch_on(&self) {
        self.state().on = true;
    }

    /// Publish a 16 x 9 frame numbered `sequence`.
    fn publish(&self, sequence: u64) {
        let bgra: Arc<[u8]> = vec![0x40; 16 * 9 * 4].into();
        self.state().frame = Some(Arc::new(PreviewFrame {
            width: 16,
            height: 9,
            bgra,
            sequence,
        }));
    }
}

impl ProgramPreview for FakePreview {
    fn status(&self) -> PreviewStatus {
        if self.state().running {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        } else {
            PreviewStatus::Stopped
        }
    }

    fn start(&self, _width: u32, _height: u32) {
        let mut state = self.state();
        state.running = state.on;
    }

    fn stop(&self) {
        self.state().running = false;
    }

    fn latest(&self) -> Option<Arc<PreviewFrame>> {
        let state = self.state();
        state.frame.clone().filter(|_| state.running)
    }
}

/// Let `count` display frames go by: the fake clock moves one frame, the
/// tasks due by then run, then the frame callbacks run (animations ask
/// for their next step there) and the window redraws if anything changed.
fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// What `act` made the views render.
fn measure(cx: &mut VisualTestContext, act: impl FnOnce(&mut VisualTestContext)) -> Snapshot {
    let start = Snapshot::now();
    act(cx);
    Snapshot::now().since(&start)
}

/// `count` as an `f32`, for the few small counts of the layout maths.
fn small(count: usize) -> f32 {
    f32::from(u16::try_from(count).expect("a small count"))
}

/// The centre of the title-bar tab `tab`. The title bar puts the tabs at
/// its right end, before the window buttons on Windows (three of 46 px
/// after a 12 px gap) and before a 16 px margin elsewhere. A tab is its
/// label between 12 px of padding on each side, 4 px from the next; the
/// test text system advances every character by 0.6 em, 7.8 px at the
/// 13 px body size. The window has a 1 px border.
fn tab_centre(tab: Tab) -> Point<Pixels> {
    let width = |tab: Tab| small(tab.label().chars().count()) * 0.6 * 13.0 + 2.0 * 12.0;
    let right_room = if cfg!(target_os = "windows") {
        3.0 * 46.0 + 12.0
    } else {
        16.0
    };
    let mut right = WIDTH - 1.0 - right_room;
    for later in Tab::ALL[tab.index() + 1..].iter().rev() {
        right -= width(*later) + 4.0;
    }
    point(px(right - width(tab) / 2.0), px(30.0))
}

/// The centre of row `index` of the Settings category rail: under the
/// 44 px title bar, the 8 px top padding of the tab area, the rail's 1 px
/// border and 8 px padding, rows of 32 px 2 px apart; the rail is 208 px
/// wide after the tab area's 16 px side padding.
fn settings_row_centre(index: usize) -> Point<Pixels> {
    let top = 1.0 + 44.0 + 8.0 + 1.0 + 8.0;
    point(
        px(1.0 + 16.0 + 104.0),
        px(top + small(index) * (32.0 + 2.0) + 16.0),
    )
}

/// One point of a zig-zag over the scenes and sources rail on the left
/// of Production (232 px wide, under the title bar). The points come
/// from these layout figures only; no hit test confirms what is under
/// each one.
fn left_rail_point(step: usize) -> Point<Pixels> {
    let column = small(step % 10);
    let row = small(step / 10);
    point(px(1.0 + 16.0 + 12.0 + column * 20.0), px(70.0 + row * 45.0))
}

/// One row of the render table: `label`, then one cell per view.
fn row(label: &str, cell: impl Fn(View) -> String) -> String {
    View::ALL
        .iter()
        .fold(format!("{label:<44}"), |mut line, view| {
            let _ = write!(line, " {:>14}", cell(*view));
            line
        })
}

/// The renders of each view in `counted`, as a table row.
fn renders(label: &str, counted: &Snapshot) -> String {
    row(label, |view| counted.renders(view).to_string())
}

/// `total / parts` with one decimal, in whole-number arithmetic.
fn per(total: u64, parts: u64) -> String {
    if parts == 0 {
        return "-".to_owned();
    }
    let tenths = (total * 10 + parts / 2) / parts;
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The `percent` percentile of `sorted`, by the nearest rank.
fn percentile<T: Copy>(sorted: &[T], percent: usize) -> T {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted[rank - 1]
}

/// The five scenarios, in order, as rows of the render table. Each one
/// checks that it did what it says.
fn scenarios(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    preview: &FakePreview,
) -> Vec<String> {
    let mut table = Vec::new();

    // (a) Nothing happens for 2 s; the preview is stopped.
    let idle = measure(cx, |cx| frames(cx, 120));
    table.push(renders("(a) 2 s idle, preview stopped", &idle));

    // (b) The preview runs; one new frame arrives.
    preview.switch_on();
    preview.publish(1);
    frames(cx, 60);
    let frame = measure(cx, |cx| {
        preview.publish(2);
        frames(cx, 6);
    });
    assert!(
        frame.renders(View::PreviewStage) >= 1,
        "the stage drew the new preview frame"
    );
    table.push(renders("(b) one preview frame (+100 ms)", &frame));

    // (c) The pointer crosses the left rail, a frame between moves.
    let hover = measure(cx, |cx| {
        for step in 0..100 {
            cx.simulate_mouse_move(left_rail_point(step), None, Modifiers::none());
            frames(cx, 1);
        }
    });
    table.push(renders("(c) 100 pointer moves over the left rail", &hover));

    // (d) Production to Settings, until its animations end.
    let switch = measure(cx, |cx| {
        cx.simulate_click(tab_centre(Tab::Settings), Modifiers::none());
        frames(cx, 60);
    });
    assert!(
        switch.renders(View::SettingsView) >= 1,
        "the click on the Settings tab opened Settings"
    );
    table.push(renders("(d) Production -> Settings (+1 s)", &switch));

    // (e) One step of the window opacity slider by keyboard. Setup: open
    // Appearance from the rail, which takes the focus, then Tab past the
    // two theme cards to the first slider.
    cx.simulate_click(settings_row_centre(1), Modifiers::none());
    frames(cx, 60);
    cx.simulate_keystrokes("tab tab tab");
    frames(cx, 60);
    let opacity =
        |cx: &VisualTestContext| shell.read_with(cx, |shell, _| shell.settings().window_opacity);
    let before = opacity(cx);
    let step = measure(cx, |cx| {
        cx.simulate_keystrokes("right");
        frames(cx, 60);
    });
    assert_eq!(
        opacity(cx),
        before.stepped(1),
        "the Right key moved the opacity slider one step"
    );
    table.push(renders("(e) one slider key step (+1 s)", &step));
    table
}

/// What drawing the Production tab costs, frame by frame.
struct FrameCosts {
    /// The renders of the timed frames and their allocations.
    counted: Snapshot,
    /// Wall-clock time of each frame, sorted.
    times: Vec<Duration>,
    /// Allocations made by each frame, sorted.
    allocations: Vec<u64>,
    /// Bytes those allocations asked for, sorted.
    bytes: Vec<u64>,
}

/// Draw Production [`TIMED_FRAMES`] times, each frame started by a change
/// of the shell, after [`WARM_UP_FRAMES`] untimed ones.
fn frame_costs(cx: &mut VisualTestContext, shell: &Entity<Shell>) -> FrameCosts {
    cx.simulate_click(tab_centre(Tab::Production), Modifiers::none());
    frames(cx, 60);
    for _ in 0..WARM_UP_FRAMES {
        shell.update(cx, |_, cx| cx.notify());
    }
    let mut costs = FrameCosts {
        counted: Snapshot::default(),
        times: Vec::with_capacity(TIMED_FRAMES),
        allocations: Vec::with_capacity(TIMED_FRAMES),
        bytes: Vec::with_capacity(TIMED_FRAMES),
    };
    costs.counted = measure(cx, |cx| {
        for _ in 0..TIMED_FRAMES {
            let start = this_thread();
            let started = Instant::now();
            shell.update(cx, |_, cx| cx.notify());
            costs.times.push(started.elapsed());
            let end = this_thread();
            costs.allocations.push(end.count - start.count);
            costs.bytes.push(end.bytes - start.bytes);
        }
    });
    assert_eq!(
        costs.counted.renders(View::Shell),
        u64::try_from(TIMED_FRAMES).expect("a small count"),
        "every change of the shell drew one frame"
    );
    assert_eq!(
        costs.counted.renders(View::SettingsView),
        0,
        "the click on the Production tab left Settings"
    );
    costs.times.sort_unstable();
    costs.allocations.sort_unstable();
    costs.bytes.sort_unstable();
    costs
}

fn print(table: &[String], costs: &FrameCosts) {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!();
    println!(
        "UI render cost: GPUI test window {WIDTH} x {HEIGHT}, NoopTextSystem, \
         simulated 60 Hz frames, {build} build"
    );
    println!("{}", row("renders per view", |view| view.name().to_owned()));
    for line in table {
        println!("{line}");
    }
    println!(
        "allocations inside render() (element tree only: no layout, paint or child views), \
         mean of {TIMED_FRAMES} frames on Production:"
    );
    for view in [View::Shell, View::ProductionView] {
        let made = costs.counted.allocations(view);
        let measured = costs.counted.measured(view);
        println!(
            "  {:<14} {} allocations, {} bytes per render",
            view.name(),
            per(made.count, measured),
            per(made.bytes, measured)
        );
    }
    println!(
        "allocations per frame (whole window), median of {TIMED_FRAMES}: \
         {} allocations, {} bytes",
        percentile(&costs.allocations, 50),
        percentile(&costs.bytes, 50)
    );
    let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
    println!(
        "frame time over {TIMED_FRAMES} frames (layout + element tree only, NoopTextSystem): \
         median {:.3} ms, p95 {:.3} ms",
        ms(percentile(&costs.times, 50)),
        ms(percentile(&costs.times, 95))
    );
}

#[test]
fn ui_render_cost_baseline() {
    assert!(
        probe::set_allocation_meter(this_thread),
        "the allocation meter is installed once, by this test"
    );
    let preview = Arc::new(FakePreview::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |_, cx| {
        Shell::new(ThemeSettings::default(), cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    // Let the opening animations end.
    frames(&mut cx, 60);

    let table = scenarios(&mut cx, &shell, &preview);
    let costs = frame_costs(&mut cx, &shell);
    print(&table, &costs);
    app.quit();
}
