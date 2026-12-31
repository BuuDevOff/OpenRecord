//! The patchbay in a headless window (1200 x 800) over an in-memory
//! routing and meter levels the test sets: drawn into memory, nothing on
//! screen. The tests drive it with simulated pointer, wheel and key
//! events and check the routing's draft, its undo history, the viewport
//! and what the last frame drew.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    px, size, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::ports::audio_engine::{MeterTarget, MAX_METER_CHANNELS};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{
    auto_layout, snap_point, Camera, Item, Size, ZOOM_STEP,
};
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout, GroupId, InputKind, NodeRef,
    Point, ProcessorKind, RoutingDocument, TapPoint,
};
use openrecord_domain::plugin::PluginId;

use super::super::panel::METER_PERIOD;
use super::paint::{MINIMAP, MINIMAP_MARGIN};
use super::{PatchbayView, VIEWPORT_SAVE_DELAY};
use crate::test_keys;
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
const VIEW: Size = Size::new(1200.0, 800.0);

pub(super) struct Rig {
    pub(super) cx: VisualTestContext,
    pub(super) view: Entity<PatchbayView>,
    pub(super) routing: Arc<AudioRoutingService>,
    pub(super) repository: Arc<InMemoryAudioRoutingRepository>,
    meters: Arc<FakeLevels>,
}

/// Meter levels the test sets, as the engine would show them: each read
/// counts one more block, as a running engine does, unless frozen.
#[derive(Debug, Default)]
struct FakeLevels {
    levels: Mutex<Vec<MeterLevels>>,
    /// The engine stopped rendering: the block counts stand still.
    frozen: std::sync::atomic::AtomicBool,
}

impl FakeLevels {
    /// Every channel of `target` peaking at `peak` dBFS, in stereo.
    fn set(&self, readings: &[(MeterTarget, f32)]) {
        let levels = readings
            .iter()
            .map(|(target, peak)| {
                let mut peak_dbfs = [f32::NEG_INFINITY; MAX_METER_CHANNELS];
                peak_dbfs[..2].fill(*peak);
                MeterLevels {
                    target: *target,
                    channels: 2,
                    peak_dbfs,
                    hold_dbfs: peak_dbfs,
                    rms_dbfs: peak_dbfs,
                    clip_mask: 0,
                    blocks: 1,
                }
            })
            .collect();
        *self.levels.lock().unwrap_or_else(PoisonError::into_inner) = levels;
    }
}

impl AudioMeterLevels for FakeLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        let mut levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.frozen.load(std::sync::atomic::Ordering::Relaxed) {
            for level in levels.iter_mut() {
                level.blocks += 1;
            }
        }
        out.clear();
        out.extend_from_slice(&levels);
    }

    fn clear_clip(&self, _: MeterTarget) -> bool {
        false
    }

    fn clear_all_clips(&self) {}
}

/// The default routing (Desktop Audio into Master into Track 1, six
/// tracks, every node placed) with an auxiliary bus at (320, 200), the
/// view centred on it all (x 0 to 816, y 0 to 544).
pub(super) fn document() -> RoutingDocument {
    let mut document = default_document();
    document
        .add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo)
        .apply(&mut document)
        .expect("a bus");
    let aux = NodeRef::Bus(document.buses.last().expect("the aux").id);
    document.editor.positions.push((aux, point(320.0, 200.0)));
    document.editor.viewport.center = point(408.0, 272.0);
    document
}

/// A spot of the window kept empty in every test: the bottom-left
/// corner, away from the boxes and the minimap.
pub(super) const EMPTY_SPOT: (f32, f32) = (20.0, 780.0);

pub(super) fn open(document: RoutingDocument) -> Rig {
    reopen(Arc::new(InMemoryAudioRoutingRepository::with(
        AudioRoutingState {
            document,
            presets: Vec::new(),
            effect_presets: Vec::new(),
        },
    )))
}

/// The patchbay of what `repository` holds, in a new app: as after a
/// restart.
pub(super) fn reopen(repository: Arc<InMemoryAudioRoutingRepository>) -> Rig {
    reopen_with(repository, None)
}

/// The patchbay of `document` with the recording and the channels of
/// `services` drawn, as the mixer's dock makes it.
pub(super) fn open_with_sinks(
    document: RoutingDocument,
    services: &crate::services::UiServices,
) -> Rig {
    let state = AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    };
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(state));
    reopen_with(repository, Some(services))
}

