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
//! of each render (through the probe) and of each whole frame; the frame
//! callbacks delivered say how long animations kept asking for frames.
//! The test prints the table recorded in `docs/benchmarks.md` ("UI
//! rendering"); it checks that each scenario did what it says, never the
//! numbers.
//!
//! `cargo test -p openrecord-tests --test ui_render_cost -- --nocapture`

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{
    point, px, size, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::program::{
    DrawnFrame, PreviewFrame, PreviewStatus, ProgramPreview,
};
use openrecord_application::ports::workspace::WorkspaceStore;
use openrecord_domain::canvas::Size as CanvasSize;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::SceneCollection;
use openrecord_ui::probe::{self, Allocations, Snapshot, View};
use openrecord_ui::{Percent, Shell, Tab, ThemeSettings, UiServices};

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
    /// What every frame is drawn from, made once so that reading a frame
    /// allocates nothing, as with the real preview.
    drawn_from: Option<DrawnFrom>,
}

/// The scenes a frame was drawn from and the size of each source drawn.
type DrawnFrom = (Arc<SceneCollection>, Arc<HashMap<SourceId, CanvasSize>>);

impl FakePreview {
    fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn switch_on(&self) {
        let collection = SceneCollection::empty("Render cost").expect("a valid name");
        let mut state = self.state();
        state.on = true;
        state.drawn_from = Some((Arc::new(collection), Arc::default()));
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

    /// The stage reads the frame with what it was drawn from (ADR-0029):
    /// no scene here, so no outline.
    fn drawn(&self) -> Option<DrawnFrame> {
        let state = self.state();
        let frame = state.frame.clone().filter(|_| state.running)?;
        let (collection, sizes) = state.drawn_from.clone()?;
        Some(DrawnFrame {
            frame,
            collection,
            scene: None,
            sizes,
            revision: 0,
        })
    }
}

/// Let `count` display frames go by: the fake clock moves one frame, the
/// tasks due by then run, then the frame callbacks run (animations ask
/// for their next step there) and the window redraws if anything changed.
/// Returns how many frame callbacks ran: one per view that asked for the
/// next frame, as a running animation does.
fn frames(cx: &mut VisualTestContext, count: u32) -> usize {
    let mut callbacks = 0;
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        callbacks += cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
    callbacks
}

/// What `act` made the views render.
fn measure(cx: &mut VisualTestContext, act: impl FnOnce(&mut VisualTestContext)) -> Snapshot {
    let start = Snapshot::now();
    act(cx);
    Snapshot::now().since(&start)
}

/// Every allocation `act` made on this thread, which is every allocation
/// of the UI (see [`this_thread`]).
fn allocations(
    cx: &mut VisualTestContext,
    act: impl FnOnce(&mut VisualTestContext),
) -> Allocations {
    let start = this_thread();
    act(cx);
    let end = this_thread();
    Allocations {
        count: end.count - start.count,
        bytes: end.bytes - start.bytes,
    }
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
    // Under the search field of ADR-0208: 34 px high, then an 8 px gap.
    let top = 1.0 + 44.0 + 8.0 + 1.0 + 8.0 + 34.0 + 8.0;
    point(
        px(1.0 + 16.0 + 104.0),
        px(top + small(index) * (32.0 + 2.0) + 16.0),
    )
}

/// One point of a zig-zag over the scenes and sources rail on the left
/// of Production (232 px wide by default, under the title bar). The
/// points come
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

/// What the Appearance page of Settings costs: the slider by keyboard and
/// by pointer, renders of the page, and the animation frames asked for.
#[derive(Default)]
struct AppearanceCosts {
    /// Every allocation of one slider key step and the second after it.
    key_step: Allocations,
    /// Frame callbacks during that second.
    key_step_callbacks: usize,
    /// Frame callbacks in the second after that, the springs settled.
    settled_callbacks: usize,
    /// Frame callbacks in the second after a key step with reduce motion.
    reduced_callbacks: usize,
    /// Renders of [`PAGE_RENDERS`] redraws of the page, with their
    /// allocations.
    page: Snapshot,
    /// Renders during [`DRAG_STEPS`] steps of a pointer drag.
    drag: Snapshot,
    /// Frame callbacks during the drag and the second after it.
    drag_callbacks: usize,
    /// Every allocation of scenario (b): one preview frame and 100 ms.
    preview_frame: Allocations,
    /// The renders of scenario (b), with their allocations.
    preview_renders: Snapshot,
}

/// Moves of the splitter drag, one frame apart: 2 s.
const SPLITTER_STEPS: u16 = 120;

/// What a drag of the left splitter costs.
struct SplitterCosts {
    /// Renders during the drag.
    drag: Snapshot,
    /// Saves of the workspace during the drag and 400 ms after it.
    saves: u64,
}

/// Drag the left splitter 20 px to the left over 2 s, one move a frame,
/// then wait for the delayed save.
fn splitter_drag(cx: &mut VisualTestContext, store: &InMemoryWorkspaceStore) -> SplitterCosts {
    let bar = cx
        .debug_bounds("splitter-left")
        .expect("the left splitter is drawn");
    let from = bar.center();
    let saved = store.saves();
    let drag = measure(cx, |cx| {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        for step in 1..=SPLITTER_STEPS {
            let x = from.x - px(f32::from(step) / 6.0);
            cx.simulate_mouse_move(point(x, from.y), MouseButton::Left, Modifiers::none());
            frames(cx, 1);
        }
        cx.simulate_mouse_up(
            point(from.x - px(20.0), from.y),
            MouseButton::Left,
            Modifiers::none(),
        );
        frames(cx, 1);
    });
    // The save waits for 400 ms without a change.
    frames(cx, 30);
    let moved = cx
        .debug_bounds("splitter-left")
        .expect("the left splitter is drawn");
    assert!(
        (f32::from(bar.origin.x - moved.origin.x) - 20.0).abs() < 0.5,
        "the drag moved the splitter 20 px"
    );
    SplitterCosts {
        drag,
        saves: store.saves() - saved,
    }
}

/// Redraws of the Appearance page measured for its allocations.
const PAGE_RENDERS: u64 = 50;
/// Pointer moves of the slider drag, one frame apart.
const DRAG_STEPS: u16 = 20;

/// The six scenarios, in order, as rows of the render table, and what
/// the Appearance page costs. Each one checks that it did what it says.
fn scenarios(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    preview: &FakePreview,
) -> (Vec<String>, AppearanceCosts) {
    let mut table = Vec::new();
    let mut appearance = AppearanceCosts::default();

    // (a) Nothing happens for 2 s; the preview is stopped.
    let idle = measure(cx, |cx| {
        frames(cx, 120);
    });
    table.push(renders("(a) 2 s idle, preview stopped", &idle));

    // (b) The preview runs; one new frame arrives.
    preview.switch_on();
    preview.publish(1);
    frames(cx, 60);
    let mut frame = Snapshot::default();
    appearance.preview_frame = allocations(cx, |cx| {
        frame = measure(cx, |cx| {
            preview.publish(2);
            frames(cx, 6);
        });
    });
    assert!(
        frame.renders(View::PreviewStage) >= 1,
        "the stage drew the new preview frame"
    );
    // The scenes rail is drawn from its cache (ADR-0041).
    assert_eq!(
        frame.renders(View::ScenesRail),
        0,
        "a preview frame rendered the scenes rail"
    );
    table.push(renders("(b) one preview frame (+100 ms)", &frame));
    appearance.preview_renders = frame;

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
    // Appearance from the rail, then click the slider where its thumb is,
    // which gives it the focus and changes nothing.
    cx.simulate_click(settings_row_centre(1), Modifiers::none());
    frames(cx, 60);
    let before = opacity(cx, shell);
    let at = opacity_point(cx, f32::from(before.get()));
    cx.simulate_click(at, Modifiers::none());
    frames(cx, 60);
    assert_eq!(opacity(cx, shell), before, "the click left the opacity");
    let mut step = Snapshot::default();
    appearance.key_step = allocations(cx, |cx| {
        step = measure(cx, |cx| {
            cx.simulate_keystrokes("right");
            appearance.key_step_callbacks = frames(cx, 60);
        });
    });
    assert_eq!(
        opacity(cx, shell),
        before.stepped(1),
        "the Right key moved the opacity slider one step"
    );
    table.push(renders("(e) one slider key step (+1 s)", &step));
    appearance.settled_callbacks = frames(cx, 60);
    appearance_page(cx, shell, &mut appearance);

    // (f) A pointer drag of the opacity slider, one frame per move.
    appearance.drag = drag_opacity(cx, shell, &mut appearance.drag_callbacks);
    table.push(renders(
        "(f) 20 slider drag steps, one frame apart",
        &appearance.drag,
    ));
    (table, appearance)
}

/// The window opacity the shell holds.
fn opacity(cx: &VisualTestContext, shell: &Entity<Shell>) -> Percent {
    shell.read_with(cx, |shell, _| shell.settings().window_opacity)
}

/// The Appearance page redrawn with nothing changed, then one key step
/// of the focused opacity slider with reduce motion.
fn appearance_page(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    appearance: &mut AppearanceCosts,
) {
    appearance.page = measure(cx, |cx| {
        for _ in 0..PAGE_RENDERS {
            shell.update(cx, |_, cx| cx.notify());
        }
    });
    assert_eq!(
        appearance.page.renders(View::SettingsView),
        PAGE_RENDERS,
        "every redraw of the shell drew the Appearance page"
    );

    // The same key step with reduce motion: the thumb jumps.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frames(cx, 60);
    let before = opacity(cx, shell);
    cx.simulate_keystrokes("right");
    appearance.reduced_callbacks = frames(cx, 60);
    assert_eq!(
        opacity(cx, shell),
        before.stepped(1),
        "the step with reduce motion"
    );
    cx.update(|_, cx| cx.set_reduce_motion(false));
    frames(cx, 60);
}

/// Where the thumb of the opacity slider is at `percent`.
fn opacity_point(cx: &mut VisualTestContext, percent: f32) -> Point<Pixels> {
    let band = cx
        .debug_bounds("opacity")
        .expect("the opacity slider is on screen");
    // The rail is inset by half the 18 px thumb at each end of the band.
    let half_thumb = 9.0;
    let rail = f32::from(band.size.width) - 2.0 * half_thumb;
    point(
        band.origin.x + px(half_thumb + rail * percent / 100.0),
        band.center().y,
    )
}

/// Drag the opacity slider down [`DRAG_STEPS`] percents, one frame per
/// move, and count the renders of the moves. The frame callbacks of the
/// drag and of the second after it are added to `callbacks`.
fn drag_opacity(
    cx: &mut VisualTestContext,
    shell: &Entity<Shell>,
    callbacks: &mut usize,
) -> Snapshot {
    let start = opacity(cx, shell).get();
    let left = gpui::MouseButton::Left;
    let at = opacity_point(cx, f32::from(start));
    cx.simulate_mouse_down(at, left, Modifiers::none());
    // The first move, one percent up, starts the drag.
    let at = opacity_point(cx, f32::from(start) + 1.0);
    cx.simulate_mouse_move(at, left, Modifiers::none());
    frames(cx, 60);
    let end = f32::from(start) + 1.0 - f32::from(DRAG_STEPS);
    let drag = measure(cx, |cx| {
        for step in 1..=DRAG_STEPS {
            let percent = f32::from(start) + 1.0 - f32::from(step);
            let at = opacity_point(cx, percent);
            cx.simulate_mouse_move(at, left, Modifiers::none());
            *callbacks += frames(cx, 1);
        }
    });
    let at = opacity_point(cx, end);
    cx.simulate_mouse_up(at, left, Modifiers::none());
    *callbacks += frames(cx, 60);
    let expected = u8::try_from(DRAG_STEPS)
        .ok()
        .and_then(|steps| (start + 1).checked_sub(steps))
        .expect("the drag stays above 0 %");
    assert_eq!(
        opacity(cx, shell),
        Percent::new(expected),
        "the drag left the opacity under the pointer"
    );
    drag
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

fn print_workspace(appearance: &AppearanceCosts, splitter: &SplitterCosts) {
    let frame = &appearance.preview_renders;
    let made = |view: View| {
        let made = frame.allocations(view);
        format!(
            "{} {} allocations, {} bytes",
            view.name(),
            made.count,
            made.bytes
        )
    };
    println!(
        "one preview frame (+100 ms), renders: ScenesRail {}; inside render(): {}, {}; \
         whole window: {} allocations, {} bytes",
        frame.renders(View::ScenesRail),
        made(View::Shell),
        made(View::ProductionView),
        appearance.preview_frame.count,
        appearance.preview_frame.bytes
    );
    let steps = u64::from(SPLITTER_STEPS);
    let per_step = View::ALL
        .iter()
        .map(|view| {
            format!(
                "{} {}",
                view.name(),
                per(splitter.drag.renders(*view), steps)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    println!("splitter drag ({SPLITTER_STEPS} moves over 2 s), renders per move: {per_step}");
    println!(
        "  workspace saves during the drag and 400 ms after: {}",
        splitter.saves
    );
}

fn print(table: &[String], appearance: &AppearanceCosts, costs: &FrameCosts) {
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
    let page = appearance.page.allocations(View::SettingsView);
    let measured = appearance.page.measured(View::SettingsView);
    println!(
        "Appearance page: SettingsView render() {} allocations, {} bytes per render \
         (mean of {PAGE_RENDERS})",
        per(page.count, measured),
        per(page.bytes, measured)
    );
    println!(
        "  one slider key step (+1 s), whole window: {} allocations, {} bytes; \
         {} frame callbacks",
        appearance.key_step.count, appearance.key_step.bytes, appearance.key_step_callbacks
    );
    println!(
        "  frame callbacks in the next 1 s (springs settled): {}; \
         in 1 s after a key step with reduce motion: {}",
        appearance.settled_callbacks, appearance.reduced_callbacks
    );
    let steps = u64::from(DRAG_STEPS);
    let per_step = View::ALL
        .iter()
        .map(|view| {
            format!(
                "{} {}",
                view.name(),
                per(appearance.drag.renders(*view), steps)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    println!("  slider drag, renders per step: {per_step}");
    println!(
        "  frame callbacks during the drag and 1 s after: {}",
        appearance.drag_callbacks
    );
}

#[test]
fn ui_render_cost_baseline() {
    assert!(
        probe::set_allocation_meter(this_thread),
        "the allocation meter is installed once, by this test"
    );
    let preview = Arc::new(FakePreview::default());
    let store = Arc::new(InMemoryWorkspaceStore::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preview: Arc::clone(&preview) as Arc<dyn ProgramPreview>,
        workspace: Arc::clone(&store) as Arc<dyn WorkspaceStore>,
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    // Let the opening animations end.
    frames(&mut cx, 60);

    let (table, appearance) = scenarios(&mut cx, &shell, &preview);
    let costs = frame_costs(&mut cx, &shell);
    let splitter = splitter_drag(&mut cx, &store);
    print(&table, &appearance, &costs);
    print_workspace(&appearance, &splitter);
    app.quit();
}
