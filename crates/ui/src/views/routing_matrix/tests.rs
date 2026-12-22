//! The routing matrix in a headless window (ADR-0040): the view over an
//! in-memory audio routing, drawn into memory, nothing on screen, no
//! audio device.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    point, px, size, Bounds, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, Pixels,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, InputKind, NodeRef, RoutingCommand, RoutingDocument,
};

use super::grid::{self, Cell, CELL_HEIGHT, CELL_WIDTH};
use super::RoutingMatrixView;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::SettingsCategory;
use crate::views::SettingsView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    view: Entity<RoutingMatrixView>,
    routing: Arc<AudioRoutingService>,
}

/// `document` with `inputs` sources in all and `tracks` tracks in all.
fn sized(inputs: usize, tracks: usize) -> RoutingDocument {
    let mut document = default_document();
    while document.inputs.len() < inputs {
        let name = format!("Source {}", document.inputs.len() + 1);
        let add = document.add_input_command(name, InputKind::DefaultCapture);
        add.apply(&mut document).expect("an input");
    }
    while document.tracks.len() < tracks {
        let name = format!("Track {}", document.tracks.len() + 1);
        let add = document.add_track_command(name);
        add.apply(&mut document).expect("a track");
    }
    document
}

fn services(routing: Option<Arc<AudioRoutingService>>) -> UiServices {
    let audio = match routing {
        Some(routing) => AudioServices {
            routing: Some(routing),
            ..AudioServices::unavailable("")
        },
        None => AudioServices::unavailable("Audio is not available in this test."),
    };
    UiServices {
        audio,
        ..UiServices::in_memory()
    }
}

fn open_in(document: RoutingDocument, width: f32, height: f32) -> Rig {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = Arc::new(
        AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let mut app = TestAppContext::single();
    app.set_global(services(Some(Arc::clone(&routing))));
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| {
        RoutingMatrixView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 3);
    Rig { cx, view, routing }
}

fn open(document: RoutingDocument) -> Rig {
    open_in(document, 1440.0, 900.0)
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn key_down(cx: &mut VisualTestContext, key: &'static str, held: bool) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
        is_held: held,
        prefer_character_input: false,
    });
}

/// Press and release `key`, then draw.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    key_down(cx, key, false);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    frames(cx, 1);
}

fn focus(rig: &mut Rig) {
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        let focus = view.read_with(cx, |view, _| view.focus.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
}

fn cursor(rig: &Rig) -> Cell {
    rig.view.read_with(&rig.cx, |view, _| view.cursor)
}

/// The bounds of the element drawn under `selector`, if it was drawn.
fn bounds(rig: &mut Rig, selector: String) -> Option<Bounds<Pixels>> {
    // The test context looks selectors up by static string.
    let selector: &'static str = Box::leak(selector.into_boxed_str());
    rig.cx.debug_bounds(selector)
}

fn cell_bounds(rig: &mut Rig, row: usize, column: usize) -> Option<Bounds<Pixels>> {
    bounds(rig, format!("matrix-cell-{row}-{column}"))
}

/// The gain of the direct connection from input `row` to track
/// `column` of the applied routing, if they are connected.
fn direct_gain(rig: &Rig, row: usize, column: usize) -> Option<f32> {
    let document = rig.routing.document();
    let from = NodeRef::Input(document.inputs[row].id);
    let to = NodeRef::Track(document.tracks[column].id);
    document
        .connections
        .iter()
        .find(|c| c.from == from && c.to == to)
        .map(|c| c.gain)
}

fn db(gain: f32) -> f32 {
    grid::gain_to_db(gain).unwrap_or(f32::NEG_INFINITY)
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    let tolerance = px(0.5);
    inner.left() >= outer.left() - tolerance
        && inner.top() >= outer.top() - tolerance
        && inner.right() <= outer.right() + tolerance
        && inner.bottom() <= outer.bottom() + tolerance
}

#[test]
fn the_default_routing_shows_one_source_by_six_tracks_and_the_master_path() {
    let mut rig = open(default_document());
    let (rows, columns, first) = rig.view.read_with(&rig.cx, |view, _| {
        (
            view.grid.rows.len(),
            view.grid.columns.len(),
            view.grid.cell(Cell::default()).cloned(),
        )
    });
    assert_eq!((rows, columns), (1, 6));
    let first = first.expect("a first crosspoint");
    assert!(
        !first.on,
        "Desktop Audio reaches Track 1 through a bus only"
    );
    assert_eq!(first.via.as_ref(), "Master");
    for column in 0..6 {
        assert!(
            cell_bounds(&mut rig, 0, column).is_some(),
            "column {column}"
        );
        assert!(bounds(&mut rig, format!("matrix-column-{column}")).is_some());
    }
    assert!(bounds(&mut rig, "matrix-row-0".to_owned()).is_some());
}

#[test]
fn clicking_a_crosspoint_connects_it_and_each_click_is_one_undo_step() {
    let mut rig = open(default_document());
    let at = cell_bounds(&mut rig, 0, 2)
        .expect("the crosspoint")
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 2), Some(1.0), "connected at unity");
    assert_eq!(cursor(&rig), Cell { row: 0, column: 2 });
    let on = rig.view.read_with(&rig.cx, |view, _| {
        view.grid.cell(Cell { row: 0, column: 2 }).map(|c| c.on)
    });
    assert_eq!(on, Some(true));

    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 2), None, "disconnected");

    // The click focused the grid: its keys undo and redo.
    press(&mut rig.cx, "ctrl-z");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 2), Some(1.0));
    press(&mut rig.cx, "ctrl-z");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 2), None);
    assert!(!rig.routing.can_undo());
    press(&mut rig.cx, "ctrl-y");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 2), Some(1.0));
    let on = rig.view.read_with(&rig.cx, |view, _| {
        view.grid.cell(Cell { row: 0, column: 2 }).map(|c| c.on)
    });
    assert_eq!(on, Some(true), "the grid shows the redone connection");
}