fn reopen_with(
    repository: Arc<InMemoryAudioRoutingRepository>,
    sinks: Option<&crate::services::UiServices>,
) -> Rig {
    let routing = Arc::new(
        AudioRoutingService::open(repository.clone(), Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let meters = Arc::new(FakeLevels::default());
    let mut app = TestAppContext::single();
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let shared = Arc::clone(&routing);
    let levels = Arc::clone(&meters) as Arc<dyn AudioMeterLevels>;
    let sinks = sinks.map(|services| {
        let destinations = Arc::clone(&services.destinations);
        (
            destinations,
            Arc::clone(&services.recorder),
            Arc::clone(&services.live),
        )
    });
    let window = app.open_window(size(px(VIEW.width), px(VIEW.height)), move |_, cx| {
        let view = PatchbayView::new(shared, levels, cx);
        match sinks {
            Some((destinations, recorder, live)) => {
                view.with_sinks(destinations, recorder, live, cx)
            }
            None => view,
        }
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 3);
    Rig {
        cx,
        view,
        routing,
        repository,
        meters,
    }
}

pub(super) fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

impl Rig {
    pub(super) fn camera(&self) -> Camera {
        Camera::new(self.view.read_with(&self.cx, |v, _| v.viewport()), VIEW)
    }

    /// The window position of canvas point `p`.
    pub(super) fn screen(&self, p: Point) -> gpui::Point<gpui::Pixels> {
        let s = self.camera().to_screen(p);
        gpui::point(px(s.x), px(s.y))
    }

    fn stats(&self) -> super::PaintStats {
        self.view.read_with(&self.cx, |v, _| v.stats())
    }

    pub(super) fn press(
        &mut self,
        button: MouseButton,
        at: gpui::Point<gpui::Pixels>,
        modifiers: Modifiers,
    ) {
        self.cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers,
            button,
            click_count: 1,
            first_mouse: false,
        });
    }

    fn move_to(&mut self, button: MouseButton, at: gpui::Point<gpui::Pixels>) {
        self.cx.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: Some(button),
            modifiers: Modifiers::none(),
        });
    }

    pub(super) fn release(&mut self, button: MouseButton, at: gpui::Point<gpui::Pixels>) {
        self.cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button,
            click_count: 1,
        });
        frames(&mut self.cx, 1);
    }

    /// Press at `from`, move to `to` in four steps, release there.
    fn drag(&mut self, button: MouseButton, from: Point, to: Point) {
        let (from, to) = (self.screen(from), self.screen(to));
        self.press(button, from, Modifiers::none());
        for step in 1..=4_u8 {
            let t = f32::from(step) / 4.0;
            let at = gpui::point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.move_to(button, at);
        }
        self.release(button, to);
    }

    /// Click an empty spot: focuses the view and clears the selection.
    pub(super) fn focus(&mut self) {
        let at = gpui::point(px(EMPTY_SPOT.0), px(EMPTY_SPOT.1));
        self.press(MouseButton::Left, at, Modifiers::none());
        self.release(MouseButton::Left, at);
    }

    pub(super) fn click(&mut self, at: Point) {
        let at = self.screen(at);
        self.press(MouseButton::Left, at, Modifiers::none());
        self.release(MouseButton::Left, at);
    }

    /// Two clicks at `at` (window position), the second counted as a
    /// double click, as the platform reports it.
    fn double_click(&mut self, at: gpui::Point<gpui::Pixels>) {
        for click_count in 1..=2 {
            self.cx.simulate_event(MouseDownEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
                first_mouse: false,
            });
            self.cx.simulate_event(MouseUpEvent {
                position: at,
                modifiers: Modifiers::none(),
                button: MouseButton::Left,
                click_count,
            });
        }
        frames(&mut self.cx, 2);
    }

    /// Type `text` into what has the focus.
    pub(super) fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        frames(&mut self.cx, 1);
    }

    pub(super) fn prompt_open(&self) -> bool {
        self.view.read_with(&self.cx, |v, _| v.prompt.is_some())
    }

    /// Let `count` meter ticks go by.
    fn ticks(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(METER_PERIOD);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    pub(super) fn key(&mut self, key: &'static str) {
        test_keys::press(&mut self.cx, key);
        frames(&mut self.cx, 1);
    }

    /// `key` pressed, then repeated `repeats` times while held, then
    /// released.
    fn hold(&mut self, key: &'static str, repeats: usize) {
        for held in std::iter::once(false).chain(std::iter::repeat_n(true, repeats)) {
            test_keys::key_down(&mut self.cx, key, held);
            frames(&mut self.cx, 1);
        }
        test_keys::key_up(&mut self.cx, key);
        frames(&mut self.cx, 1);
    }

    pub(super) fn position(&self, node: NodeRef) -> Option<Point> {
        self.routing
            .draft()
            .editor
            .positions
            .iter()
            .find(|(n, _)| *n == node)
            .map(|(_, p)| *p)
    }
}

fn close(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 1e-2 && (a.y - b.y).abs() < 1e-2
}

