//! A strip's name and colour in a headless window (ADR-0182): the
//! Production view at 1440 x 900 over in-memory services and an
//! in-memory audio routing, drawn into memory, nothing on screen. Each
//! change is checked in the routing's draft, undone in one step, and
//! read again after a restart.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Point, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_meters::NoMeterLevels;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::defaults::TRACK_COLORS;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState, NodeRef};

use super::label::{BAD_LABEL, SWATCHES};
use super::panel::MixerPanel;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    _view: Entity<ProductionView>,
    panel: Entity<MixerPanel>,
    routing: Arc<AudioRoutingService>,
    repository: Arc<InMemoryAudioRoutingRepository>,
}

fn open_with(repository: Arc<InMemoryAudioRoutingRepository>) -> Rig {
    let routing = Arc::new(
        AudioRoutingService::open(repository.clone(), Arc::new(UnavailablePresetCodec))
            .expect("the routing opens"),
    );
    let mut app = TestAppContext::single();
    let services = UiServices::in_memory();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::clone(&routing)),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::new(NoMeterLevels),
            unavailable: String::new(),
            preset_files: services.audio.preset_files.clone(),
        },
        ..services
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 30);
    let panel = view.read_with(&cx, |view, _| view.mixer.clone());
    Rig {
        cx,
        _view: view,
        panel,
        routing,
        repository,
    }
}

