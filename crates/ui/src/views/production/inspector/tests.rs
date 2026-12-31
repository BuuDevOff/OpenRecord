//! The source inspector in a headless window (ADR-0040, ADR-0144): a
//! view holding only the inspector, over an in-memory scene service with
//! one scene placing a color source and a nested scene. Presses, drags
//! and keys go through the window; the checks read the scene from the
//! service, never from the inspector.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, size, Context, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    MouseButton, Point, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::ports::plugin_pictures::PluginPictures;
use openrecord_application::services::scene::{EditLabel, SceneService};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    BlendMode, ChromaKey, ColorCorrection, ImageMask, MaskChannel, SceneCollection, SceneItem,
    SourceFilter,
};
use openrecord_domain::source::{SourceKind, SourceKindTag};
use openrecord_domain::studio::StudioCanvas;

use super::model::{FilterKind, Knob};
use super::{Control, InspectorEvent, SourceInspector, Stop};
use crate::locale::Sentence;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::keys::{REDO_KEYS, UNDO_KEYS};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// The slider of the opacity of the item.
const ITEM_OPACITY: Stop = Stop::Knob(Control {
    slot: None,
    knob: Knob::Opacity,
});

/// The window's view: the inspector, and how often it said it closed.
struct Host {
    inspector: Entity<SourceInspector>,
    closed: usize,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().p(px(20.0)).child(self.inspector.clone())
    }
}

pub(super) struct Rig {
    pub(super) cx: VisualTestContext,
    host: Entity<Host>,
    pub(super) inspector: Entity<SourceInspector>,
    pub(super) service: Arc<SceneService>,
    pub(super) scene: SceneId,
    /// The item placing the color source.
    pub(super) item: SceneItemId,
    /// The item placing a nested scene.
    nested: SceneItemId,
}

pub(super) fn frames(cx: &mut VisualTestContext, count: u32) {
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
    cx.run_until_parked();
}

fn key_up(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    cx.run_until_parked();
}

/// Press and release `key`, then let a frame draw.
fn press(rig: &mut Rig, key: &'static str) {
    key_down(&mut rig.cx, key, false);
    key_up(&mut rig.cx, key);
    frames(&mut rig.cx, 1);
}

fn press_times(rig: &mut Rig, key: &'static str, times: usize) {
    for _ in 0..times {
        press(rig, key);
    }
}

/// The inspector over a fresh scene, open on the color source's item.
fn open() -> Rig {
    open_on(Arc::new(SceneService::in_memory()))
}

/// [`open`] over `service`, whose collection must be empty.
fn open_on(service: Arc<SceneService>) -> Rig {
    open_showing(service, SourceKindTag::Color.default_kind(), None)
}

/// The same with a source of `kind` in the place of the color, and what the
/// plugins show.
pub(super) fn open_showing(
    service: Arc<SceneService>,
    kind: SourceKind,
    plugins: Option<Arc<dyn PluginPictures>>,
) -> Rig {
    let mut app = TestAppContext::single();
    let scene = service.add_scene(Some("Main")).expect("a scene");
    let other = service.add_scene(Some("Overlay")).expect("a scene");
    let (_, item) = service
        .add_source(scene, kind, Some("Backdrop"))
        .expect("a source");
    let nested = service
        .add_nested_scene(scene, other)
        .expect("a nested scene");
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.plugin_pictures = plugins;
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(640.0), px(900.0)), |_, cx| {
        let inspector = cx.new(SourceInspector::new);
        cx.subscribe(
            &inspector,
            |host: &mut Host, _, event: &InspectorEvent, _| {
                if *event == InspectorEvent::Closed {
                    host.closed += 1;
                }
            },
        )
        .detach();
        Host {
            inspector,
            closed: 0,
        }
    });
    let host = window
        .root(&mut app)
        .expect("the window's root is the host");
    let cx = VisualTestContext::from_window(window.into(), &app);
    let inspector = host.read_with(&cx, |host, _| host.inspector.clone());
    cx.run_until_parked();
    let mut rig = Rig {
        cx,
        host,
        inspector,
        service,
        scene,
        item,
        nested,
    };
    inspect(&mut rig, item);
    rig
}