#[test]
fn the_keyboard_moves_connects_and_steps_the_gain_with_one_undo_step_per_held_key() {
    let mut rig = open(sized(3, 6));
    focus(&mut rig);
    press(&mut rig.cx, "right");
    press(&mut rig.cx, "right");
    press(&mut rig.cx, "down");
    assert_eq!(cursor(&rig), Cell { row: 1, column: 2 });
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 1, 2), Some(1.0));

    // A press, then the key held: -5 dB, one gesture.
    key_down(&mut rig.cx, "-", false);
    for _ in 0..4 {
        key_down(&mut rig.cx, "-", true);
    }
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("-").expect("a keystroke"),
    });
    frames(&mut rig.cx, 2);
    let gain = direct_gain(&rig, 1, 2).expect("still connected");
    assert!((db(gain) + 5.0).abs() < 1e-3, "{} dB", db(gain));
    let said = rig.view.read_with(&rig.cx, |view, _| {
        view.grid
            .cell(Cell { row: 1, column: 2 })
            .map(|c| grid::gain_text(c.gain))
    });
    assert_eq!(said.as_deref(), Some("-5.0 dB"));

    // + up a step, 0 back to unity: each its own step.
    press(&mut rig.cx, "=");
    frames(&mut rig.cx, 2);
    assert!((db(direct_gain(&rig, 1, 2).unwrap()) + 4.0).abs() < 1e-3);
    press(&mut rig.cx, "0");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 1, 2), Some(1.0));

    // Undo: unity → -4 → -5 → unity (the held key was one step) → off.
    let mut seen = Vec::new();
    for _ in 0..4 {
        press(&mut rig.cx, "ctrl-z");
        frames(&mut rig.cx, 2);
        seen.push(direct_gain(&rig, 1, 2).map(|g| db(g).round()));
    }
    assert_eq!(seen, [Some(-4.0), Some(-5.0), Some(0.0), None]);
    assert!(!rig.routing.can_undo());

    // A crosspoint that is off has no gain to change.
    press(&mut rig.cx, "-");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 1, 2), None);
    assert!(!rig.routing.can_undo());
}

#[test]
fn the_gain_buttons_change_the_cursor_crosspoint() {
    let mut rig = open(default_document());
    focus(&mut rig);
    press(&mut rig.cx, "right");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    let down = bounds(&mut rig, "matrix-gain-down".to_owned()).expect("the button");
    rig.cx.simulate_click(down.center(), Modifiers::none());
    frames(&mut rig.cx, 2);
    rig.cx.simulate_click(down.center(), Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((db(direct_gain(&rig, 0, 1).unwrap()) + 2.0).abs() < 1e-3);
    let unity = bounds(&mut rig, "matrix-gain-unity".to_owned()).expect("the button");
    rig.cx.simulate_click(unity.center(), Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 1), Some(1.0));
}