#[gpui::test]
fn every_node_and_link_in_view_is_drawn_and_the_rest_culled() {
    let mut rig = open(document());
    let document = rig.routing.draft();
    let stats = rig.stats();
    assert!(stats.paints > 0, "the canvas painted");
    assert_eq!(stats.nodes, document.nodes().count());
    assert_eq!(stats.links, document.connections.len());
    // Panned far right with a trackpad: nothing in view, nothing drawn.
    rig.cx.simulate_event(ScrollEvent {
        position: rig.screen(point(0.0, 0.0)),
        delta: ScrollDelta::Pixels(gpui::point(px(-5000.0), px(0.0))),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    assert_eq!((rig.stats().nodes, rig.stats().links), (0, 0));
    // F fits the graph back into view.
    rig.focus();
    rig.key("f");
    let camera = rig.camera();
    let bounds = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().bounds())
        .unwrap();
    assert!(camera.visible().contains_rect(&bounds));
    assert_eq!(rig.stats().nodes, document.nodes().count());
    // A part of the graph: the first column only.
    let paints = rig.stats().paints;
    rig.cx.simulate_event(ScrollEvent {
        position: rig.screen(point(0.0, 0.0)),
        delta: ScrollDelta::Lines(gpui::point(0.0, 12.0)),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let stats = rig.stats();
    assert!(stats.paints > paints);
    assert!(
        stats.nodes > 0 && stats.nodes < document.nodes().count(),
        "{stats:?}"
    );
}

#[gpui::test]
fn the_wheel_zooms_about_the_pointer() {
    let mut rig = open(document());
    let anchor = gpui::point(px(700.0), px(300.0));
    let under = rig.camera().to_canvas(point(700.0, 300.0));
    rig.cx.simulate_event(ScrollEvent {
        position: anchor,
        delta: ScrollDelta::Lines(gpui::point(0.0, 1.0)),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    assert!((rig.camera().viewport.zoom - ZOOM_STEP).abs() < 1e-5);
    assert!(close(rig.camera().to_canvas(point(700.0, 300.0)), under));
    // Ctrl with a trackpad zooms out; without it, it pans.
    rig.cx.simulate_event(ScrollEvent {
        position: anchor,
        delta: ScrollDelta::Pixels(gpui::point(px(0.0), px(-48.0))),
        modifiers: Modifiers::control(),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    assert!((rig.camera().viewport.zoom - 1.0).abs() < 1e-5);
    assert!(close(rig.camera().to_canvas(point(700.0, 300.0)), under));
    // The zoom stays in the editor's range.
    for _ in 0..40 {
        rig.cx.simulate_event(ScrollEvent {
            position: anchor,
            delta: ScrollDelta::Lines(gpui::point(0.0, 1.0)),
            ..ScrollEvent::default()
        });
    }
    frames(&mut rig.cx, 1);
    assert_eq!(rig.camera().viewport.zoom, 8.0);
    // Nothing of this is a routing edit.
    assert!(!rig.routing.can_undo());
}

#[gpui::test]
fn the_middle_button_and_the_arrows_pan() {
    let mut rig = open(document());
    let before = rig.camera().viewport.center;
    rig.drag(
        MouseButton::Middle,
        point(-100.0, -50.0),
        point(-50.0, -20.0),
    );
    let after = rig.camera().viewport.center;
    assert!(
        close(after, point(before.x - 50.0, before.y - 30.0)),
        "{after:?}"
    );
    rig.focus();
    let before = rig.camera().viewport.center;
    rig.key("left");
    assert!(close(
        rig.camera().viewport.center,
        point(before.x - 64.0, before.y)
    ));
    assert!(!rig.routing.can_undo());
}

#[gpui::test]
fn a_node_drag_is_snapped_and_one_undo_step() {
    let mut rig = open(document());
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    assert_eq!(rig.position(input), Some(point(0.0, 0.0)));
    let builds = rig.view.read_with(&rig.cx, |v, _| v.builds());
    let grab = point(30.0, 10.0);
    let from = rig.screen(grab);
    rig.press(MouseButton::Left, from, Modifiers::none());
    rig.move_to(MouseButton::Left, rig.screen(point(80.0, 30.0)));
    // While the button is held, only the drawing moves.
    assert_eq!(rig.position(input), Some(point(0.0, 0.0)));
    assert!(rig.view.read_with(&rig.cx, |v, _| v.builds()) > builds);
    let to = rig.screen(point(130.0, 47.0));
    rig.move_to(MouseButton::Left, to);
    rig.release(MouseButton::Left, to);
    // Moved by (100, 37), the box's corner snapped to the grid.
    assert_eq!(rig.position(input), Some(point(96.0, 32.0)));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_item(Item::Node(input))));
    rig.key("secondary-z");
    assert_eq!(rig.position(input), Some(point(0.0, 0.0)));
    assert!(!rig.routing.can_undo(), "the whole drag was one step");
    rig.key("secondary-y");
    assert_eq!(rig.position(input), Some(point(96.0, 32.0)));
}

#[gpui::test]
fn a_link_is_drawn_between_ports_and_a_loop_is_refused() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let input = NodeRef::Input(draft.inputs[0].id);
    let aux = NodeRef::Bus(draft.buses.last().unwrap().id);
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let track = NodeRef::Track(draft.tracks[0].id);
    let links = draft.connections.len();
    // Desktop Audio's output port to the Aux bus's input port.
    rig.drag(MouseButton::Left, point(176.0, 24.0), point(320.0, 224.0));
    let draft = rig.routing.draft();
    assert_eq!(draft.connections.len(), links + 1);
    assert!(draft
        .connections
        .iter()
        .any(|c| c.from == input && c.to == aux));
    assert_eq!(
        rig.view
            .read_with(&rig.cx, |v, _| v.notice().map(str::to_owned)),
        None
    );
    // Track 1 back into the Master that feeds it: refused, with why.
    rig.drag(MouseButton::Left, point(816.0, 24.0), point(320.0, 24.0));
    assert_eq!(rig.routing.draft().connections.len(), links + 1);
    let notice = rig
        .view
        .read_with(&rig.cx, |v, _| v.notice().map(str::to_owned));
    assert!(notice.unwrap().contains("feedback"));
    assert!(!rig
        .routing
        .draft()
        .connections
        .iter()
        .any(|c| c.from == track && c.to == master));
    // One undo removes the new link.
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().connections.len(), links);
}

#[gpui::test]
fn a_clicked_link_is_selected_muted_and_deleted() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let link = draft
        .connections
        .iter()
        .find(|c| c.from == master)
        .unwrap()
        .id;
    // Between Master (ends at x 496) and Track 1 (starts at x 640).
    rig.click(point(568.0, 24.0));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_link(link)));
    let drawn = rig.stats().links;
    rig.key("m");
    assert!(rig.routing.draft().connection(link).unwrap().muted);
    // The muted link is still drawn, dashed.
    frames(&mut rig.cx, 1);
    assert_eq!(rig.stats().links, drawn);
    rig.key("delete");
    assert!(rig.routing.draft().connection(link).is_none());
    rig.key("secondary-z");
    rig.key("secondary-z");
    let restored = rig.routing.draft();
    assert!(!restored.connection(link).unwrap().muted);
}