fn open() -> Rig {
    open_with(Arc::new(InMemoryAudioRoutingRepository::with(
        AudioRoutingState {
            document: default_document(),
            presets: Vec::new(),
            effect_presets: Vec::new(),
        },
    )))
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key`, then let the frames go by.
fn press(rig: &mut Rig, key: &'static str) {
    rig.cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
        is_held: false,
        prefer_character_input: false,
    });
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
}

fn type_text(rig: &mut Rig, text: &str) {
    rig.cx.simulate_input(text);
    frames(&mut rig.cx, 1);
}

fn center(rig: &mut Rig, selector: String) -> Point<gpui::Pixels> {
    rig.cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("the element is drawn")
        .center()
}

fn click(rig: &mut Rig, selector: String) {
    let at = center(rig, selector);
    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
}

/// Two clicks at `at`, the second counted as a double click.
fn double_click(rig: &mut Rig, at: Point<gpui::Pixels>) {
    for count in 1..=2 {
        rig.cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        rig.cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
        });
    }
    frames(&mut rig.cx, 2);
}

fn index_of(rig: &Rig, node: NodeRef) -> usize {
    rig.panel.read_with(&rig.cx, |panel, _| {
        panel
            .strips
            .iter()
            .position(|row| row.node == node)
            .expect("the strip is shown")
    })
}

fn menu_open(rig: &Rig) -> Option<NodeRef> {
    rig.panel
        .read_with(&rig.cx, |panel, _| panel.label.menu.map(|menu| menu.node))
}

fn field_open(rig: &Rig) -> Option<NodeRef> {
    rig.panel.read_with(&rig.cx, |panel, _| {
        panel.label.field.as_ref().map(|field| field.node)
    })
}

fn label_focused(rig: &mut Rig, index: usize) -> bool {
    let focus = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].focus.label.clone());
    rig.cx.update(|window, _| focus.is_focused(window))
}

fn shown_name(rig: &Rig, index: usize) -> String {
    rig.panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].name.to_string())
}

fn undo(rig: &mut Rig) {
    press(
        rig,
        if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        },
    );
}

#[gpui::test]
fn a_track_strip_is_renamed_from_its_name_and_the_label_is_kept() {
    let mut rig = open();
    let track = NodeRef::Track(rig.routing.draft().tracks[1].id);
    let index = index_of(&rig, track);

    // A click opens the menu on Rename…, which opens the field.
    click(&mut rig, format!("mixer-label-{index}"));
    assert_eq!(menu_open(&rig), Some(track));
    click(&mut rig, "mixer-label-item-0".to_owned());
    assert_eq!(menu_open(&rig), None);
    assert_eq!(field_open(&rig), Some(track));
    // The name is selected: typing replaces it, and keys the mixer and
    // Production take elsewhere (Space, 0, M) go to the field.
    type_text(&mut rig, " Voice 0 M ");
    press(&mut rig, "enter");
    assert_eq!(field_open(&rig), None);
    assert_eq!(rig.routing.draft().tracks[1].name, "Voice 0 M");
    assert_eq!(shown_name(&rig, index), "Voice 0 M");
    assert!(
        label_focused(&mut rig, index),
        "the focus is back on the name"
    );

    // One undo step, from the mixer.
    undo(&mut rig);
    frames(&mut rig.cx, 2);
    assert_eq!(rig.routing.draft().tracks[1].name, "Track 2");
    assert_eq!(shown_name(&rig, index), "Track 2");

    // F2 on the name opens the field; Escape leaves the name as it was.
    rig.panel.update_in(&mut rig.cx, |panel, window, cx| {
        let focus = panel.strips[index].focus.label.clone();
        window.focus(&focus, cx);
    });
    press(&mut rig, "f2");
    assert_eq!(field_open(&rig), Some(track));
    type_text(&mut rig, "Ignored");
    press(&mut rig, "escape");
    assert_eq!(field_open(&rig), None);
    assert_eq!(rig.routing.draft().tracks[1].name, "Track 2");

    // A double click opens it too; a blank name is refused with the
    // reason and the field stays open.
    let at = center(&mut rig, format!("mixer-label-{index}"));
    double_click(&mut rig, at);
    assert_eq!(field_open(&rig), Some(track));
    assert_eq!(menu_open(&rig), None);
    type_text(&mut rig, "   ");
    press(&mut rig, "enter");
    assert_eq!(field_open(&rig), Some(track));
    let error = rig.panel.read_with(&rig.cx, |panel, _| panel.error.clone());
    assert_eq!(
        error.as_deref(),
        Some(crate::locale::text(
            BAD_LABEL,
            crate::locale::Language::English
        ))
    );
    type_text(&mut rig, "Commentary");
    press(&mut rig, "enter");
    assert_eq!(rig.routing.draft().tracks[1].name, "Commentary");
    let error = rig.panel.read_with(&rig.cx, |panel, _| panel.error.clone());
    assert_eq!(error, None);

    // The label is the track's name after a restart.
    let repository = rig.repository.clone();
    drop(rig);
    let rig = open_with(repository);
    assert_eq!(rig.routing.draft().tracks[1].name, "Commentary");
    assert_eq!(shown_name(&rig, index), "Commentary");
}

#[gpui::test]
fn an_input_strip_takes_a_colour_from_the_keyboard_and_goes_back_to_none() {
    let mut rig = open();
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    let index = index_of(&rig, input);
    let red = SWATCHES
        .iter()
        .position(|(name, _)| *name == crate::locale::Key::ColourRed)
        .unwrap();
    assert_eq!(rig.routing.draft().inputs[0].color, None);

    // Enter on the focused name opens the menu with the focus in it; the
    // arrows move to Red (after Rename… and the colours before it).
    rig.panel.update_in(&mut rig.cx, |panel, window, cx| {
        let focus = panel.strips[index].focus.label.clone();
        window.focus(&focus, cx);
    });
    press(&mut rig, "enter");
    assert_eq!(menu_open(&rig), Some(input));
    for _ in 0..=red {
        press(&mut rig, "down");
    }
    press(&mut rig, "enter");
    assert_eq!(menu_open(&rig), None);
    assert!(label_focused(&mut rig, index));
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));
    let drawn = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].color);
    assert_eq!(drawn, Some(super::rows::swatch(TRACK_COLORS[3])));
    undo(&mut rig);
    frames(&mut rig.cx, 2);
    assert_eq!(rig.routing.draft().inputs[0].color, None);
    let drawn = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].color);
    assert_eq!(drawn, None);

    // By pointer, kept after a restart.
    click(&mut rig, format!("mixer-label-{index}"));
    click(&mut rig, format!("mixer-label-item-{}", red + 1));
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));
    let repository = rig.repository.clone();
    drop(rig);
    let mut rig = open_with(repository);
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));

    // No colour, the last entry of an input's menu (End), clears it.
    rig.panel.update_in(&mut rig.cx, |panel, window, cx| {
        let focus = panel.strips[index].focus.label.clone();
        window.focus(&focus, cx);
    });
    press(&mut rig, "space");
    assert_eq!(menu_open(&rig), Some(input));
    press(&mut rig, "end");
    let highlighted = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.label.menu.map(|menu| menu.highlighted)
    });
    assert_eq!(highlighted, Some(SWATCHES.len() + 1));
    press(&mut rig, "enter");
    assert_eq!(rig.routing.draft().inputs[0].color, None);
}

#[gpui::test]
fn a_bus_strip_has_no_entry_to_lose_its_colour_and_escape_closes_the_menu() {
    let mut rig = open();
    let master = NodeRef::Bus(rig.routing.draft().master().unwrap().id);
    let index = index_of(&rig, master);
    click(&mut rig, format!("mixer-label-{index}"));
    assert_eq!(menu_open(&rig), Some(master));
    // Rename… and the seven colours: no "No colour".
    assert!(rig
        .cx
        .debug_bounds(Box::leak(
            format!("mixer-label-item-{}", SWATCHES.len()).into_boxed_str()
        ))
        .is_some());
    assert!(rig
        .cx
        .debug_bounds(Box::leak(
            format!("mixer-label-item-{}", SWATCHES.len() + 1).into_boxed_str()
        ))
        .is_none());
    press(&mut rig, "escape");
    assert_eq!(menu_open(&rig), None);
    assert!(label_focused(&mut rig, index));
    // A second click on the name closes an open menu.
    click(&mut rig, format!("mixer-label-{index}"));
    assert_eq!(menu_open(&rig), Some(master));
    click(&mut rig, format!("mixer-label-{index}"));
    assert_eq!(menu_open(&rig), None);
}