#[test]
fn a_large_matrix_scrolls_inside_its_bounds_with_its_headers_held_in_place() {
    // 32 sources by 16 tracks in a window narrower than the grid.
    let mut rig = open_in(sized(32, 16), 1000.0, 700.0);
    let window = Bounds::new(point(px(0.0), px(0.0)), size(px(1000.0), px(700.0)));
    let frame = bounds(&mut rig, "matrix-grid".to_owned()).expect("the grid");
    assert!(inside(frame, window), "{frame:?}");
    let body = bounds(&mut rig, "matrix-body".to_owned()).expect("the body");
    assert!(inside(body, frame));
    assert!((f32::from(body.size.height) - grid::MAX_BODY_HEIGHT).abs() < 1.0);

    // Only what shows is built: ten rows, the columns the window spans.
    let built = |rig: &mut Rig| {
        let mut built = 0;
        for row in 0..32 {
            for column in 0..16 {
                if cell_bounds(rig, row, column).is_some() {
                    built += 1;
                }
            }
        }
        built
    };
    let first = built(&mut rig);
    assert!(first > 0 && first <= 11 * 16, "{first} crosspoints built");
    assert!(cell_bounds(&mut rig, 31, 15).is_none());

    // Ctrl+End: the last crosspoint comes into view, whole.
    focus(&mut rig);
    let column_top = bounds(&mut rig, "matrix-column-15".to_owned()).map(|b| b.top());
    let row_left = bounds(&mut rig, "matrix-row-0".to_owned()).map(|b| b.left());
    press(&mut rig.cx, "ctrl-end");
    assert_eq!(
        cursor(&rig),
        Cell {
            row: 31,
            column: 15
        }
    );
    let last = cell_bounds(&mut rig, 31, 15).expect("the last crosspoint is drawn");
    let body = bounds(&mut rig, "matrix-body".to_owned()).expect("the body");
    assert!(inside(last, body), "{last:?} in {body:?}");
    assert!(cell_bounds(&mut rig, 0, 0).is_none(), "scrolled out");
    assert!(built(&mut rig) <= 11 * 16);

    // The headers stay where they were and line up with the crosspoints.
    let header = bounds(&mut rig, "matrix-column-15".to_owned()).expect("its header");
    assert_eq!(Some(header.top()), column_top);
    assert!((f32::from(header.left()) - f32::from(last.left())).abs() < 0.5);
    let row = bounds(&mut rig, "matrix-row-31".to_owned()).expect("its row header");
    assert_eq!(Some(row.left()), row_left);
    assert!((f32::from(row.top()) - f32::from(last.top())).abs() < 0.5);
    assert!(bounds(&mut rig, "matrix-row-0".to_owned()).is_none());

    // Ctrl+Home goes back; the wheel scrolls down a row's worth.
    press(&mut rig.cx, "ctrl-home");
    assert!(cell_bounds(&mut rig, 0, 0).is_some());
    let at = body.center();
    rig.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.0), px(-3.0 * CELL_HEIGHT))),
        modifiers: Modifiers::none(),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let offset = rig.view.read_with(&rig.cx, |view, _| view.offset);
    assert!((offset.1 - 3.0 * CELL_HEIGHT).abs() < 0.5, "{offset:?}");
    assert!(cell_bounds(&mut rig, 0, 0).is_none());
    // Shift turns it sideways.
    rig.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.0), px(-CELL_WIDTH))),
        modifiers: Modifiers::shift(),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let offset = rig.view.read_with(&rig.cx, |view, _| view.offset);
    assert!((offset.0 - CELL_WIDTH).abs() < 0.5, "{offset:?}");
    // Never past the end.
    rig.cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(-10_000.0), px(-10_000.0))),
        modifiers: Modifiers::none(),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let last = cell_bounds(&mut rig, 31, 15).expect("the last crosspoint");
    assert!(inside(last, body));
    assert!((f32::from(last.bottom()) - f32::from(body.bottom())).abs() < 0.5);
    assert!((f32::from(last.right()) - f32::from(body.right())).abs() < 0.5);
}

#[test]
fn page_keys_move_by_the_rows_that_show() {
    // 32 sources by the six default tracks.
    let mut rig = open(sized(32, 6));
    focus(&mut rig);
    press(&mut rig.cx, "pagedown");
    assert_eq!(cursor(&rig), Cell { row: 10, column: 0 });
    press(&mut rig.cx, "end");
    assert_eq!(cursor(&rig), Cell { row: 10, column: 5 });
    press(&mut rig.cx, "pageup");
    assert_eq!(cursor(&rig), Cell { row: 0, column: 5 });
    assert!(cell_bounds(&mut rig, 0, 5).is_some());
}