#[gpui::test]
fn copy_paste_and_duplicate_add_new_nodes() {
    let mut rig = open(document());
    let buses = rig.routing.draft().buses.len();
    rig.click(point(400.0, 30.0));
    rig.key("secondary-c");
    rig.key("secondary-v");
    let draft = rig.routing.draft();
    assert_eq!(draft.buses.len(), buses + 1);
    let copy = draft.buses.last().unwrap();
    assert_eq!(copy.kind, BusKind::Submix, "one Master only");
    let selected = rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert!(selected.has_item(Item::Node(NodeRef::Bus(copy.id))));
    rig.key("secondary-d");
    assert_eq!(rig.routing.draft().buses.len(), buses + 2);
    rig.key("secondary-z");
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().buses.len(), buses);
}

#[gpui::test]
fn a_rectangle_selects_what_it_touches() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    rig.drag(MouseButton::Left, point(-50.0, -50.0), point(520.0, 80.0));
    let selection = rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert!(selection.has_item(Item::Node(NodeRef::Input(draft.inputs[0].id))));
    assert!(selection.has_item(Item::Node(NodeRef::Bus(draft.master().unwrap().id))));
    assert_eq!(selection.items().len(), 2, "{selection:?}");
    assert_eq!(selection.links().len(), 1);
    // Ctrl+A takes everything.
    rig.key("secondary-a");
    let all = rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert_eq!(all.items().len(), draft.nodes().count());
}

#[gpui::test]
fn l_lays_the_graph_out_in_one_step() {
    let mut rig = open(document());
    rig.focus();
    rig.key("l");
    let draft = rig.routing.draft();
    assert_eq!(draft.editor.positions, auto_layout(&draft));
    rig.key("secondary-z");
    assert_eq!(
        rig.routing.draft().editor.positions,
        document().editor.positions
    );
}

#[gpui::test]
fn a_click_in_the_minimap_moves_the_view() {
    let mut document = document();
    // The map shows only when part of the graph is out of view.
    document.editor.viewport.zoom = 2.0;
    let mut rig = open(document);
    let before = rig.camera().viewport.center;
    let corner = point(
        VIEW.width - MINIMAP_MARGIN - MINIMAP.width * 0.1,
        VIEW.height - MINIMAP_MARGIN - MINIMAP.height * 0.1,
    );
    let at = gpui::point(px(corner.x), px(corner.y));
    rig.press(MouseButton::Left, at, Modifiers::none());
    rig.release(MouseButton::Left, at);
    let after = rig.camera().viewport.center;
    assert!(
        after.x > before.x && after.y > before.y,
        "{before:?} -> {after:?}"
    );
    assert!(rig.view.read_with(&rig.cx, |v, _| v.selection().is_empty()));
    rig.key("n");
    // Hidden, the same click is a click on the background.
    rig.press(MouseButton::Left, at, Modifiers::none());
    rig.release(MouseButton::Left, at);
    assert!(close(rig.camera().viewport.center, after));
}

