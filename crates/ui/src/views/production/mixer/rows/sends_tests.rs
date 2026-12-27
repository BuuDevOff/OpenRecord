//! A strip's sends in a headless window (ADR-0184): the Production view
//! at 1440 x 900 over in-memory services and an in-memory audio routing,
//! drawn into memory, nothing on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_meters::NoMeterLevels;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::node_editor::duplicate_links_command;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, AuxSend, BusKind, ChannelLayout, NodeRef, RoutingDocument,
    TapPoint,
};

use super::super::fader;
use super::super::panel::MixerPanel;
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
}

/// The default routing with two Aux buses, "Reverb" fed by Desktop
/// Audio before its fader and "Cue" fed after it.
fn with_sends() -> RoutingDocument {
    let mut document = default_document();
    let desktop = NodeRef::Input(document.inputs[0].id);
    for (name, tap) in [("Reverb", TapPoint::PreFader), ("Cue", TapPoint::PostFader)] {
        let bus = document.add_bus_command(name, BusKind::Aux, ChannelLayout::Stereo);
        bus.apply(&mut document).expect("a bus");
        let aux = document.buses.last().expect("the bus").id;
        let send = document
            .add_send_command(desktop, aux, tap)
            .expect("a send");
        send.apply(&mut document).expect("the send");
    }
    document
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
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

/// Desktop Audio's sends as the routing holds them.
fn sends(rig: &Rig) -> Vec<AuxSend> {
    let document = rig.routing.document();
    document.sends_of(NodeRef::Input(document.inputs[0].id))
}

fn db(gain: f32) -> f32 {
    fader::gain_to_db(gain).unwrap_or(f32::NEG_INFINITY)
}

#[test]
fn a_strip_draws_each_of_its_sends_with_its_aux_bus_and_tap() {
    let mut rig = open(with_sends());
    let shown: Vec<(String, String, String)> = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[0]
            .sends
            .iter()
            .map(|send| {
                (
                    send.texts.aux.to_string(),
                    send.texts.tap.to_string(),
                    send.texts.level.to_string(),
                )
            })
            .collect()
    });
    assert_eq!(
        shown,
        [
            ("Reverb".into(), "Pre".into(), "0.0 dB".into()),
            ("Cue".into(), "Post".into(), "0.0 dB".into())
        ]
    );
    for selector in [
        "mixer-send-tap-0-0",
        "mixer-send-level-0-0",
        "mixer-send-mute-0-0",
        "mixer-send-level-0-1",
    ] {
        assert!(rig.cx.debug_bounds(selector).is_some(), "{selector}");
    }
    // Only Desktop Audio sends: no other strip draws a send.
    let others = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[1..]
            .iter()
            .map(|row| row.sends.len())
            .sum::<usize>()
    });
    assert_eq!(others, 0);
    assert!(rig.cx.debug_bounds("mixer-send-level-1-0").is_none());
}

#[test]
fn the_level_takes_the_keyboard_and_a_held_key_is_one_undo_step() {
    let mut rig = open(with_sends());
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[0].sends[0].focus.level.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);

    // One press, then the key held for two repeats: -3 dB in one step.
    key_down(&mut rig.cx, "down", false);
    key_down(&mut rig.cx, "down", true);
    key_down(&mut rig.cx, "down", true);
    key_up(&mut rig.cx, "down");
    frames(&mut rig.cx, 2);
    let level = sends(&rig)[0].settings.level;
    assert!((db(level) + 3.0).abs() < 1e-3, "{} dB", db(level));
    // The other send and the fader are untouched.
    assert_eq!(sends(&rig)[1].settings.level.to_bits(), 1.0_f32.to_bits());
    let readout = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[0].sends[0].texts.level.to_string()
    });
    assert_eq!(readout, "-3.0 dB");
    // The plan carries it.
    let reverb = sends(&rig)[0].aux;
    let graph = rig.routing.plan().graph.expect("a graph");
    let planned = graph
        .connections
        .iter()
        .find(|c| c.to == openrecord_application::ports::audio_engine::NodeKey::Bus(reverb))
        .expect("the send in the plan");
    assert!((db(planned.gain) + 3.0).abs() < 1e-3);

    rig.routing.undo().expect("an undo");
    assert_eq!(sends(&rig)[0].settings.level.to_bits(), 1.0_f32.to_bits());

    // Home puts it back to 0 dB, End silences it.
    key_down(&mut rig.cx, "end", false);
    frames(&mut rig.cx, 2);
    assert_eq!(sends(&rig)[0].settings.level.to_bits(), 0.0_f32.to_bits());
}