#[test]
fn a_change_made_elsewhere_shows_at_once_with_the_cursor_on_its_crosspoint() {
    let mut rig = open(sized(3, 6));
    focus(&mut rig);
    press(&mut rig.cx, "down");
    press(&mut rig.cx, "right");
    assert_eq!(cursor(&rig), Cell { row: 1, column: 1 });
    let held = rig.view.read_with(&rig.cx, |view, _| {
        (view.grid.rows[1].input, view.grid.columns[1].track)
    });
    // Another view puts a new source first and connects it to Track 1.
    rig.routing
        .edit_with(
            |draft| match draft.add_input_command("Mic", InputKind::DefaultCapture) {
                RoutingCommand::AddInput { input, .. } => Some(RoutingCommand::AddInput {
                    input,
                    index: Some(0),
                }),
                other => Some(other),
            },
        )
        .expect("a source");
    let (mic, first) = {
        let document = rig.routing.document();
        (document.inputs[0].id, document.tracks[0].id)
    };
    rig.routing
        .edit_with(|draft| draft.matrix_cell_command(mic, first, true))
        .expect("a connection");
    // No reload asked: the matrix follows the routing's changes.
    frames(&mut rig.cx, 2);
    let (rows, on, at) = rig.view.read_with(&rig.cx, |view, _| {
        (
            view.grid.rows.len(),
            view.grid.cell(Cell::default()).map(|c| c.on),
            view.grid.find(held.0, held.1),
        )
    });
    assert_eq!(rows, 4);
    assert_eq!(on, Some(true));
    assert_eq!(at, Some(Cell { row: 2, column: 1 }));
    assert_eq!(cursor(&rig), Cell { row: 2, column: 1 });
}

#[test]
fn a_change_made_elsewhere_while_one_of_the_matrix_is_on_its_way_keeps_both() {
    let mut rig = open(sized(2, 3));
    focus(&mut rig);
    press(&mut rig.cx, "right");
    assert_eq!(cursor(&rig), Cell { row: 0, column: 1 });
    // Space connects the crosspoint at once on the grid; the change is
    // still on its way to the routing (nothing has run since) when
    // another view connects the second source to Track 3.
    let shown = rig.view.update(&mut rig.cx, |view, cx| {
        assert!(view.key("space", None, false, false, false, cx));
        assert!(view.busy(), "on its way");
        view.grid.cell(Cell { row: 0, column: 1 }).map(|c| c.on)
    });
    assert_eq!(shown, Some(true), "shown before the routing has it");
    assert_eq!(direct_gain(&rig, 0, 1), None, "not in the routing yet");
    let (second, third) = {
        let document = rig.routing.draft();
        (document.inputs[1].id, document.tracks[2].id)
    };
    rig.routing
        .edit_with(|draft| draft.matrix_cell_command(second, third, true))
        .expect("a connection");
    frames(&mut rig.cx, 3);
    assert_eq!(direct_gain(&rig, 0, 1), Some(1.0), "the matrix's change");
    assert_eq!(direct_gain(&rig, 1, 2), Some(1.0), "the other view's");
    let on = rig.view.read_with(&rig.cx, |view, _| {
        [
            view.grid.cell(Cell { row: 0, column: 1 }).map(|c| c.on),
            view.grid.cell(Cell { row: 1, column: 2 }).map(|c| c.on),
        ]
    });
    assert_eq!(on, [Some(true), Some(true)], "both shown");
}

#[test]
fn an_edit_made_elsewhere_between_two_repeats_of_a_held_key_splits_its_step() {
    let mut rig = open(sized(2, 3));
    focus(&mut rig);
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 2);
    assert_eq!(direct_gain(&rig, 0, 0), Some(1.0));
    key_down(&mut rig.cx, "-", false);
    frames(&mut rig.cx, 2);
    // Another view mutes the Master bus between two repeats.
    let master = NodeRef::Bus(rig.routing.draft().master().expect("a master").id);
    rig.routing
        .set_strip(
            master,
            openrecord_domain::audio_routing::Strip {
                muted: true,
                ..Default::default()
            },
            None,
        )
        .expect("a mute");
    frames(&mut rig.cx, 2);
    key_down(&mut rig.cx, "-", true);
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("-").expect("a keystroke"),
    });
    frames(&mut rig.cx, 2);
    assert!((db(direct_gain(&rig, 0, 0).unwrap()) + 2.0).abs() < 1e-3);
    // Three steps: the repeat, the mute, the press; never one step
    // across the other view's edit.
    let muted = |rig: &Rig| rig.routing.document().strip(master).map(|s| s.muted);
    rig.routing.undo().expect("the repeat");
    assert!((db(direct_gain(&rig, 0, 0).unwrap()) + 1.0).abs() < 1e-3);
    assert_eq!(muted(&rig), Some(true));
    rig.routing.undo().expect("the mute");
    assert_eq!(muted(&rig), Some(false));
    assert!((db(direct_gain(&rig, 0, 0).unwrap()) + 1.0).abs() < 1e-3);
    rig.routing.undo().expect("the press");
    assert_eq!(direct_gain(&rig, 0, 0), Some(1.0));
    // The matrix follows each undo made elsewhere too.
    frames(&mut rig.cx, 2);
    let gain = rig.view.read_with(&rig.cx, |view, _| {
        view.grid.cell(Cell::default()).map(|c| c.gain)
    });
    assert_eq!(gain, Some(1.0));
}