#[gpui::test]
fn an_idle_view_is_not_redrawn() {
    let mut rig = open(document());
    frames(&mut rig.cx, 2);
    let paints = rig.stats().paints;
    let builds = rig.view.read_with(&rig.cx, |v, _| v.builds());
    frames(&mut rig.cx, 30);
    assert_eq!(
        rig.stats().paints,
        paints,
        "nothing changed, nothing painted"
    );
    assert_eq!(rig.view.read_with(&rig.cx, |v, _| v.builds()), builds);
    // A change of view paints again.
    rig.focus();
    rig.key("+");
    assert!(rig.stats().paints > paints);
}

/// A plugin's sound is a node like the others (ADR-0342).
#[gpui::test]
fn the_link_of_a_plugins_input_lights_up_too() {
    let plugin = PluginId::parse("org.example.tone").expect("an identifier");
    let mut document = document();
    document.inputs[0].kind = InputKind::of_plugin(&plugin);
    let source = MeterTarget::Source(SourceKey(document.inputs[0].id.get()));
    let mut rig = open(document);
    rig.meters.set(&[(source, -12.0)]);
    rig.view
        .update(&mut rig.cx, |v, cx| v.set_metering(true, cx));
    rig.ticks(3);
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
}

#[gpui::test]
fn links_light_up_from_the_engine_meters() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let input = draft.inputs[0].id;
    let source = MeterTarget::Source(SourceKey(input.get()));
    rig.meters.set(&[(source, -12.0)]);
    // Not metering: nothing is read, nothing lit.
    rig.ticks(3);
    assert_eq!(rig.stats().active, 0);
    rig.view
        .update(&mut rig.cx, |v, cx| v.set_metering(true, cx));
    rig.ticks(3);
    // Desktop Audio into Master is lit; Master into Track 1 is not, its
    // meter reads nothing.
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
    // A steady level draws nothing new.
    let paints = rig.stats().paints;
    rig.ticks(10);
    assert_eq!(rig.stats().paints, paints);
    // The Master too: both links lit.
    rig.meters
        .set(&[(source, -12.0), (MeterTarget::Master, -6.0)]);
    rig.ticks(2);
    assert_eq!(rig.stats().active, 2);
    // Muting the link puts it out whatever the level.
    rig.click(point(568.0, 24.0));
    rig.key("m");
    assert_eq!(rig.stats().active, 1);
    // Under the floor is silence.
    rig.meters
        .set(&[(source, -80.0), (MeterTarget::Master, -90.0)]);
    rig.ticks(2);
    assert_eq!(rig.stats().active, 0);
    // Stopped, the loop reads no more.
    rig.meters.set(&[(source, 0.0)]);
    rig.view
        .update(&mut rig.cx, |v, cx| v.set_metering(false, cx));
    rig.ticks(3);
    assert_eq!(rig.stats().active, 0);
    assert!(!rig.view.read_with(&rig.cx, |v, _| v.is_metering()));
}

#[gpui::test]
fn links_go_out_when_the_engine_stops_rendering_by_the_strips_rule() {
    use std::sync::atomic::Ordering;

    use super::super::meter::STALE_TICKS;

    let mut rig = open(document());
    let input = rig.routing.draft().inputs[0].id;
    let source = MeterTarget::Source(SourceKey(input.get()));
    rig.meters.set(&[(source, -12.0)]);
    rig.view
        .update(&mut rig.cx, |v, cx| v.set_metering(true, cx));
    rig.ticks(3);
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
    // The engine stops: the block count stands still. The link keeps its
    // level for the stale rule, then goes out.
    rig.meters.frozen.store(true, Ordering::Relaxed);
    rig.ticks(u32::from(STALE_TICKS) - 1);
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
    rig.ticks(2);
    assert_eq!(rig.stats().active, 0, "{:?}", rig.stats());
    // Rendering again: lit at the next tick.
    rig.meters.frozen.store(false, Ordering::Relaxed);
    rig.ticks(1);
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
}