fn inspect(rig: &mut Rig, item: SceneItemId) {
    let (inspector, scene) = (rig.inspector.clone(), rig.scene);
    rig.cx.update(|window, cx| {
        inspector.update(cx, |inspector, cx| {
            inspector.open(scene, ItemOn::pc(item), window, cx);
        });
    });
    frames(&mut rig.cx, 3);
}

fn snapshot(rig: &Rig) -> Arc<SceneCollection> {
    rig.service.snapshot()
}

fn item(rig: &Rig) -> SceneItem {
    snapshot(rig)
        .item(rig.scene, rig.item)
        .expect("the item")
        .clone()
}

fn click(rig: &mut Rig, selector: &'static str) {
    let at = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
}

/// The stop that has the focus.
fn focused(rig: &mut Rig) -> Option<Stop> {
    let inspector = rig.inspector.clone();
    rig.cx.update(|window, cx| {
        let inspector = inspector.read(cx);
        inspector
            .stops
            .iter()
            .find(|(_, focus)| focus.is_focused(window))
            .map(|(stop, _)| *stop)
    })
}

/// Undo with the keys, `count` times.
fn undo(rig: &mut Rig, count: usize) {
    for _ in 0..count {
        press(rig, UNDO_KEYS[0]);
    }
}

fn brightness(rig: &Rig, slot: usize) -> f32 {
    match &item(rig).filters[slot] {
        SourceFilter::ColorCorrection(correction) => correction.brightness,
        other => panic!("not a color correction: {other:?}"),
    }
}

/// Where `position` (0 at the start) falls on the slider drawn for
/// `selector`: its knob stops half a knob from each end.
fn on_slider(rig: &mut Rig, selector: &'static str) -> impl Fn(f32) -> Point<gpui::Pixels> {
    let bounds = rig
        .cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    let left = f32::from(bounds.origin.x);
    let width = f32::from(bounds.size.width);
    let y = bounds.center().y;
    move |position| Point::new(px(left + 5.0 + position * (width - 10.0)), y)
}

#[test]
fn presses_edit_the_scene_through_the_service_and_undo_restores_each_step() {
    let mut rig = open();
    let start = snapshot(&rig);

    click(&mut rig, "inspector-blend-2");
    assert_eq!(item(&rig).blend, BlendMode::Multiply);
    assert_eq!(rig.service.undo_label(), Some(EditLabel::BlendItem));

    click(&mut rig, "inspector-add-0");
    click(&mut rig, "inspector-add-1");
    click(&mut rig, "inspector-add-2");
    let added = item(&rig);
    assert_eq!(
        added.filters,
        [
            SourceFilter::ColorCorrection(ColorCorrection::default()),
            SourceFilter::ChromaKey(ChromaKey::default()),
            SourceFilter::ImageMask(ImageMask::default()),
        ]
    );
    assert!(rig.cx.debug_bounds("inspector-filter-2").is_some());

    // Switch the chroma key off, then move it to the front: its switch
    // goes with it.
    click(&mut rig, "inspector-switch-1");
    assert!(item(&rig).disabled_filters.contains(1));
    click(&mut rig, "inspector-up-1");
    let moved = item(&rig);
    assert_eq!(
        FilterKind::of(&moved.filters[0]),
        Some(FilterKind::ChromaKey)
    );
    assert!(moved.disabled_filters.contains(0));
    assert!(!moved.disabled_filters.contains(1));

    // A swatch sets the key colour; the mask takes its channel and
    // invert switch once the panel is scrolled down to it, as the wheel
    // would.
    click(&mut rig, "inspector-swatch-0-1");
    reveal(&mut rig, 2);
    click(&mut rig, "inspector-channel-2-1");
    click(&mut rig, "inspector-invert-2");
    let edited = item(&rig);
    assert!(matches!(
        &edited.filters[0],
        SourceFilter::ChromaKey(key) if key.key == [0, 0, 255]
    ));
    assert_eq!(
        edited.filters[2],
        SourceFilter::ImageMask(ImageMask {
            file: None,
            channel: MaskChannel::Luma,
            invert: true,
        })
    );

    // Remove the color correction.
    click(&mut rig, "inspector-remove-1");
    assert_eq!(item(&rig).filters.len(), 2);
    assert_eq!(rig.service.undo_label(), Some(EditLabel::RemoveFilter));

    // Undo from the inspector, one step per press: remove, invert,
    // channel, swatch, move, switch, three adds, blend.
    undo(&mut rig, 1);
    assert_eq!(item(&rig).filters.len(), 3);
    assert!(rig.cx.debug_bounds("inspector-filter-2").is_some());
    undo(&mut rig, 4);
    assert_eq!(item(&rig), added_with_switch(&added));
    undo(&mut rig, 5);
    assert_eq!(*snapshot(&rig), *start);
    assert!(rig.cx.debug_bounds("inspector-filter-0").is_none());
    let blend_shown = rig.inspector.read_with(&rig.cx, |inspector, _| {
        inspector.shown.as_ref().map(|s| s.blend)
    });
    assert_eq!(
        blend_shown,
        Some(BlendMode::Normal),
        "the inspector redraws"
    );

    // Redo walks forward again.
    press(&mut rig, REDO_KEYS[0]);
    assert_eq!(item(&rig).blend, BlendMode::Multiply);
}