#[test]
fn without_a_routing_the_matrix_says_why() {
    let mut app = TestAppContext::single();
    app.set_global(services(None));
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(800.0), px(600.0)), |_, cx| {
        RoutingMatrixView::new(cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("matrix-grid").is_none());
}

#[test]
fn the_audio_settings_page_shows_the_matrix_and_its_clicks_reach_the_routing() {
    let document = sized(4, 8);
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = Arc::new(
        AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let mut app = TestAppContext::single();
    app.set_global(services(Some(Arc::clone(&routing))));
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(gpui::WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Audio, cx);
        view
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 4);
    let frame = cx
        .debug_bounds("matrix-grid")
        .expect("the matrix is on the page");
    let page = Bounds::new(point(px(0.0), px(0.0)), size(px(1280.0), px(800.0)));
    assert!(
        frame.left() >= page.left() && frame.right() <= page.right(),
        "{frame:?}"
    );
    let cell = cx
        .debug_bounds("matrix-cell-3-7")
        .expect("the last crosspoint is drawn");
    let source = NodeRef::Input(routing.document().inputs[3].id);
    let track = NodeRef::Track(routing.document().tracks[7].id);
    // Scroll the page to the crosspoint if it is below the window.
    if cell.bottom() > page.bottom() {
        cx.simulate_event(ScrollEvent {
            position: point(px(640.0), px(400.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), -(cell.bottom() - page.bottom() + px(40.0)))),
            modifiers: Modifiers::none(),
            ..ScrollEvent::default()
        });
        frames(&mut cx, 2);
    }
    let cell = cx.debug_bounds("matrix-cell-3-7").expect("the crosspoint");
    assert!(cell.bottom() <= page.bottom(), "{cell:?}");
    cx.simulate_click(cell.center(), Modifiers::none());
    frames(&mut cx, 2);
    let connected = routing
        .document()
        .connections
        .iter()
        .any(|c| c.from == source && c.to == track);
    assert!(connected, "the click connected the source to the track");
}

#[test]
fn a_crosspoint_and_a_pending_change_are_said_in_english_and_in_french() {
    use super::draw::cell_state;
    use super::pending_sentence;
    use crate::locale::Language::{English, French};

    let on = grid::Crosspoint {
        on: true,
        gain: 1.0,
        muted: false,
        via: "".into(),
    };
    assert_eq!(cell_state(&on, English), "connected at 0.0 dB");
    assert_eq!(cell_state(&on, French), "connecté à 0.0 dB");
    let muted = grid::Crosspoint {
        muted: true,
        ..on.clone()
    };
    assert_eq!(cell_state(&muted, English), "connected at 0.0 dB, muted");
    assert_eq!(cell_state(&muted, French), "connecté à 0.0 dB, coupé");
    let off = grid::Crosspoint {
        on: false,
        ..on.clone()
    };
    assert_eq!(cell_state(&off, French), "non connecté");
    let through = grid::Crosspoint {
        via: "Master".into(),
        ..off
    };
    assert_eq!(
        cell_state(&through, English),
        "not connected; reaches it through Master"
    );
    assert_eq!(
        cell_state(&through, French),
        "non connecté\u{a0}; l’atteint par Master"
    );
    assert_eq!(
        pending_sentence(1, English),
        "The routing has 1 problem to fix; the engine keeps the last valid routing."
    );
    assert_eq!(
        pending_sentence(3, French),
        "Le routage a 3\u{a0}problèmes à corriger\u{a0}; le moteur garde le dernier routage \
         valide."
    );
}