#[gpui::test]
fn links_leaving_a_processor_light_up_from_its_meter() {
    // A gain processor at (160, 400) into the auxiliary bus.
    let mut document = document();
    document
        .add_processor_command(
            "Gain",
            ChannelLayout::Stereo,
            ProcessorKind::Gain { gain: 1.0 },
        )
        .apply(&mut document)
        .expect("a processor");
    let processor = document.processors.last().expect("the processor").id;
    let aux = document
        .buses
        .iter()
        .find(|b| b.kind == BusKind::Aux)
        .expect("the aux")
        .id;
    document
        .connect_command(
            NodeRef::Processor(processor),
            NodeRef::Bus(aux),
            TapPoint::PostFader,
        )
        .apply(&mut document)
        .expect("a link");
    document
        .editor
        .positions
        .push((NodeRef::Processor(processor), point(160.0, 400.0)));
    let mut rig = open(document);
    rig.view
        .update(&mut rig.cx, |v, cx| v.set_metering(true, cx));
    // Only the processor sounds: only its link is lit.
    rig.meters
        .set(&[(MeterTarget::Processor(processor), -12.0)]);
    rig.ticks(3);
    assert_eq!(rig.stats().active, 1, "{:?}", rig.stats());
    // Silent, its link goes out.
    rig.meters
        .set(&[(MeterTarget::Processor(processor), -90.0)]);
    rig.ticks(2);
    assert_eq!(rig.stats().active, 0, "{:?}", rig.stats());
}

/// The ids of the draft's groups, with whether each is collapsed.
fn groups(rig: &Rig) -> Vec<(GroupId, String, bool)> {
    rig.routing
        .draft()
        .editor
        .groups
        .iter()
        .map(|g| (g.id, g.name.clone(), g.collapsed))
        .collect()
}

#[gpui::test]
fn groups_are_made_collapsed_renamed_and_undone() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let input = NodeRef::Input(draft.inputs[0].id);
    let master = NodeRef::Bus(draft.master().unwrap().id);
    // Desktop Audio and Master, grouped.
    rig.drag(MouseButton::Left, point(-50.0, -50.0), point(520.0, 80.0));
    rig.key("secondary-g");
    let made = groups(&rig);
    assert_eq!(made.len(), 1);
    let group = made[0].0;
    assert_eq!(
        rig.routing.draft().editor.groups[0].nodes,
        vec![input, master]
    );
    // C collapses the selection's group into one box.
    rig.key("c");
    assert!(groups(&rig)[0].2);
    let collapsed = rig
        .view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(Item::Group(group)).map(|n| n.rect)
        })
        .expect("the group's box");
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().node(Item::Node(input)).is_none()));
    // A double click on the box expands it again.
    rig.double_click(rig.screen(collapsed.center()));
    assert!(!groups(&rig)[0].2);
    // A double click on the frame's title band collapses it.
    let header = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().frames()[0].header());
    rig.double_click(rig.screen(header.center()));
    assert!(groups(&rig)[0].2);
    rig.key("secondary-z");
    assert!(!groups(&rig)[0].2, "one undo step");
    // F2 renames the selected group.
    rig.click(header.center());
    rig.key("f2");
    assert!(rig.prompt_open());
    rig.type_text("Voice chain");
    rig.key("enter");
    assert!(!rig.prompt_open());
    assert_eq!(groups(&rig)[0].1, "Voice chain");
    // Ctrl+Shift+G removes the group; the members stay where they were.
    rig.click(header.center());
    rig.key("secondary-shift-g");
    assert_eq!(groups(&rig).len(), 0);
    assert_eq!(rig.position(input), Some(point(0.0, 0.0)));
    rig.key("secondary-z");
    assert_eq!(groups(&rig)[0].1, "Voice chain");
}

#[gpui::test]
fn find_selects_the_matches_and_enter_shows_each() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    rig.focus();
    rig.key("secondary-f");
    assert!(rig.prompt_open());
    let field = rig
        .view
        .read_with(&rig.cx, PatchbayView::prompt_focus)
        .expect("the field");
    assert!(rig.cx.update(|window, _| field.is_focused(window)));
    // Keys pressed in the field are not the graph's: L lays out nothing.
    rig.key("l");
    assert!(!rig.routing.can_undo());
    rig.type_text("track");
    let selected = rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert_eq!(selected.items().len(), draft.tracks.len());
    // Enter shows the first match, then the next.
    rig.key("enter");
    let first = Item::Node(NodeRef::Track(draft.tracks[0].id));
    let shown = rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert_eq!(shown.items().iter().copied().collect::<Vec<_>>(), [first]);
    let rect = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().node(first).unwrap().rect);
    assert!(rig.camera().visible().contains_rect(&rect));
    rig.key("enter");
    let second = Item::Node(NodeRef::Track(draft.tracks[1].id));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_item(second)));
    // Escape closes the field and gives the focus back to the graph.
    rig.key("escape");
    assert!(!rig.prompt_open());
    let graph = rig.view.read_with(&rig.cx, |v, _| v.focus.clone());
    assert!(rig.cx.update(|window, _| graph.is_focused(window)));
}