/// Scroll the inspector so that the card of filter `slot` shows.
fn reveal(rig: &mut Rig, slot: usize) {
    rig.inspector.read_with(&rig.cx, |inspector, _| {
        inspector.reveal(Stop::Switch(slot));
    });
    frames(&mut rig.cx, 2);
}

/// `added` with its chroma key, at index 1, switched off.
fn added_with_switch(added: &SceneItem) -> SceneItem {
    SceneItem {
        disabled_filters: added.disabled_filters.with(1, true),
        ..added.clone()
    }
}

#[test]
fn a_slider_drag_and_a_held_key_are_one_undo_step_each() {
    let mut rig = open();
    click(&mut rig, "inspector-add-0");
    let depth = rig.service.undo_depth();

    // A drag from the middle to the right end: brightness 1, one step.
    let at = on_slider(&mut rig, "inspector-knob-0-Brightness");
    rig.cx
        .simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    rig.cx.run_until_parked();
    assert!(brightness(&rig, 0).abs() < 1e-6, "the middle is 0");
    for step in 1..=10_u8 {
        let position = 0.5 + 0.5 * f32::from(step) / 10.0;
        rig.cx
            .simulate_mouse_move(at(position), MouseButton::Left, Modifiers::none());
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(1.0), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((brightness(&rig, 0) - 1.0).abs() < 1e-6);
    assert_eq!(rig.service.undo_depth(), depth + 1, "the drag is one step");
    assert_eq!(
        focused(&mut rig),
        Some(Stop::Knob(Control {
            slot: Some(0),
            knob: Knob::Brightness,
        })),
        "a press takes the focus"
    );

    // Left held down for five repeats: six hundredths down, one step.
    key_down(&mut rig.cx, "left", false);
    for _ in 0..5 {
        key_down(&mut rig.cx, "left", true);
    }
    key_up(&mut rig.cx, "left");
    frames(&mut rig.cx, 1);
    assert!(
        (brightness(&rig, 0) - 0.94).abs() < 1e-4,
        "{}",
        brightness(&rig, 0)
    );
    assert_eq!(
        rig.service.undo_depth(),
        depth + 2,
        "the held key is one step"
    );

    // Undo takes back the held key, then the drag.
    undo(&mut rig, 1);
    assert!((brightness(&rig, 0) - 1.0).abs() < 1e-6);
    undo(&mut rig, 1);
    assert!(brightness(&rig, 0).abs() < 1e-6);
    assert_eq!(rig.service.undo_depth(), depth);

    // A double click puts a slider back to a new filter's value.
    rig.service
        .set_item_filter(
            rig.scene,
            rig.item,
            0,
            SourceFilter::ColorCorrection(ColorCorrection {
                gamma: 3.0,
                ..ColorCorrection::default()
            }),
            None,
        )
        .expect("an edit");
    frames(&mut rig.cx, 2);
    let gamma = on_slider(&mut rig, "inspector-knob-0-Gamma")(0.9);
    rig.cx.simulate_event(gpui::MouseDownEvent {
        position: gamma,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    rig.cx.simulate_event(gpui::MouseUpEvent {
        position: gamma,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 1,
    });
    rig.cx.simulate_event(gpui::MouseDownEvent {
        position: gamma,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    rig.cx.simulate_event(gpui::MouseUpEvent {
        position: gamma,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
    });
    frames(&mut rig.cx, 2);
    assert_eq!(
        item(&rig).filters[0],
        SourceFilter::ColorCorrection(ColorCorrection::default())
    );
}

#[test]
fn every_control_is_reached_with_tab_and_works_from_the_keyboard() {
    let mut rig = open();
    // Opening focuses the current blend mode.
    assert_eq!(focused(&mut rig), Some(Stop::Blend(BlendMode::Normal)));

    // Tab walks the blend modes, the opacity, the Add buttons, the animation, and
    // round to Close.
    let mut walk = Vec::new();
    for _ in 0..10 {
        press(&mut rig, "tab");
        walk.push(focused(&mut rig).expect("a stop has the focus"));
    }
    assert_eq!(
        walk,
        [
            Stop::Blend(BlendMode::Additive),
            Stop::Blend(BlendMode::Multiply),
            Stop::Blend(BlendMode::Screen),
            ITEM_OPACITY,
            Stop::Add(FilterKind::ColorCorrection),
            Stop::Add(FilterKind::ChromaKey),
            Stop::Add(FilterKind::ImageMask),
            Stop::Animation(0),
            Stop::Close,
            Stop::Blend(BlendMode::Normal),
        ]
    );
    press(&mut rig, "shift-tab");
    assert_eq!(focused(&mut rig), Some(Stop::Close));

    // Space picks Screen; Enter adds a chroma key, whose switch takes the
    // focus.
    press_times(&mut rig, "shift-tab", 6);
    assert_eq!(focused(&mut rig), Some(Stop::Blend(BlendMode::Screen)));
    press(&mut rig, "space");
    assert_eq!(item(&rig).blend, BlendMode::Screen);
    for _ in 0..3 {
        press(&mut rig, "tab");
    }
    assert_eq!(focused(&mut rig), Some(Stop::Add(FilterKind::ChromaKey)));
    press(&mut rig, "enter");
    assert_eq!(
        item(&rig).filters,
        [SourceFilter::ChromaKey(ChromaKey::default())]
    );
    assert_eq!(focused(&mut rig), Some(Stop::Switch(0)));

    // Every control of the card is a stop: switch, Remove (Up and Down
    // are off for a single filter), three swatches, six sliders.
    let mut card = Vec::new();
    for _ in 0..10 {
        press(&mut rig, "tab");
        card.push(focused(&mut rig).expect("a stop has the focus"));
    }
    let knob = |knob| {
        Stop::Knob(Control {
            slot: Some(0),
            knob,
        })
    };
    assert_eq!(
        card,
        [
            Stop::Remove(0),
            Stop::Swatch(0, 0),
            Stop::Swatch(0, 1),
            Stop::Swatch(0, 2),
            knob(Knob::KeyRed),
            knob(Knob::KeyGreen),
            knob(Knob::KeyBlue),
            knob(Knob::Similarity),
            knob(Knob::Smoothness),
            knob(Knob::Spill),
        ]
    );

    // The slider takes End, Home and Page Down; each press is a step.
    press(&mut rig, "end");
    let spill = |rig: &Rig| match &item(rig).filters[0] {
        SourceFilter::ChromaKey(key) => key.spill,
        other => panic!("not a key: {other:?}"),
    };
    assert!((spill(&rig) - 1.0).abs() < 1e-6);
    press(&mut rig, "pagedown");
    assert!((spill(&rig) - 0.9).abs() < 1e-4);
    press(&mut rig, "home");
    assert!(spill(&rig).abs() < 1e-6);

    // Back to the switch: Space turns the filter off.
    for _ in 0..9 {
        press(&mut rig, "shift-tab");
    }
    press(&mut rig, "shift-tab");
    assert_eq!(focused(&mut rig), Some(Stop::Switch(0)));
    press(&mut rig, "space");
    assert!(item(&rig).disabled_filters.contains(0));

    // Remove from the keyboard: the focus goes to the first Add button.
    press(&mut rig, "tab");
    assert_eq!(focused(&mut rig), Some(Stop::Remove(0)));
    press(&mut rig, "enter");
    assert_eq!(item(&rig).filters.len(), 0);
    assert_eq!(
        focused(&mut rig),
        Some(Stop::Add(FilterKind::ColorCorrection))
    );

    // The focus ring shows on the control the keyboard is on.
    assert!(rig.cx.debug_bounds("focus-ring").is_some());

    // Escape closes the inspector and tells its host.
    press(&mut rig, "escape");
    let (target, closed) = (
        rig.inspector
            .read_with(&rig.cx, |inspector, _| inspector.target()),
        rig.host.read_with(&rig.cx, |host, _| host.closed),
    );
    assert_eq!(target, None);
    assert_eq!(closed, 1);
    assert!(rig.cx.debug_bounds("inspector").is_none());
}

#[test]
fn the_inspector_follows_other_edits_and_closes_when_its_item_goes() {
    let mut rig = open();
    rig.service
        .set_item_blend(rig.scene, rig.item, BlendMode::Additive)
        .expect("an edit");
    rig.service
        .add_item_filter(
            rig.scene,
            rig.item,
            SourceFilter::ImageMask(ImageMask {
                file: Some("C:/masks/oval.png".to_owned()),
                channel: MaskChannel::Alpha,
                invert: false,
            }),
        )
        .expect("an edit");
    frames(&mut rig.cx, 2);
    let shown = rig.inspector.read_with(&rig.cx, |inspector, _| {
        let shown = inspector.shown.as_ref().expect("open");
        (
            shown.blend,
            shown.filters[0]
                .mask
                .as_ref()
                .and_then(|mask| mask.file_name.clone()),
        )
    });
    assert_eq!(shown.0, BlendMode::Additive);
    assert_eq!(
        shown.1.as_deref(),
        Some("oval.png"),
        "the name, not the path"
    );

    // Clear takes the image away; undo puts it back.
    click(&mut rig, "inspector-clear-0");
    assert_eq!(
        item(&rig).filters[0],
        SourceFilter::ImageMask(ImageMask::default())
    );
    assert!(rig.cx.debug_bounds("inspector-clear-0").is_none());
    undo(&mut rig, 1);
    assert!(rig.cx.debug_bounds("inspector-clear-0").is_some());

    // The item goes: the inspector closes.
    rig.service
        .remove_items(rig.scene, &[rig.item])
        .expect("a removal");
    frames(&mut rig.cx, 2);
    let target = rig
        .inspector
        .read_with(&rig.cx, |inspector, _| inspector.target());
    assert_eq!(target, None);
    assert_eq!(rig.host.read_with(&rig.cx, |host, _| host.closed), 1);
    assert!(rig.cx.debug_bounds("inspector").is_none());
}

#[test]
fn a_nested_scene_offers_no_effects_and_a_refused_edit_says_why() {
    let mut rig = open();
    let nested = rig.nested;
    inspect(&mut rig, nested);
    assert!(rig.cx.debug_bounds("inspector").is_some());
    assert!(rig.cx.debug_bounds("inspector-blend-0").is_none());
    assert!(rig.cx.debug_bounds("inspector-add-0").is_none());
    assert_eq!(focused(&mut rig), Some(Stop::Close));

    // Back on the source, a full chain turns the Add buttons off.
    let item_id = rig.item;
    inspect(&mut rig, item_id);
    for _ in 0..openrecord_domain::scene::limits::MAX_FILTERS {
        rig.service
            .add_item_filter(
                rig.scene,
                rig.item,
                SourceFilter::ColorCorrection(ColorCorrection::default()),
            )
            .expect("room in the chain");
    }
    frames(&mut rig.cx, 2);
    let depth = rig.service.undo_depth();
    click(&mut rig, "inspector-add-1");
    assert_eq!(
        rig.service.undo_depth(),
        depth,
        "a full chain takes no more"
    );

    // An edit the scene refuses shows why, here a filter past the chain,
    // as a press racing another change would ask for.
    let inspector = rig.inspector.clone();
    rig.cx.update(|_, cx| {
        inspector.update(cx, |inspector, cx| inspector.remove_filter(99, cx));
    });
    frames(&mut rig.cx, 1);
    let notice = rig.inspector.read_with(&rig.cx, |inspector, _| {
        inspector.notice.as_ref().map(Sentence::said)
    });
    assert!(
        notice.is_some_and(|notice| notice.starts_with("The change was not applied")),
        "a refusal is reported"
    );
    assert!(rig.cx.debug_bounds("inspector-notice").is_some());
}

#[test]
fn the_production_tab_opens_the_inspector_on_the_selected_item() {
    let mut app = TestAppContext::single();
    let service = Arc::new(SceneService::in_memory());
    let scene = service.add_scene(Some("Main")).expect("a scene");
    let (_, first) = service
        .add_source(scene, SourceKindTag::Color.default_kind(), Some("Backdrop"))
        .expect("a source");
    let (_, second) = service
        .add_source(scene, SourceKindTag::Color.default_kind(), Some("Frame"))
        .expect("a source");
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 10);

    // Nothing selected: the keys open nothing.
    let inspect = super::INSPECT_KEYS[0];
    key_down(&mut cx, inspect, false);
    key_up(&mut cx, inspect);
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("inspector").is_none());

    // Two items selected: still nothing; one: the inspector opens on it.
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    rail.update(&mut cx, |rail, cx| {
        rail.select_from_canvas(ItemOn::pc(first), cx);
        rail.toggle_from_canvas(ItemOn::pc(second), cx);
    });
    frames(&mut cx, 2);
    key_down(&mut cx, inspect, false);
    key_up(&mut cx, inspect);
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("inspector").is_none());
    rail.update(&mut cx, |rail, cx| {
        rail.clear_from_canvas(StudioCanvas::Pc, cx);
        rail.select_from_canvas(ItemOn::pc(second), cx);
    });
    frames(&mut cx, 2);
    key_down(&mut cx, inspect, false);
    key_up(&mut cx, inspect);
    frames(&mut cx, 3);
    let inspector = view.read_with(&cx, |view, _| view.inspector.clone());
    assert_eq!(
        inspector.read_with(&cx, |inspector, _| inspector.target()),
        Some((scene, second))
    );
    assert!(cx.debug_bounds("inspector").is_some());

    // A press in the floating panel edits the scene.
    let at = cx
        .debug_bounds("inspector-blend-3")
        .expect("the blend modes are drawn")
        .center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    frames(&mut cx, 2);
    let blend = service
        .snapshot()
        .item(scene, second)
        .expect("the item")
        .blend;
    assert_eq!(blend, BlendMode::Screen);

    // Escape closes it.
    key_down(&mut cx, "escape", false);
    key_up(&mut cx, "escape");
    frames(&mut cx, 2);
    assert!(cx.debug_bounds("inspector").is_none());

    // From the rail's source list, where a press on a row leaves the
    // focus, the keys open the inspector on that row's item.
    let row: &'static str = Box::leak(format!("source-row-{}", first.get()).into_boxed_str());
    let at = cx.debug_bounds(row).expect("the row is drawn").center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    frames(&mut cx, 2);
    assert_eq!(
        rail.read_with(&cx, |rail, _| rail.selected_on(StudioCanvas::Pc).to_vec()),
        [first]
    );
    key_down(&mut cx, inspect, false);
    key_up(&mut cx, inspect);
    frames(&mut cx, 3);
    assert_eq!(
        inspector.read_with(&cx, |inspector, _| inspector.target()),
        Some((scene, first))
    );
    assert!(cx.debug_bounds("inspector").is_some());
}

/// Identifiers are per collection (ADR-0129): a copy of the open
/// collection holds the same numbers. After a switch to the copy, the
/// inspector closes rather than show and edit the copy's item.
#[test]
fn a_collection_switch_closes_the_inspector() {
    use openrecord_application::in_memory::InMemorySceneLibrary;
    use openrecord_application::services::scene::SceneCollections;

    let collections = SceneCollections::open(Arc::new(InMemorySceneLibrary::default()))
        .expect("the library opens")
        .collections;
    let mut rig = open_on(Arc::clone(collections.service()));
    assert_eq!(
        rig.inspector
            .read_with(&rig.cx, |inspector, _| inspector.target()),
        Some((rig.scene, rig.item))
    );
    let copy = collections.duplicate(None).expect("the copy is made");
    collections.switch(&copy).expect("the copy opens");
    frames(&mut rig.cx, 2);

    // The copy has an item of the same number, which stays as it was.
    let before = item(&rig);
    assert_eq!(
        rig.inspector
            .read_with(&rig.cx, |inspector, _| inspector.target()),
        None
    );
    assert_eq!(rig.host.read_with(&rig.cx, |host, _| host.closed), 1);
    press(&mut rig, "right");
    assert_eq!(item(&rig), before);
    assert_eq!(rig.service.undo_depth(), 0);
}

#[test]
fn the_opacity_slider_of_an_item_is_one_step_and_no_filter() {
    let mut rig = open();
    let depth = rig.service.undo_depth();
    let at = on_slider(&mut rig, "inspector-opacity");
    rig.cx
        .simulate_mouse_down(at(1.0), MouseButton::Left, Modifiers::none());
    for step in 1..=5_u8 {
        let position = 1.0 - f32::from(step) / 10.0;
        rig.cx
            .simulate_mouse_move(at(position), MouseButton::Left, Modifiers::none());
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(0.5), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    let item = |rig: &Rig| {
        let snapshot = rig.service.snapshot();
        snapshot.item(rig.scene, rig.item).unwrap().clone()
    };
    assert!((item(&rig).opacity - 0.5).abs() < 1e-6);
    assert_eq!(item(&rig).filters, []);
    assert_eq!(rig.service.undo_depth(), depth + 1, "the drag is one step");
    assert_eq!(rig.service.undo_label(), Some(EditLabel::OpacityItem));

    // The keys move it too, and undo gives back the whole of it.
    press(&mut rig, "left");
    assert!((item(&rig).opacity - 0.49).abs() < 1e-6);
    assert_eq!(rig.service.undo_depth(), depth + 2);
    rig.service.undo().unwrap();
    rig.service.undo().unwrap();
    frames(&mut rig.cx, 1);
    assert!((item(&rig).opacity - 1.0).abs() < f32::EPSILON);
}

#[test]
fn an_opacity_set_on_the_mobile_canvas_is_of_that_canvas_alone() {
    let mut rig = open();
    let (scene, item) = (rig.scene, ItemOn::new(StudioCanvas::Mobile, rig.item));
    rig.cx.update(|window, cx| {
        rig.inspector
            .update(cx, |inspector, cx| inspector.open(scene, item, window, cx));
    });
    frames(&mut rig.cx, 2);
    let depth = rig.service.undo_depth();
    let at = on_slider(&mut rig, "inspector-opacity");
    rig.cx
        .simulate_mouse_down(at(0.8), MouseButton::Left, Modifiers::none());
    for position in [0.6, 0.4, 0.2] {
        rig.cx
            .simulate_mouse_move(at(position), MouseButton::Left, Modifiers::none());
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(0.2), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(rig.service.undo_depth(), depth + 1);
    let snapshot = rig.service.snapshot();
    let main = snapshot.scene(scene).unwrap();
    assert!((main.items[0].opacity - 1.0).abs() < f32::EPSILON);
    let own = &main.items_on(StudioCanvas::Mobile)[0];
    assert!((own.opacity - 0.2).abs() < 1e-6);
    // It goes on with the item the canvas has now, and back by an undo.
    let target = |rig: &Rig| rig.inspector.read_with(&rig.cx, |i, _| i.target());
    assert_eq!(target(&rig), Some((scene, own.id)));
    rig.service.undo().unwrap();
    frames(&mut rig.cx, 1);
    assert_eq!(target(&rig), Some((scene, rig.item)));
}

#[test]
fn the_inspector_says_in_how_many_places_its_source_is_used() {
    let mut rig = open();
    let said = |rig: &Rig| {
        rig.inspector.read_with(&rig.cx, |inspector, _| {
            inspector.shown.as_ref().unwrap().instances.clone()
        })
    };
    assert_eq!(said(&rig), None);
    let copy = rig.service.duplicate_item(rig.scene, rig.item).unwrap();
    frames(&mut rig.cx, 1);
    let words = "This source is used in 2 places. What you set here is for this one only.";
    assert_eq!(said(&rig).as_deref(), Some(words));
    assert!(rig.cx.debug_bounds("inspector-instances").is_some());
    rig.service.remove_items(rig.scene, &[copy]).unwrap();
    frames(&mut rig.cx, 1);
    assert_eq!(said(&rig), None);
}

fn timeline(rig: &Rig, item: SceneItemId) -> Option<openrecord_domain::scene::Timeline> {
    let collection = rig.service.snapshot();
    collection.item(rig.scene, item).unwrap().timeline.clone()
}

/// Press Tab until the animation's stop `index` has the focus.
fn tab_to_animation(rig: &mut Rig, index: usize) {
    for _ in 0..80 {
        let there = rig.cx.update(|window, cx| {
            let inspector = rig.inspector.read(cx);
            let stop = inspector.stops.get(&Stop::Animation(index));
            stop.is_some_and(|focus| focus.is_focused(window))
        });
        if there {
            return;
        }
        press(rig, "tab");
    }
    panic!("Tab never reached the animation's stop {index}");
}

/// An animation made with the keyboard: a first key, a second one between it
/// and the end, its numbers, then gone again (ADR-0463).
#[test]
fn an_animation_is_made_and_removed_with_the_keyboard() {
    let mut rig = open();
    let item = rig.item;
    tab_to_animation(&mut rig, 0);
    press(&mut rig, "enter");
    let made = timeline(&rig, item).expect("an animation");
    assert_eq!(made.keys.len(), 1);
    assert!(made.keys[0].opacity.abs() < f32::EPSILON, "it appears");
    assert!(made.on_start);

    // Play, then Add a key: half way to the end, where the item is then.
    tab_to_animation(&mut rig, 1);
    press(&mut rig, "enter");
    let made = timeline(&rig, item).unwrap();
    let times: Vec<u32> = made.keys.iter().map(|key| key.at_ms).collect();
    assert_eq!(times, [0, 500]);
    assert!((made.keys[1].opacity - 0.5).abs() < 1e-3);

    // The keys, then the time and the way right of the second one.
    tab_to_animation(&mut rig, 4);
    rig.cx.simulate_input("5");
    press(&mut rig, "enter");
    let made = timeline(&rig, item).unwrap();
    assert!((made.keys[1].offset.x - 5.0).abs() < 1.0 || made.keys[1].offset.x > 5.0);

    // One undo step each.
    assert_eq!(rig.service.undo_label(), Some(EditLabel::AnimateItem));
    rig.service.undo().unwrap();
    frames(&mut rig.cx, 2);
    assert!(timeline(&rig, item).unwrap().keys[1].offset.x.abs() < f32::EPSILON);

    // The last stop removes the animation.
    let last = rig.inspector.read_with(&rig.cx, |inspector, cx| {
        inspector.animation.read(cx).stops(cx).len() - 1
    });
    tab_to_animation(&mut rig, last);
    press(&mut rig, "enter");
    assert_eq!(timeline(&rig, item), None);
    assert!(rig.cx.debug_bounds("animation-keys").is_none());
}

/// A nested scene has no opacity: its first key is of its size, and the
/// opacity is not offered.
#[test]
fn a_nested_scene_grows_and_has_no_opacity() {
    let mut rig = open();
    let (nested, scene) = (rig.nested, rig.scene);
    rig.cx.update(|window, cx| {
        rig.inspector.update(cx, |inspector, cx| {
            inspector.open(scene, ItemOn::new(StudioCanvas::Pc, nested), window, cx);
        });
    });
    frames(&mut rig.cx, 2);
    tab_to_animation(&mut rig, 0);
    press(&mut rig, "enter");
    let made = timeline(&rig, nested).expect("an animation");
    assert!(made.keys[0].size.abs() < f32::EPSILON);
    assert!(rig.cx.debug_bounds("animation-Size").is_some());
    assert!(rig.cx.debug_bounds("animation-Opacity").is_none());
}
