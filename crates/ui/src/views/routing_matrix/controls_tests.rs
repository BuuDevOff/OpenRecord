//! A crosspoint muted from the matrix, and the monitoring buses that feed
//! what leaves the program said under the grid, in a headless window: the
//! view over an in-memory audio routing, drawn into memory, nothing on
//! screen, no audio device.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout, NodeRef, RoutingDocument, TapPoint,
};

use super::separation::{leaks, Fed, Leak};
use super::RoutingMatrixView;
use crate::locale::Language;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    view: Entity<RoutingMatrixView>,
    routing: Arc<AudioRoutingService>,
}

fn open(document: RoutingDocument) -> Rig {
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
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::clone(&routing)),
            ..AudioServices::unavailable("")
        },
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| {
        RoutingMatrixView::new(cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frames(&mut cx, 3);
    Rig { cx, view, routing }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Press and release `key` on the grid, then draw.
fn press(rig: &mut Rig, key: &'static str) {
    let view = rig.view.clone();
    rig.cx.update(|window, cx| {
        let focus = view.read_with(cx, |view, _| view.focus.clone());
        window.focus(&focus, cx);
    });
    let keystroke = Keystroke::parse(key).expect("a keystroke");
    rig.cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    rig.cx.simulate_event(KeyUpEvent { keystroke });
    frames(&mut rig.cx, 1);
}

/// Whether the direct connection from the first source to track
/// `column` of the draft is muted; `None` without one.
fn muted(rig: &Rig, column: usize) -> Option<bool> {
    let document = rig.routing.draft();
    let from = NodeRef::Input(document.inputs[0].id);
    let to = NodeRef::Track(document.tracks[column].id);
    document
        .connections
        .iter()
        .find(|c| c.from == from && c.to == to)
        .map(|c| c.muted)
}

fn drawn(rig: &mut Rig, selector: &'static str) -> bool {
    rig.cx.debug_bounds(selector).is_some()
}

/// The default routing with Desktop Audio connected straight to Track 2.
fn connected() -> RoutingDocument {
    let mut document = default_document();
    let desktop = document.inputs[0].id;
    let second = document.tracks[1].id;
    document
        .matrix_cell_command(desktop, second, true)
        .expect("a new connection")
        .apply(&mut document)
        .expect("the connection applies");
    document
}

#[test]
fn m_and_the_mute_button_mute_a_connected_crosspoint_one_undo_step_each() {
    let mut rig = open(connected());
    press(&mut rig, "right");
    assert_eq!(muted(&rig, 1), Some(false));

    press(&mut rig, "m");
    assert_eq!(muted(&rig, 1), Some(true));
    let said = rig
        .view
        .read_with(&rig.cx, |view, _| view.grid.cell(view.cursor).cloned())
        .expect("the cursor's crosspoint");
    assert!(said.on && said.muted);
    assert!(rig.routing.document().connections.iter().any(|c| c.muted));

    // The button under the grid unmutes it.
    let at = rig
        .cx
        .debug_bounds("matrix-mute")
        .expect("the mute button is drawn")
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(muted(&rig, 1), Some(false));

    // Each was one undo step.
    press(&mut rig, "ctrl-z");
    assert_eq!(muted(&rig, 1), Some(true));
    press(&mut rig, "ctrl-z");
    assert_eq!(muted(&rig, 1), Some(false));
    assert!(!rig.routing.can_undo(), "two mutes, two undo steps");
}

#[test]
fn a_crosspoint_without_a_connection_has_nothing_to_mute() {
    let mut rig = open(default_document());
    let before = rig.routing.draft();
    // Track 1 is reached through Master only.
    press(&mut rig, "m");
    assert_eq!(rig.routing.draft(), before);
    assert!(!rig.routing.can_undo());
    let cell = rig
        .view
        .read_with(&rig.cx, |view, _| view.grid.cell(view.cursor).cloned())
        .expect("the cursor's crosspoint");
    assert!(!cell.on && !cell.muted);
    assert!(drawn(&mut rig, "matrix-mute"));
}

#[test]
fn a_monitoring_bus_feeding_a_track_or_the_stream_is_named_in_every_language() {
    let mut document = default_document();
    let add = document.add_bus_command("Cue", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).expect("the bus");
    let cue = NodeRef::Bus(document.buses.last().expect("the bus").id);
    let master = NodeRef::Bus(document.master().expect("a master").id);
    assert_eq!(leaks(&document), Vec::<Leak>::new());

    let connect = document.connect_command(cue, master, TapPoint::PostFader);
    connect.apply(&mut document).expect("a link");
    let found = leaks(&document);
    assert_eq!(
        found,
        [
            Leak {
                bus: "Cue".into(),
                fed: Fed::Track("Track 1".into()),
            },
            Leak {
                bus: "Cue".into(),
                fed: Fed::Stream,
            },
        ]
    );
    assert_eq!(
        found[0].sentence(Language::English),
        "The monitoring bus Cue feeds Track 1: solo and the monitor's fader would change what \
         it records."
    );
    assert!(found[1]
        .sentence(Language::French)
        .starts_with("Le bus de retour Cue alimente le mix de diffusion"));
}

#[test]
fn the_matrix_says_a_leak_made_elsewhere_and_forgets_it_once_undone() {
    let mut rig = open(default_document());
    assert!(!drawn(&mut rig, "matrix-leak-0"));

    // A monitoring bus wired into Track 3, in another view.
    let add = rig
        .routing
        .draft()
        .add_bus_command("Cue", BusKind::Monitor, ChannelLayout::Stereo);
    rig.routing.edit(&add).expect("the bus is added");
    let cue = NodeRef::Bus(rig.routing.draft().buses.last().expect("the bus").id);
    let third = NodeRef::Track(rig.routing.draft().tracks[2].id);
    let leak = rig
        .routing
        .draft()
        .connect_command(cue, third, TapPoint::PostFader);
    rig.routing.edit(&leak).expect("the link is added");
    frames(&mut rig.cx, 2);
    let shown = rig
        .view
        .read_with(&rig.cx, |view, _| view.grid.leaks.clone());
    assert_eq!(
        shown,
        [Leak {
            bus: "Cue".into(),
            fed: Fed::Track("Track 3".into()),
        }]
    );
    assert!(drawn(&mut rig, "matrix-leak-0"));

    rig.routing.undo().expect("the link is undone");
    frames(&mut rig.cx, 2);
    assert_eq!(
        rig.view.read_with(&rig.cx, |view, _| view.grid.leaks.len()),
        0
    );
    assert!(!drawn(&mut rig, "matrix-leak-0"));
}