#[gpui::test]
fn the_creation_menu_adds_a_node_where_it_was_opened() {
    let mut rig = open(document());
    let processors = rig.routing.draft().processors.len();
    let spot = gpui::point(px(EMPTY_SPOT.0), px(EMPTY_SPOT.1));
    let at = snap_point(rig.camera().to_canvas(point(EMPTY_SPOT.0, EMPTY_SPOT.1)));
    rig.double_click(spot);
    assert!(rig.prompt_open());
    rig.type_text("gain");
    assert!(rig.cx.debug_bounds("patchbay-add-0").is_some());
    rig.key("enter");
    assert!(!rig.prompt_open());
    let draft = rig.routing.draft();
    assert_eq!(draft.processors.len(), processors + 1);
    let added = NodeRef::Processor(draft.processors.last().unwrap().id);
    assert_eq!(rig.position(added), Some(at));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_item(Item::Node(added))));
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().processors.len(), processors);
    // Shift+A opens it at the centre; a click on an entry adds it;
    // Escape closes it without a change.
    rig.key("shift-a");
    assert!(rig.prompt_open());
    let entry = rig.cx.debug_bounds("patchbay-add-0").expect("an entry");
    rig.press(MouseButton::Left, entry.center(), Modifiers::none());
    rig.release(MouseButton::Left, entry.center());
    assert!(!rig.prompt_open());
    assert_eq!(
        rig.routing.draft().nodes().count(),
        draft.nodes().count(),
        "one node added again"
    );
    rig.key("shift-a");
    rig.key("escape");
    assert!(!rig.prompt_open());
    assert_eq!(rig.routing.draft().nodes().count(), draft.nodes().count());
}

#[gpui::test]
fn positions_and_the_viewport_survive_a_restart() {
    let mut rig = open(document());
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    rig.drag(MouseButton::Left, point(30.0, 10.0), point(130.0, 47.0));
    assert_eq!(rig.position(input), Some(point(96.0, 32.0)));
    // A pan is kept once the view is quiet, without an undo step.
    rig.focus();
    rig.key("left");
    let panned = rig.camera().viewport;
    rig.cx.executor().advance_clock(VIEWPORT_SAVE_DELAY);
    frames(&mut rig.cx, 1);
    let stored = |rig: &Rig| rig.repository.stored().unwrap().document.editor.viewport;
    assert_eq!(stored(&rig), panned);
    rig.key("secondary-z");
    rig.key("secondary-y");
    // Hidden, the view keeps a zoom at once.
    rig.key("+");
    let zoomed = rig.camera().viewport;
    rig.view.update(&mut rig.cx, PatchbayView::flush);
    frames(&mut rig.cx, 1);
    assert_eq!(stored(&rig), zoomed);
    // Opened again from what was stored.
    let mut again = reopen(rig.repository.clone());
    assert_eq!(again.camera().viewport, zoomed);
    assert_eq!(again.position(input), Some(point(96.0, 32.0)));
    let drawn = again
        .view
        .read_with(&again.cx, |v, _| v.scene().position(input));
    assert_eq!(drawn, Some(point(96.0, 32.0)));
    frames(&mut again.cx, 1);
}

#[gpui::test]
fn the_selected_links_gain_steps_in_decibels() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let link = draft
        .connections
        .iter()
        .find(|c| c.from == master)
        .unwrap()
        .id;
    let db = |rig: &Rig| 20.0 * rig.routing.draft().connection(link).unwrap().gain.log10();
    rig.click(point(568.0, 24.0));
    assert_eq!(rig.stats().gains, 0, "nothing written at 0 dB");
    for _ in 0..6 {
        rig.key("[");
    }
    assert!((db(&rig) + 6.0).abs() < 1e-3, "{}", db(&rig));
    assert_eq!(rig.stats().gains, 1, "the gain is written on the link");
    // Each press is one undo step.
    rig.key("secondary-z");
    assert!((db(&rig) + 5.0).abs() < 1e-3, "{}", db(&rig));
    rig.key("0");
    assert!(db(&rig).abs() < 1e-6);
    assert_eq!(rig.stats().gains, 0);
}

#[gpui::test]
fn a_held_gain_key_is_one_undo_step() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let link = draft
        .connections
        .iter()
        .find(|c| c.from == master)
        .unwrap()
        .id;
    let db = |rig: &Rig| 20.0 * rig.routing.draft().connection(link).unwrap().gain.log10();
    rig.click(point(568.0, 24.0));
    // Pressed and repeated four times: five decibels, one step.
    rig.hold("]", 4);
    assert!((db(&rig) - 5.0).abs() < 1e-3, "{}", db(&rig));
    // A second hold is a step of its own.
    rig.hold("[", 2);
    assert!((db(&rig) - 2.0).abs() < 1e-3, "{}", db(&rig));
    rig.key("secondary-z");
    assert!((db(&rig) - 5.0).abs() < 1e-3, "{}", db(&rig));
    rig.key("secondary-z");
    assert!(db(&rig).abs() < 1e-6, "{}", db(&rig));
    assert!(!rig.routing.can_undo(), "two holds, two steps");
}