#[test]
fn the_tap_and_mute_buttons_change_the_send_alone() {
    let mut rig = open(with_sends());
    let before = rig.routing.document().inputs[0].strip;
    click(&mut rig, "mixer-send-tap-0-0");
    assert_eq!(sends(&rig)[0].settings.tap, TapPoint::PreEffects);
    click(&mut rig, "mixer-send-tap-0-1");
    assert_eq!(sends(&rig)[1].settings.tap, TapPoint::PreFader);
    let taps = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[0]
            .sends
            .iter()
            .map(|send| send.texts.tap.to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(taps, ["Pre-FX", "Pre"]);

    click(&mut rig, "mixer-send-mute-0-1");
    let now = sends(&rig);
    assert!(!now[0].settings.muted);
    assert!(now[1].settings.muted);
    // The strip itself never changed.
    assert_eq!(rig.routing.document().inputs[0].strip, before);

    // Each press is its own step.
    for _ in 0..3 {
        rig.routing.undo().expect("an undo");
    }
    frames(&mut rig.cx, 2);
    let undone: Vec<(TapPoint, bool)> = sends(&rig)
        .iter()
        .map(|send| (send.settings.tap, send.settings.muted))
        .collect();
    assert_eq!(
        undone,
        [(TapPoint::PreFader, false), (TapPoint::PostFader, false)]
    );
}

/// Two sends to one bus, reading the strip at two points (ADR-0352): each
/// line changes its own, and neither takes the other's point.
#[test]
fn two_sends_to_one_bus_are_changed_each_on_its_own_line() {
    let mut document = with_sends();
    let cue = document.sends_of(NodeRef::Input(document.inputs[0].id))[1].connection;
    let copy = duplicate_links_command(&mut document, &[cue]);
    copy.expect("a point is free")
        .expect("a copy")
        .apply(&mut document)
        .expect("it applies");
    let mut rig = open(document);
    let taps = |rig: &Rig| {
        let sends = sends(rig);
        [1, 2].map(|at: usize| sends[at].settings.tap)
    };
    assert_eq!(taps(&rig), [TapPoint::PostFader, TapPoint::PreFader]);
    let badge = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[0].routes.sends);
    assert_eq!(badge, 2, "two buses, three sends");

    let panel = rig.panel.clone();
    panel.update(&mut rig.cx, |panel, cx| {
        let copy = panel.strips[0].sends[2].connection;
        assert!(panel.send_level_key(copy, "end", false, cx));
    });
    frames(&mut rig.cx, 2);
    let now = sends(&rig);
    assert_eq!(now[1].settings.level.to_bits(), 1.0_f32.to_bits());
    assert_eq!(now[2].settings.level.to_bits(), 0.0_f32.to_bits());

    // From after the fader straight to before the effects: the other send
    // reads before the fader.
    click(&mut rig, "mixer-send-tap-0-1");
    assert_eq!(taps(&rig), [TapPoint::PreEffects, TapPoint::PreFader]);
    let error = rig.panel.read_with(&rig.cx, |panel, _| panel.error.clone());
    assert_eq!(error, None);
}

#[test]
fn a_press_on_the_level_sets_it_from_the_pointer() {
    let mut rig = open(with_sends());
    let bounds = rig
        .cx
        .debug_bounds("mixer-send-level-0-1")
        .expect("the level is drawn");
    // Half way along the bar: -18 dB on the fader's scale.
    let at = bounds.center();
    rig.cx.simulate_click(at, Modifiers::none());
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
    let level = sends(&rig)[1].settings.level;
    assert!(
        (db(level) - db(fader::gain_at(0.5))).abs() < 1e-3,
        "{} dB",
        db(level)
    );
    assert!((db(level) + 18.0).abs() < 1e-3);
}

#[test]
fn sends_leave_the_fader_most_of_its_room() {
    // At most two lines show; a third scrolls rather than pushing the
    // fader down.
    let fader_height = |rig: &mut Rig| {
        f32::from(
            rig.cx
                .debug_bounds("mixer-fader-0")
                .expect("the fader is drawn")
                .size
                .height,
        )
    };
    let mut plain = open(default_document());
    let without = fader_height(&mut plain);
    let mut document = with_sends();
    let desktop = NodeRef::Input(document.inputs[0].id);
    let bus = document.add_bus_command("Talkback", BusKind::Aux, ChannelLayout::Stereo);
    bus.apply(&mut document).expect("a bus");
    let aux = document.buses.last().expect("the bus").id;
    let send = document
        .add_send_command(desktop, aux, TapPoint::PostFader)
        .expect("a send");
    send.apply(&mut document).expect("the send");
    let mut three = open(document);
    let with = fader_height(&mut three);
    let area = three
        .cx
        .debug_bounds("mixer-sends-0")
        .expect("the sends are drawn");
    assert!(
        (f32::from(area.size.height) - 34.0).abs() < 0.5,
        "two lines of 16 px and a gap: {area:?}"
    );
    assert!(
        with >= without - 42.0 && with > 0.0,
        "the fader keeps its room: {without} px alone, {with} px with three sends"
    );
}