#[test]
fn gains_step_between_silence_and_the_largest_gain() {
    use super::{paint::gain_label, stepped_gain};
    use openrecord_domain::audio_routing::limits::MAX_GAIN;

    let db = |gain: f32| 20.0 * gain.log10();
    assert!((db(stepped_gain(1.0, -1.0)) + 1.0).abs() < 1e-4);
    // Under -60 dB is silence; silence raised starts at -60 dB.
    assert_eq!(stepped_gain(10_f32.powf(-3.0), -1.0), 0.0);
    assert!((db(stepped_gain(0.0, 1.0)) + 60.0).abs() < 1e-3);
    assert_eq!(stepped_gain(0.0, -1.0), 0.0);
    // Never above +24 dB.
    assert_eq!(stepped_gain(MAX_GAIN, 1.0), MAX_GAIN);
    let english = crate::locale::Language::English;
    assert_eq!(gain_label(0.0, english), "Silent");
    assert_eq!(gain_label(0.5, english), "-6.0 dB");
    assert_eq!(gain_label(2.0, english), "+6.0 dB");
    assert_eq!(gain_label(0.0, crate::locale::Language::French), "Silence");
}

#[gpui::test]
fn undoing_a_layout_change_keeps_the_view_where_it_is() {
    let mut rig = open(document());
    let stored = |rig: &Rig| rig.repository.stored().unwrap().document.editor.viewport;
    // A group replaces the whole editor layout, its viewport included.
    rig.drag(MouseButton::Left, point(-50.0, -50.0), point(520.0, 80.0));
    rig.key("secondary-g");
    assert_eq!(groups(&rig).len(), 1);
    rig.focus();
    rig.key("left");
    let panned = rig.camera().viewport;
    rig.cx.executor().advance_clock(VIEWPORT_SAVE_DELAY);
    frames(&mut rig.cx, 1);
    assert_eq!(stored(&rig), panned);
    // Its undo brings back the viewport it had then; the view keeps its
    // own and writes it again.
    rig.key("secondary-z");
    assert_eq!(groups(&rig).len(), 0);
    assert_ne!(stored(&rig), panned, "the undo restored the old one");
    rig.cx.executor().advance_clock(VIEWPORT_SAVE_DELAY);
    frames(&mut rig.cx, 2);
    assert_eq!(stored(&rig), panned);
    assert_eq!(rig.camera().viewport, panned);
}

#[gpui::test]
fn duplicating_no_box_leaves_the_clipboard_alone() {
    let mut rig = open(document());
    let buses = rig.routing.draft().buses.len();
    rig.click(point(400.0, 30.0));
    rig.key("secondary-c");
    // Nothing is selected.
    rig.focus();
    rig.key("secondary-d");
    assert!(!rig.routing.can_undo());
    // A link alone is, between Master and Track 1: it alone is duplicated.
    let links = rig.routing.draft().connections.len();
    rig.click(point(568.0, 24.0));
    rig.key("secondary-d");
    assert_eq!(rig.routing.draft().buses.len(), buses);
    assert_eq!(rig.routing.draft().connections.len(), links + 1);
    // What was copied is still there to paste.
    rig.key("secondary-v");
    assert_eq!(rig.routing.draft().buses.len(), buses + 1);
}

#[gpui::test]
fn a_cancelled_drag_puts_the_box_back() {
    let mut rig = open(document());
    let input = Item::Node(NodeRef::Input(rig.routing.draft().inputs[0].id));
    let drawn = |rig: &Rig| {
        rig.view
            .read_with(&rig.cx, |v, _| v.scene().node(input).unwrap().rect.min)
    };
    let to = rig.screen(point(130.0, 47.0));
    let cancels: [fn(&mut Rig, gpui::Point<gpui::Pixels>); 3] = [
        |rig, _| rig.key("escape"),
        |rig, at| rig.press(MouseButton::Right, at, Modifiers::none()),
        |rig, at| rig.press(MouseButton::Middle, at, Modifiers::none()),
    ];
    for (which, cancel) in cancels.into_iter().enumerate() {
        rig.focus();
        let from = rig.screen(point(30.0, 10.0));
        rig.press(MouseButton::Left, from, Modifiers::none());
        rig.move_to(MouseButton::Left, to);
        frames(&mut rig.cx, 1);
        assert!(close(drawn(&rig), point(96.0, 32.0)), "dragged, {which}");
        cancel(&mut rig, to);
        frames(&mut rig.cx, 1);
        assert!(close(drawn(&rig), point(0.0, 0.0)), "back, {which}");
        rig.release(MouseButton::Left, to);
        assert!(close(drawn(&rig), point(0.0, 0.0)), "released, {which}");
        rig.key("escape");
    }
    assert!(!rig.routing.can_undo(), "nothing was moved");
}
