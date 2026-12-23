//! The mixer's strips in a headless window (ADR-0040, ADR-0074): the
//! Production view at 1440 x 900 over in-memory services, an in-memory
//! audio routing and meter levels the test writes, drawn into memory,
//! nothing on screen.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Point, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_engine::{
    MeterTarget, NodeKey, SourceKey, MAX_METER_CHANNELS,
};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::ports::audio_routing::EffectPresetFiles;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::ApplicationError;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout, DeviceRef, Effect, EffectChain,
    EffectKind, EffectPreset, InputKind, MonitorMode, NodeRef, RoutingCommand, RoutingDocument,
    Strip, TapPoint,
};
use openrecord_domain::plugin::PluginId;

use super::effects::{Stop, BAD_NAME};
use super::fader;
use super::panel::{MixerPanel, METER_PERIOD};
use super::trim;
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Meter levels the test sets, as an engine would show them: every read
/// hands out a copy and, unless frozen, counts one more block; clearing a
/// clip clears the stored latch and is recorded.
#[derive(Debug, Default)]
struct FakeLevels {
    levels: Mutex<Vec<MeterLevels>>,
    /// Reads so far.
    reads: AtomicU64,
    /// The block counts stop moving, as for a node no longer rendered.
    frozen: AtomicBool,
    /// The targets whose clip was cleared, in order.
    cleared: Mutex<Vec<MeterTarget>>,
}

impl FakeLevels {
    fn set(&self, levels: Vec<MeterLevels>) {
        *self.levels.lock().unwrap_or_else(PoisonError::into_inner) = levels;
    }

    /// Latch the clip of `target`'s channels in `mask`, as a block that
    /// reached full scale does.
    fn latch(&self, target: MeterTarget, mask: u8) {
        for levels in self
            .levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter_mut()
            .filter(|levels| levels.target == target)
        {
            levels.clip_mask |= mask;
        }
    }

    fn clip_mask(&self, target: MeterTarget) -> Option<u8> {
        self.levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|levels| levels.target == target)
            .map(|levels| levels.clip_mask)
    }

    fn cleared(&self) -> Vec<MeterTarget> {
        self.cleared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn reads(&self) -> u64 {
        self.reads.load(Ordering::Relaxed)
    }
}

impl AudioMeterLevels for FakeLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let mut levels = self.levels.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.frozen.load(Ordering::Relaxed) {
            for levels in levels.iter_mut() {
                levels.blocks += 1;
            }
        }
        out.clear();
        out.extend_from_slice(&levels);
    }

    fn clear_clip(&self, target: MeterTarget) -> bool {
        self.cleared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(target);
        let mut found = false;
        for levels in self
            .levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter_mut()
            .filter(|levels| levels.target == target)
        {
            levels.clip_mask = 0;
            found = true;
        }
        found
    }

    fn clear_all_clips(&self) {
        for levels in self
            .levels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter_mut()
        {
            levels.clip_mask = 0;
        }
    }
}

/// Stereo levels of `target`: peak, hold and RMS per channel, in dBFS.
fn stereo(target: MeterTarget, peak: [f32; 2], hold: [f32; 2], rms: [f32; 2]) -> MeterLevels {
    let mut levels = MeterLevels {
        target,
        channels: 2,
        peak_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        hold_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        rms_dbfs: [f32::NEG_INFINITY; MAX_METER_CHANNELS],
        clip_mask: 0,
        blocks: 0,
    };
    levels.peak_dbfs[..2].copy_from_slice(&peak);
    levels.hold_dbfs[..2].copy_from_slice(&hold);
    levels.rms_dbfs[..2].copy_from_slice(&rms);
    levels
}

/// Stereo levels of `target` at `left` and `right` dBFS, peak and hold
/// alike, the RMS 3 dB under.
fn reading(target: MeterTarget, left: f32, right: f32) -> MeterLevels {
    stereo(
        target,
        [left, right],
        [left, right],
        [left - 3.0, right - 3.0],
    )
}

/// Preset files kept in memory by path; a path never written reads as
/// missing.
#[derive(Debug, Default)]
struct FakePresetFiles {
    files: Mutex<std::collections::HashMap<std::path::PathBuf, EffectPreset>>,
}

impl FakePresetFiles {
    fn put(&self, path: &str, preset: EffectPreset) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.into(), preset);
    }

    fn get(&self, path: &str) -> Option<EffectPreset> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(std::path::Path::new(path))
            .cloned()
    }
}

impl EffectPresetFiles for FakePresetFiles {
    fn read(&self, path: &std::path::Path) -> Result<EffectPreset, ApplicationError> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path)
            .cloned()
            .ok_or_else(|| ApplicationError::Adapter("the file is not an effect preset".into()))
    }

    fn write(&self, path: &std::path::Path, preset: &EffectPreset) -> Result<(), ApplicationError> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_owned(), preset.clone());
        Ok(())
    }

    fn suggested_directory(&self) -> Option<std::path::PathBuf> {
        Some("presets".into())
    }
}

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    panel: Entity<MixerPanel>,
    routing: Arc<AudioRoutingService>,
    repository: Arc<InMemoryAudioRoutingRepository>,
    meters: Arc<FakeLevels>,
    preset_files: Arc<FakePresetFiles>,
}

/// The default routing with a Monitor bus fed by Desktop Audio and
/// Track 1.
fn with_monitor() -> RoutingDocument {
    let mut document = default_document();
    let monitor = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
    monitor.apply(&mut document).expect("a bus");
    let monitor = NodeRef::Bus(document.buses.last().expect("the monitor").id);
    let input = NodeRef::Input(document.inputs[0].id);
    let track = NodeRef::Track(document.tracks[0].id);
    for from in [input, track] {
        let connect = document.connect_command(from, monitor, TapPoint::PostFader);
        connect.apply(&mut document).expect("a connection");
    }
    document
}

fn open(document: RoutingDocument) -> Rig {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document,
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::clone(&repository) as _,
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let meters = Arc::new(FakeLevels::default());
    let preset_files = Arc::new(FakePresetFiles::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices {
            routing: Some(Arc::clone(&routing)),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::clone(&meters) as Arc<dyn AudioMeterLevels>,
            unavailable: String::new(),
            preset_files: Arc::clone(&preset_files) as _,
        },
        ..UiServices::in_memory()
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
        view,
        panel,
        routing,
        repository,
        meters,
        preset_files,
    }
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// Let `count` meter ticks go by.
fn ticks(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(METER_PERIOD);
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

/// Press and release `key`.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    key_down(cx, key, false);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a keystroke"),
    });
    cx.run_until_parked();
}

/// Two clicks at `at`, the second counted as a double click, as the
/// platform reports it.
fn double_click(cx: &mut VisualTestContext, at: Point<gpui::Pixels>) {
    for count in 1..=2 {
        cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
        });
        cx.run_until_parked();
    }
}

/// The strip of `node`, by index.
fn index_of(rig: &Rig, node: NodeRef) -> usize {
    rig.panel.read_with(&rig.cx, |panel, _| {
        panel
            .strips
            .iter()
            .position(|row| row.node == node)
            .expect("a strip for the node")
    })
}

/// Which control of strip `index` has the focus, by name.
fn focused(rig: &mut Rig, index: usize) -> Option<&'static str> {
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        panel.read_with(cx, |panel, _| {
            let focus = &panel.strips[index].focus;
            [
                ("fader", &focus.fader),
                ("mute", &focus.mute),
                ("solo", &focus.solo),
                ("clip", &focus.clip),
                ("effects", &focus.effects),
                ("trim", &focus.trim),
                ("pan", &focus.pan),
                ("monitor", &focus.monitor),
            ]
            .into_iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(name, _)| name)
        })
    })
}

fn focus_fader(rig: &mut Rig, index: usize) {
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.fader.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    assert_eq!(focused(rig, index), Some("fader"));
}

fn strip_of(rig: &Rig, node: NodeRef) -> Strip {
    rig.routing
        .document()
        .strip(node)
        .expect("the node has a strip")
}

fn db(gain: f32) -> f32 {
    fader::gain_to_db(gain).unwrap_or(f32::NEG_INFINITY)
}

#[test]
fn a_strip_shows_for_every_input_bus_and_track() {
    let mut rig = open(default_document());
    let names: Vec<String> = rig.panel.read_with(&rig.cx, |panel, _| {
        panel
            .strips
            .iter()
            .map(|row| row.name.to_string())
            .collect()
    });
    assert_eq!(names.len(), 8, "{names:?}");
    assert_eq!(names[0], "Desktop Audio");
    assert!(rig.cx.debug_bounds("mixer-fader-7").is_some());
    let metering = rig.panel.read_with(&rig.cx, |panel, _| panel.is_metering());
    assert!(metering, "the meters run while the mixer is open");
}

#[test]
fn every_control_takes_the_keyboard_and_edits_go_through_the_routing_with_undo() {
    let mut rig = open(default_document());
    let master = NodeRef::Bus(rig.routing.document().master().expect("a master").id);
    let index = index_of(&rig, master);
    focus_fader(&mut rig, index);

    // The fader: whole decibels, Page by ten, Home to 0 dB, End to
    // silence; each press is stored by the routing service.
    press(&mut rig.cx, "up");
    assert!((db(strip_of(&rig, master).gain) - 1.0).abs() < 1e-3);
    press(&mut rig.cx, "pagedown");
    assert!((db(strip_of(&rig, master).gain) + 9.0).abs() < 1e-3);
    press(&mut rig.cx, "home");
    assert_eq!(strip_of(&rig, master).gain.to_bits(), 1.0_f32.to_bits());
    press(&mut rig.cx, "end");
    assert_eq!(strip_of(&rig, master).gain.to_bits(), 0.0_f32.to_bits());
    frames(&mut rig.cx, 1);
    let label = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].texts.gain.clone());
    assert_eq!(label.as_ref(), "-inf dB");

    // Tab goes to mute, solo, then the clipping indicator.
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("mute"));
    press(&mut rig.cx, "enter");
    assert!(strip_of(&rig, master).muted);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("solo"));
    press(&mut rig.cx, "space");
    assert!(strip_of(&rig, master).solo);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("clip"));
    // Shift+Tab goes back.
    press(&mut rig.cx, "shift-tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("solo"));

    // Undo from the mixer walks the edits back, one per press.
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    press(&mut rig.cx, undo);
    frames(&mut rig.cx, 1);
    assert!(!strip_of(&rig, master).solo);
    let shown = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].strip);
    assert!(!shown.solo, "the mixer shows the undone state");
    press(&mut rig.cx, undo);
    assert!(!strip_of(&rig, master).muted);
    for _ in 0..4 {
        press(&mut rig.cx, undo);
    }
    assert_eq!(strip_of(&rig, master), Strip::default());
    assert!(!rig.routing.can_undo());
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-shift-z"
    };
    press(&mut rig.cx, redo);
    assert!((db(strip_of(&rig, master).gain) - 1.0).abs() < 1e-3);
}

#[test]
fn a_held_key_and_a_drag_are_one_undo_step_each() {
    let mut rig = open(default_document());
    let input = NodeRef::Input(rig.routing.document().inputs[0].id);
    let index = index_of(&rig, input);
    focus_fader(&mut rig, index);

    // Down, held for five repeats: six decibels down, one step.
    key_down(&mut rig.cx, "down", false);
    for _ in 0..5 {
        key_down(&mut rig.cx, "down", true);
    }
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("down").expect("a keystroke"),
    });
    rig.cx.run_until_parked();
    assert!((db(strip_of(&rig, input).gain) + 6.0).abs() < 1e-3);
    rig.routing.undo().expect("one step");
    assert_eq!(strip_of(&rig, input), Strip::default());
    assert!(!rig.routing.can_undo(), "the held key was one step");
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);

    // A drag from the 0 dB mark to the top: one step, at the top.
    let travel = rig.cx.debug_bounds("mixer-fader-0").expect("the fader");
    let top = f32::from(travel.origin.y);
    let height = f32::from(travel.size.height);
    let at = |position: f32| {
        Point::new(
            travel.center().x,
            px(top + 6.0 + (1.0 - position) * (height - 12.0)),
        )
    };
    let unity = fader::position(1.0);
    rig.cx
        .simulate_mouse_down(at(unity), MouseButton::Left, Modifiers::none());
    rig.cx.run_until_parked();
    assert_eq!(strip_of(&rig, input).gain.to_bits(), 1.0_f32.to_bits());
    for step in 1..=10_u8 {
        let position = unity + (1.0 - unity) * f32::from(step) / 10.0;
        rig.cx
            .simulate_mouse_move(at(position), MouseButton::Left, Modifiers::none());
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(1.0), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((db(strip_of(&rig, input).gain) - fader::TOP_DB).abs() < 1e-3);
    assert_eq!(
        focused(&mut rig, index),
        Some("fader"),
        "a press takes the focus"
    );
    rig.routing.undo().expect("one step");
    assert_eq!(strip_of(&rig, input), Strip::default());
    assert!(!rig.routing.can_undo(), "the drag was one step");

    // A double click puts the fader back to 0 dB.
    rig.routing
        .set_strip(
            input,
            Strip {
                gain: 0.5,
                ..Strip::default()
            },
            None,
        )
        .expect("an edit");
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);
    let low = fader::position(0.5);
    double_click(&mut rig.cx, at(low));
    frames(&mut rig.cx, 2);
    assert_eq!(strip_of(&rig, input).gain.to_bits(), 1.0_f32.to_bits());
}

#[test]
fn the_pan_of_a_stereo_strip_takes_the_keyboard_and_a_press_and_reaches_the_plan() {
    let mut rig = open(default_document());
    let master_id = rig.routing.document().master().expect("a master").id;
    let master = NodeRef::Bus(master_id);
    let index = index_of(&rig, master);
    assert_eq!(index, 1);

    // After the clipping indicator, Tab reaches the pan.
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.clip.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("pan"));

    // Five hundredths per arrow, a quarter per Page key, on whole steps.
    press(&mut rig.cx, "left");
    assert!((strip_of(&rig, master).pan + 0.05).abs() < 1e-6);
    press(&mut rig.cx, "pagedown");
    assert!((strip_of(&rig, master).pan + 0.25).abs() < 1e-6);
    press(&mut rig.cx, "right");
    assert!((strip_of(&rig, master).pan + 0.2).abs() < 1e-6);
    frames(&mut rig.cx, 1);
    let (label, value) = rig.panel.read_with(&rig.cx, |panel, _| {
        let texts = &panel.strips[index].texts;
        (texts.pan.clone(), texts.pan_value.clone())
    });
    assert_eq!(label.as_ref(), "L20");
    assert_eq!(value.as_ref(), "20% left");

    // The engine's plan pans the Master.
    let graph = rig.routing.plan().graph.expect("a graph");
    let node = graph
        .nodes
        .iter()
        .find(|node| node.key == NodeKey::Bus(master_id))
        .expect("the master");
    assert!((node.pan + 0.2).abs() < 1e-6);

    // Home centres it; each press was a step of its own.
    press(&mut rig.cx, "home");
    assert_eq!(strip_of(&rig, master).pan.to_bits(), 0.0_f32.to_bits());
    for _ in 0..4 {
        rig.routing.undo().expect("a step");
    }
    assert_eq!(strip_of(&rig, master), Strip::default());
    assert!(!rig.routing.can_undo());
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);

    // A press at the right end pans hard right and takes the focus.
    let control = rig
        .cx
        .debug_bounds("mixer-pan-1")
        .expect("the master's pan");
    let right_end = Point::new(
        control.origin.x + control.size.width - px(1.0),
        control.center().y,
    );
    rig.cx
        .simulate_mouse_down(right_end, MouseButton::Left, Modifiers::none());
    rig.cx
        .simulate_mouse_up(right_end, MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((strip_of(&rig, master).pan - 1.0).abs() < 1e-6);
    assert_eq!(
        focused(&mut rig, index),
        Some("pan"),
        "a press takes the focus"
    );
}

#[test]
fn a_strip_that_is_not_stereo_has_no_pan() {
    let mut document = default_document();
    document.tracks[1].layout = ChannelLayout::Mono;
    let mut rig = open(document);
    let track = NodeRef::Track(rig.routing.document().tracks[1].id);
    let index = index_of(&rig, track);
    assert_eq!(index, 3);
    assert!(rig.cx.debug_bounds("mixer-pan-2").is_some());
    assert!(rig.cx.debug_bounds("mixer-pan-3").is_none());
    let took = rig.panel.update(&mut rig.cx, |panel, cx| {
        panel.pan_key(index, "left", false, cx)
    });
    assert!(!took);
    assert_eq!(strip_of(&rig, track), Strip::default());
}

/// The trim of the first input, as the routing holds it.
fn trim_of(rig: &Rig) -> f32 {
    rig.routing.document().inputs[0].trim
}

/// The trim the engine's plan gives the first input's source.
fn planned_trim(rig: &Rig) -> f32 {
    let key = SourceKey(rig.routing.document().inputs[0].id.get());
    rig.routing
        .plan()
        .sources
        .iter()
        .find(|source| source.key == key)
        .expect("the input's source")
        .gain
}

fn undo_all(rig: &mut Rig) -> usize {
    let mut steps = 0;
    while rig.routing.can_undo() {
        rig.routing.undo().expect("a step");
        steps += 1;
    }
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);
    steps
}

#[test]
fn the_trim_of_an_input_takes_the_keyboard_and_reaches_the_engine_plan() {
    let mut rig = open(default_document());
    let input = NodeRef::Input(rig.routing.document().inputs[0].id);
    let index = index_of(&rig, input);
    assert_eq!(index, 0);
    assert!(rig.cx.debug_bounds("mixer-trim-0").is_some());

    // After the clipping indicator, Tab reaches the trim, then the pan.
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.clip.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("trim"));

    // Whole decibels per arrow, six per Page key, each stored by the
    // routing and carried by the engine's plan as the source's trim.
    press(&mut rig.cx, "up");
    assert!((db(trim_of(&rig)) - 1.0).abs() < 1e-3);
    press(&mut rig.cx, "pageup");
    assert!((db(trim_of(&rig)) - 6.0).abs() < 1e-3);
    press(&mut rig.cx, "left");
    assert!((db(trim_of(&rig)) - 5.0).abs() < 1e-3);
    assert_eq!(planned_trim(&rig).to_bits(), trim_of(&rig).to_bits());
    frames(&mut rig.cx, 1);
    let readout = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].texts.trim.clone());
    assert_eq!(readout.as_ref(), "+5.0 dB");
    // The fader is untouched: the trim is apart from the strip.
    assert_eq!(strip_of(&rig, input), Strip::default());

    // Home goes back to exactly 0 dB; each press was a step of its own.
    press(&mut rig.cx, "home");
    assert_eq!(trim_of(&rig).to_bits(), 1.0_f32.to_bits());
    assert_eq!(planned_trim(&rig).to_bits(), 1.0_f32.to_bits());
    assert_eq!(undo_all(&mut rig), 4);

    // Tab goes on to the pan.
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("pan"));

    // A bus or a track has no trim.
    assert!(rig.cx.debug_bounds("mixer-trim-1").is_none());
    assert!(rig.cx.debug_bounds("mixer-trim-2").is_none());
    let took = rig
        .panel
        .update(&mut rig.cx, |panel, cx| panel.trim_key(1, "up", false, cx));
    assert!(!took);
    assert!(!rig.routing.can_undo());
}

#[test]
fn a_held_trim_key_and_a_trim_drag_are_one_undo_step_each() {
    let mut rig = open(default_document());
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[0].focus.trim.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, 0), Some("trim"));

    // Down, held for five repeats: six decibels down, one step.
    key_down(&mut rig.cx, "down", false);
    for _ in 0..5 {
        key_down(&mut rig.cx, "down", true);
    }
    rig.cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("down").expect("a keystroke"),
    });
    rig.cx.run_until_parked();
    assert!((db(trim_of(&rig)) + 6.0).abs() < 1e-3);
    assert_eq!(undo_all(&mut rig), 1, "the held key was one step");
    assert_eq!(trim_of(&rig).to_bits(), 1.0_f32.to_bits());

    // A drag from the centre to the right end: one step, at the top, and
    // the press takes the focus.
    focus_fader(&mut rig, 0);
    let at = on_slider(&mut rig, "mixer-trim-0");
    rig.cx
        .simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    rig.cx.run_until_parked();
    assert_eq!(trim_of(&rig).to_bits(), 1.0_f32.to_bits());
    for step in 1..=10_u8 {
        let position = 0.5 + 0.5 * f32::from(step) / 10.0;
        rig.cx
            .simulate_mouse_move(at(position), MouseButton::Left, Modifiers::none());
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(1.0), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((db(trim_of(&rig)) - trim::TOP_DB).abs() < 1e-3);
    assert_eq!(
        focused(&mut rig, 0),
        Some("trim"),
        "a press takes the focus"
    );
    assert_eq!(undo_all(&mut rig), 1, "the drag was one step");

    // A press a quarter of the way: -12 dB, on the half-decibel steps.
    rig.cx
        .simulate_mouse_down(at(0.25), MouseButton::Left, Modifiers::none());
    rig.cx
        .simulate_mouse_up(at(0.25), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((db(trim_of(&rig)) + 12.0).abs() < 1e-3);

    // A double click puts it back to 0 dB.
    double_click(&mut rig.cx, at(0.25));
    frames(&mut rig.cx, 2);
    assert_eq!(trim_of(&rig).to_bits(), 1.0_f32.to_bits());
}

#[test]
fn a_trim_and_a_fader_change_sent_together_both_land() {
    let mut rig = open(default_document());
    let input = NodeRef::Input(rig.routing.document().inputs[0].id);
    rig.panel.update(&mut rig.cx, |panel, cx| {
        assert!(panel.trim_key(0, "pageup", false, cx));
        assert!(panel.fader_key(0, "down", false, cx));
        assert!(panel.trim_key(0, "up", false, cx));
    });
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
    assert!((db(trim_of(&rig)) - 7.0).abs() < 1e-3);
    assert!((db(strip_of(&rig, input).gain) + 1.0).abs() < 1e-3);
    let (shown_trim, shown_gain) = rig.panel.read_with(&rig.cx, |panel, _| {
        (panel.strips[0].trim, panel.strips[0].strip.gain)
    });
    assert_eq!(shown_trim.map(f32::to_bits), Some(trim_of(&rig).to_bits()));
    assert_eq!(shown_gain.to_bits(), strip_of(&rig, input).gain.to_bits());
}

#[test]
fn the_engine_s_peak_hold_and_rms_are_drawn_as_given() {
    let mut rig = open(default_document());
    let master = NodeRef::Bus(rig.routing.document().master().expect("a master").id);
    let index = index_of(&rig, master);
    let shown = |rig: &Rig| {
        rig.panel
            .read_with(&rig.cx, |panel, _| panel.strips[index].shown)
    };

    rig.meters.set(vec![stereo(
        MeterTarget::Master,
        [-6.0, -12.0],
        [-3.0, -12.0],
        [-9.0, -18.0],
    )]);
    ticks(&mut rig.cx, 1);
    let first = shown(&rig);
    assert_eq!(first.channels, 2);
    assert_eq!(first.level, [216, 192]);
    assert_eq!(first.hold, [228, 192]);
    assert_eq!(first.rms, [204, 168]);
    assert!(!first.clipped);

    // The same levels for a second: the strip runs no fall of its own.
    ticks(&mut rig.cx, 30);
    assert_eq!(shown(&rig), first);
    // Lower levels show at once, as the engine gives them.
    rig.meters.set(vec![stereo(
        MeterTarget::Master,
        [-50.0, -50.0],
        [-20.0, -50.0],
        [-53.0, -56.0],
    )]);
    ticks(&mut rig.cx, 1);
    let lower = shown(&rig);
    assert_eq!(lower.level, [40, 40]);
    assert_eq!(lower.hold, [160, 40]);
    assert_eq!(lower.rms, [28, 16]);
    // Other strips saw nothing.
    let others = rig.panel.read_with(&rig.cx, |panel, _| {
        panel
            .strips
            .iter()
            .enumerate()
            .any(|(at, row)| at != index && row.shown.level != [0, 0])
    });
    assert!(!others);

    // Levels whose blocks stop moving are no longer rendered: the bars
    // drop to the floor after half a second.
    rig.meters.frozen.store(true, Ordering::Relaxed);
    ticks(&mut rig.cx, 14);
    assert_eq!(shown(&rig).level, [40, 40]);
    ticks(&mut rig.cx, 2);
    assert_eq!(shown(&rig).level, [0, 0]);
    rig.meters.frozen.store(false, Ordering::Relaxed);
    ticks(&mut rig.cx, 1);
    assert_eq!(shown(&rig).level, [40, 40]);

    // A target the engine stops metering draws an empty meter.
    rig.meters.set(Vec::new());
    ticks(&mut rig.cx, 1);
    assert_eq!(shown(&rig), super::meter::MeterView::default());
}

#[test]
fn the_clipping_indicator_shows_the_engine_s_latch_and_a_press_clears_it() {
    let mut rig = open(default_document());
    let master = NodeRef::Bus(rig.routing.document().master().expect("a master").id);
    let index = index_of(&rig, master);
    assert_eq!(index, 1, "the selectors below name the master's strip");
    let shown = |rig: &Rig| {
        rig.panel
            .read_with(&rig.cx, |panel, _| panel.strips[index].shown)
    };
    let input = MeterTarget::Source(SourceKey(rig.routing.document().inputs[0].id.get()));
    rig.meters.set(vec![
        reading(MeterTarget::Master, -1.0, -3.0),
        reading(input, -1.0, -3.0),
    ]);
    ticks(&mut rig.cx, 1);
    assert!(!shown(&rig).clipped);

    // A block at full scale on the right channel latches the master only.
    rig.meters.latch(MeterTarget::Master, 0b10);
    ticks(&mut rig.cx, 90);
    assert!(shown(&rig).clipped, "the indicator stays lit");
    let others_clipped = rig.panel.read_with(&rig.cx, |panel, _| {
        panel
            .strips
            .iter()
            .enumerate()
            .any(|(at, row)| at != index && row.shown.clipped)
    });
    assert!(!others_clipped);

    // A click clears the engine's latch of that strip, and only it.
    let clip = rig
        .cx
        .debug_bounds("mixer-clip-1")
        .expect("the master's clipping indicator");
    rig.cx.simulate_click(clip.center(), Modifiers::none());
    frames(&mut rig.cx, 1);
    assert!(!shown(&rig).clipped);
    assert_eq!(rig.meters.cleared(), vec![MeterTarget::Master]);
    assert_eq!(rig.meters.clip_mask(MeterTarget::Master), Some(0));
    ticks(&mut rig.cx, 10);
    assert!(!shown(&rig).clipped, "the engine's latch stays clear");

    // A new clip lights it again; Enter on it, from the keyboard, clears
    // it the same way.
    rig.meters.latch(MeterTarget::Master, 0b1);
    ticks(&mut rig.cx, 1);
    assert!(shown(&rig).clipped);
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.clip.clone());
        window.focus(&focus, cx);
    });
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 1);
    assert!(!shown(&rig).clipped);
    assert_eq!(
        rig.meters.cleared(),
        vec![MeterTarget::Master, MeterTarget::Master]
    );
    ticks(&mut rig.cx, 3);
    assert!(!shown(&rig).clipped);

    // A clip that comes back between the press and the next read shows
    // at that read: the engine's latch is what is drawn.
    rig.meters.latch(MeterTarget::Master, 0b1);
    ticks(&mut rig.cx, 1);
    assert!(shown(&rig).clipped);
}

#[test]
fn the_meters_stop_when_the_mixer_folds_and_run_again_when_it_opens() {
    let mut rig = open(default_document());
    let metering = |rig: &Rig| rig.panel.read_with(&rig.cx, |panel, _| panel.is_metering());
    assert!(metering(&rig));
    rig.view.update(&mut rig.cx, ProductionView::toggle_mixer);
    frames(&mut rig.cx, 2);
    assert!(!metering(&rig), "a folded mixer reads no meters");
    // Levels now change nothing that is drawn, and are not even read.
    let reads = rig.meters.reads();
    rig.meters
        .set(vec![reading(MeterTarget::Master, -6.0, -6.0)]);
    ticks(&mut rig.cx, 5);
    assert_eq!(rig.meters.reads(), reads);
    let level = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[1].shown.level[0]);
    assert_eq!(level, 0);
    rig.view.update(&mut rig.cx, ProductionView::toggle_mixer);
    frames(&mut rig.cx, 2);
    assert!(metering(&rig));
    ticks(&mut rig.cx, 1);
    let level = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[1].shown.level[0]);
    assert_eq!(level, 216);
}

#[test]
fn solo_changes_what_the_monitoring_bus_hears_and_never_the_recording_mix() {
    let mut rig = open(with_monitor());
    let document = rig.routing.document();
    let input = NodeRef::Input(document.inputs[0].id);
    let monitor = document
        .buses
        .iter()
        .find(|bus| bus.kind == BusKind::Monitor)
        .expect("a monitor")
        .id;
    let before = rig.routing.plan();

    // Solo Desktop Audio from the keyboard.
    let index = index_of(&rig, input);
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.solo.clone());
        window.focus(&focus, cx);
    });
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 1);
    assert!(strip_of(&rig, input).solo);
    let after = rig.routing.plan();

    let graph = |plan: &openrecord_application::ports::audio_engine::MixPlan| {
        plan.graph.clone().expect("a graph")
    };
    let (before, after) = (graph(&before), graph(&after));
    // Every node keeps its fader and mute.
    assert_eq!(before.nodes, after.nodes);
    // What feeds the tracks, the Master and every bus but the monitor is
    // the same.
    let monitor_key = NodeKey::Bus(monitor);
    let others = |graph: &openrecord_application::ports::audio_engine::GraphPlan| {
        graph
            .connections
            .iter()
            .filter(|connection| connection.to != monitor_key)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(others(&before), others(&after));
    // The monitor hears Desktop Audio alone instead of its two inputs.
    let into_monitor = |graph: &openrecord_application::ports::audio_engine::GraphPlan| {
        let mut from: Vec<NodeKey> = graph
            .connections
            .iter()
            .filter(|connection| connection.to == monitor_key)
            .map(|connection| connection.from)
            .collect();
        from.sort();
        from
    };
    assert_eq!(into_monitor(&before).len(), 2);
    assert_eq!(
        into_monitor(&after),
        [NodeKey::Input(SourceKey(document.inputs[0].id.get()))]
    );
}

#[test]
fn without_a_routing_the_mixer_says_why_and_reads_no_meters() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        audio: AudioServices::unavailable("The audio routing could not be loaded."),
        ..UiServices::in_memory()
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
    frames(&mut cx, 10);
    let panel = view.read_with(&cx, |view, _| view.mixer.clone());
    let (strips, metering, reason) = panel.read_with(&cx, |panel, _| {
        (
            panel.strips.len(),
            panel.is_metering(),
            panel.unavailable.clone(),
        )
    });
    assert_eq!(strips, 0);
    assert!(!metering);
    assert_eq!(reason.as_ref(), "The audio routing could not be loaded.");
    assert!(cx.debug_bounds("mixer-fader-0").is_none());
}

/// The centre of the element drawn for `selector`.
fn center(rig: &mut Rig, selector: &'static str) -> Point<gpui::Pixels> {
    rig.cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
        .center()
}

/// Click the element drawn for `selector`.
fn click(rig: &mut Rig, selector: &'static str) {
    let at = center(rig, selector);
    rig.cx.simulate_click(at, Modifiers::none());
    rig.cx.run_until_parked();
    frames(&mut rig.cx, 2);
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

fn chain_of(rig: &Rig, node: NodeRef) -> Option<EffectChain> {
    rig.routing.document().effect_chain(node).cloned()
}

fn no_effects(rig: &Rig, node: NodeRef) -> bool {
    chain_of(rig, node).is_none_or(|chain| chain.is_empty())
}

/// Open the effects of the master strip, the second, and add the effect
/// listed `kind`-th.
fn master_with(rig: &mut Rig, kind: &'static str) -> NodeRef {
    let master = NodeRef::Bus(rig.routing.document().master().expect("a master").id);
    assert_eq!(index_of(rig, master), 1);
    click(rig, "mixer-effects-1");
    click(rig, "effect-add");
    click(rig, kind);
    master
}

#[test]
fn the_effects_editor_floats_over_the_preview_and_adds_an_effect() {
    let mut rig = open(default_document());
    assert!(
        rig.cx.debug_bounds("effect-editor").is_none(),
        "closed at first"
    );
    let master = master_with(&mut rig, "effect-kind-1");
    let open = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.effects.as_ref().map(|e| e.node));
    assert_eq!(open, Some(master));
    assert!(rig.cx.debug_bounds("effect-editor").is_some());
    // It floats over the preview, above the strips, which all stay.
    let editor = rig.cx.debug_bounds("effect-editor").expect("the editor");
    let fader = rig.cx.debug_bounds("mixer-fader-1").expect("the fader");
    assert!(editor.bottom() <= fader.top());
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_some());
    assert_eq!(
        chain_of(&rig, master),
        Some(EffectChain::of(&[Effect::default_of(
            EffectKind::Compressor
        )]))
    );

    // Bypass, then remove: two more steps, each undone on its own.
    click(&mut rig, "effect-bypass-0");
    assert!(chain_of(&rig, master).expect("a chain").slots[0].bypass);
    click(&mut rig, "effect-remove-0");
    assert!(no_effects(&rig, master));
    for _ in 0..3 {
        rig.routing.undo().expect("a step");
    }
    assert!(!rig.routing.can_undo());

    // Close takes it away; so does the strip's effects button.
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);
    click(&mut rig, "effect-close");
    assert!(rig.cx.debug_bounds("effect-editor").is_none());
    click(&mut rig, "mixer-effects-1");
    assert!(rig.cx.debug_bounds("effect-editor").is_some());
    click(&mut rig, "mixer-effects-1");
    assert!(rig.cx.debug_bounds("effect-editor").is_none());
}

#[test]
fn a_slider_drag_in_the_effects_editor_is_one_undo_step() {
    let mut rig = open(default_document());
    let master = master_with(&mut rig, "effect-kind-1");
    let added = chain_of(&rig, master).expect("a compressor");

    // The threshold is the compressor's first control after the mix.
    let at = on_slider(&mut rig, "effect-control-1");
    rig.cx
        .simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    rig.cx.run_until_parked();
    for step in 6..=10_u8 {
        rig.cx.simulate_mouse_move(
            at(f32::from(step) / 10.0),
            MouseButton::Left,
            Modifiers::none(),
        );
        rig.cx.run_until_parked();
    }
    rig.cx
        .simulate_mouse_up(at(1.0), MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    let threshold = |chain: Option<EffectChain>| match chain.expect("a chain").slots[0].effect {
        Effect::Compressor(c) => c.threshold_db,
        _ => panic!("a compressor"),
    };
    assert!(threshold(chain_of(&rig, master)).abs() < 1e-6, "at 0 dB");

    // One undo goes back to the compressor as added, the next takes it out.
    rig.routing.undo().expect("the drag");
    assert_eq!(chain_of(&rig, master), Some(added));
    rig.routing.undo().expect("the add");
    assert!(no_effects(&rig, master));
    assert!(!rig.routing.can_undo());
}

#[test]
fn a_lookahead_drag_is_sent_once_when_released_outside_its_slider() {
    let mut rig = open(default_document());
    let master = master_with(&mut rig, "effect-kind-2");
    let lookahead = |chain: Option<EffectChain>| match chain.expect("a chain").slots[0].effect {
        Effect::Limiter(l) => l.lookahead_ms,
        _ => panic!("a limiter"),
    };
    let before = lookahead(chain_of(&rig, master));

    // The lookahead is the limiter's third control after the mix. While
    // it moves the routing keeps its value; the editor shows the new one.
    let at = on_slider(&mut rig, "effect-control-3");
    rig.cx
        .simulate_mouse_down(at(0.5), MouseButton::Left, Modifiers::none());
    rig.cx.run_until_parked();
    for step in (0..5_u8).rev() {
        rig.cx.simulate_mouse_move(
            at(f32::from(step) / 10.0),
            MouseButton::Left,
            Modifiers::none(),
        );
        rig.cx.run_until_parked();
    }
    frames(&mut rig.cx, 2);
    assert!((lookahead(chain_of(&rig, master)) - before).abs() < f32::EPSILON);
    let shown = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.effects.as_ref().map(|editor| editor.chain.clone())
    });
    let shown = lookahead(shown);
    assert!((shown - before).abs() > 0.1, "the editor shows the drag");

    // Released well above the slider: the value goes to the routing, once.
    let above = Point::new(at(0.0).x, at(0.0).y - px(120.0));
    rig.cx
        .simulate_mouse_up(above, MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert!((lookahead(chain_of(&rig, master)) - shown).abs() < 1e-6);
    rig.routing.undo().expect("the drag");
    assert!((lookahead(chain_of(&rig, master)) - before).abs() < f32::EPSILON);
    rig.routing.undo().expect("the add");
    assert!(!rig.routing.can_undo());
}

/// The names of the saved effect presets, from the routing.
fn preset_names(rig: &Rig) -> Vec<String> {
    rig.routing
        .effect_presets()
        .into_iter()
        .map(|preset| preset.name)
        .collect()
}

/// Whether `stop` of the open editor has the focus.
fn editor_focused(rig: &mut Rig, stop: Stop) -> bool {
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        panel.read_with(cx, |panel, _| {
            panel
                .effects
                .as_ref()
                .and_then(|editor| editor.focus.get(&stop))
                .is_some_and(|focus| focus.is_focused(window))
        })
    })
}

#[test]
fn an_effect_preset_is_saved_applied_to_another_strip_and_deleted_in_two_presses() {
    let mut rig = open(default_document());
    let master = master_with(&mut rig, "effect-kind-1");
    let compressor = chain_of(&rig, master).expect("a compressor");

    // The presets open under the heading, with none saved yet.
    click(&mut rig, "effect-presets");
    assert!(rig.cx.debug_bounds("effect-preset-list").is_some());
    let listed = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.effects.as_ref().and_then(|e| e.presets.clone())
    });
    assert_eq!(listed, Some(Vec::new()));

    // Save as preset offers the strip's name, selected; Enter saves it.
    click(&mut rig, "effect-preset-save-start");
    assert!(rig.cx.debug_bounds("effect-preset-name").is_some());
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(preset_names(&rig), ["Master effects"]);
    assert_eq!(rig.routing.effect_presets()[0].chain, compressor);
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());
    assert!(rig.cx.debug_bounds("effect-preset-apply-0").is_some());

    // Applied to Desktop Audio: its chain at once, one undo step.
    let input = NodeRef::Input(rig.routing.document().inputs[0].id);
    assert_eq!(index_of(&rig, input), 0);
    click(&mut rig, "mixer-effects-0");
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-apply-0");
    assert_eq!(chain_of(&rig, input), Some(compressor.clone()));
    rig.routing.undo().expect("the apply");
    assert!(no_effects(&rig, input));
    assert_eq!(chain_of(&rig, master), Some(compressor));

    // Delete asks first; the second press deletes.
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);
    click(&mut rig, "effect-preset-delete-0");
    assert_eq!(preset_names(&rig), ["Master effects"]);
    click(&mut rig, "effect-preset-delete-0");
    assert_eq!(preset_names(&rig), Vec::<String>::new());
    assert!(rig.cx.debug_bounds("effect-preset-apply-0").is_none());
    assert!(editor_focused(&mut rig, Stop::SaveStart));
}

#[test]
fn a_preset_needs_a_name_and_effects_to_save() {
    let mut rig = open(default_document());
    // Desktop Audio has no effects: Save as preset does nothing.
    click(&mut rig, "mixer-effects-0");
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-save-start");
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());
    click(&mut rig, "effect-close");

    // A blank name keeps the field open with the reason, and saves
    // nothing; typing clears the reason; Escape closes the field and
    // gives the focus back to Save as preset.
    master_with(&mut rig, "effect-kind-1");
    click(&mut rig, "effect-presets");
    // Opening the presets closed the list of effects to add.
    assert!(rig.cx.debug_bounds("effect-kind-1").is_none());
    click(&mut rig, "effect-preset-save-start");
    press(&mut rig.cx, "backspace");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(preset_names(&rig), Vec::<String>::new());
    let error = |rig: &Rig| {
        rig.panel.read_with(&rig.cx, |panel, _| {
            panel
                .effects
                .as_ref()
                .and_then(|e| e.naming.as_ref())
                .and_then(|field| field.error)
        })
    };
    assert_eq!(error(&rig), Some(BAD_NAME));
    rig.cx.simulate_input("Voice");
    frames(&mut rig.cx, 1);
    assert_eq!(error(&rig), None);
    press(&mut rig.cx, "escape");
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());
    assert_eq!(preset_names(&rig), Vec::<String>::new());
    assert!(editor_focused(&mut rig, Stop::SaveStart));
}

#[test]
fn undo_keys_typed_in_the_preset_name_stay_in_the_field() {
    let mut rig = open(default_document());
    let master = master_with(&mut rig, "effect-kind-1");
    let added = chain_of(&rig, master);
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-save-start");
    rig.cx
        .simulate_keystrokes(super::super::scenes::keys::UNDO_KEYS[0]);
    frames(&mut rig.cx, 2);
    // The add is still there to undo, and the chain kept it.
    assert_eq!(chain_of(&rig, master), added);
    assert!(rig.routing.can_undo());
    assert!(rig.cx.debug_bounds("effect-preset-name").is_some());
}

#[test]
fn save_and_cancel_by_pointer_and_a_name_too_long() {
    let mut rig = open(default_document());
    master_with(&mut rig, "effect-kind-1");
    click(&mut rig, "effect-presets");

    // Cancel by pointer closes the field and saves nothing.
    click(&mut rig, "effect-preset-save-start");
    click(&mut rig, "effect-preset-cancel");
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());
    assert_eq!(preset_names(&rig), Vec::<String>::new());

    // 65 characters are refused; Save by pointer saves a name typed.
    click(&mut rig, "effect-preset-save-start");
    rig.cx.simulate_input(&"a".repeat(65));
    click(&mut rig, "effect-preset-save");
    assert_eq!(preset_names(&rig), Vec::<String>::new());
    assert!(rig.cx.debug_bounds("effect-preset-name").is_some());
    press(&mut rig.cx, "backspace");
    click(&mut rig, "effect-preset-save");
    assert_eq!(preset_names(&rig), ["a".repeat(64)]);
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());
}

#[test]
fn a_preset_the_routing_refuses_says_why_and_lists_what_is_left() {
    let mut rig = open(default_document());
    master_with(&mut rig, "effect-kind-1");
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-save-start");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    // Deleted behind the editor's back, then deleted again from it.
    let id = rig.routing.effect_presets()[0].id;
    rig.routing.delete_effect_preset(id).expect("deleted");
    click(&mut rig, "effect-preset-delete-0");
    click(&mut rig, "effect-preset-delete-0");
    let (error, listed) = rig.panel.read_with(&rig.cx, |panel, _| {
        (
            panel.error.clone(),
            panel.effects.as_ref().and_then(|e| e.presets.clone()),
        )
    });
    let error = error.expect("the reason is shown");
    assert!(error.starts_with("The preset was not deleted"), "{error}");
    assert_eq!(listed, Some(Vec::new()));
}

#[test]
fn a_preset_is_renamed_from_its_row_and_the_name_kept_by_the_routing() {
    let mut rig = open(default_document());
    master_with(&mut rig, "effect-kind-1");
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-save-start");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(preset_names(&rig), ["Master effects"]);

    // Rename offers the current name, selected: typing replaces it.
    click(&mut rig, "effect-preset-rename-0");
    assert!(rig.cx.debug_bounds("effect-preset-name").is_some());
    rig.cx.simulate_input("Voice");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(preset_names(&rig), ["Voice"]);
    assert_eq!(rig.routing.effect_presets()[0].name, "Voice");
    assert_eq!(
        rig.routing.effect_presets().len(),
        1,
        "renamed, not saved again"
    );
    assert!(rig.cx.debug_bounds("effect-preset-name").is_none());

    // Escape keeps the name; a blank one is refused.
    click(&mut rig, "effect-preset-rename-0");
    press(&mut rig.cx, "backspace");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert!(rig.cx.debug_bounds("effect-preset-name").is_some());
    press(&mut rig.cx, "escape");
    frames(&mut rig.cx, 2);
    assert_eq!(rig.routing.effect_presets()[0].name, "Voice");
    assert!(editor_focused(&mut rig, Stop::SaveStart));
}

#[test]
fn a_built_in_preset_applies_to_a_strip_as_one_undo_step() {
    let mut rig = open(default_document());
    let input = NodeRef::Input(rig.routing.document().inputs[0].id);
    assert_eq!(index_of(&rig, input), 0);
    click(&mut rig, "mixer-effects-0");
    click(&mut rig, "effect-presets");
    // Listed with no preset saved, and none of them is a saved preset.
    assert!(rig.cx.debug_bounds("effect-factory-apply-3").is_some());
    click(&mut rig, "effect-factory-apply-0");
    frames(&mut rig.cx, 2);
    let voice = openrecord_domain::audio_routing::factory_effect_presets()
        .remove(0)
        .chain;
    assert_eq!(chain_of(&rig, input), Some(voice));
    assert_eq!(rig.routing.effect_presets(), Vec::new());
    rig.routing.undo().expect("the apply");
    assert!(no_effects(&rig, input));
}

#[test]
fn a_preset_is_exported_to_the_file_picked_and_imported_from_one() {
    let mut rig = open(default_document());
    let master = master_with(&mut rig, "effect-kind-1");
    let compressor = chain_of(&rig, master).expect("a compressor");
    click(&mut rig, "effect-presets");
    click(&mut rig, "effect-preset-save-start");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(preset_names(&rig), ["Master effects"]);

    // Export offers the preset's name as the file name, in the folder
    // the port suggests, and writes the preset there.
    let offered = std::rc::Rc::new(std::cell::RefCell::new(None));
    let seen = std::rc::Rc::clone(&offered);
    click(&mut rig, "effect-preset-export-0");
    assert!(rig.cx.did_prompt_for_new_path());
    rig.cx.simulate_new_path_selection(move |directory| {
        *seen.borrow_mut() = Some(directory.to_owned());
        Some("presets/Master effects.json".into())
    });
    frames(&mut rig.cx, 3);
    assert_eq!(*offered.borrow(), Some(std::path::PathBuf::from("presets")));
    let written = rig
        .preset_files
        .get("presets/Master effects.json")
        .expect("the preset was written");
    assert_eq!(written.name, "Master effects");
    assert_eq!(written.chain, compressor);

    // Import of a friend's preset: added under its name, applied like a
    // saved one.
    rig.preset_files.put(
        "friend.json",
        EffectPreset {
            id: written.id,
            name: "From a friend".into(),
            chain: compressor.clone(),
        },
    );
    click(&mut rig, "effect-preset-import");
    assert!(rig.cx.did_prompt_for_paths());
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["friend.json".into()]));
    frames(&mut rig.cx, 3);
    assert_eq!(preset_names(&rig), ["Master effects", "From a friend"]);
    assert_eq!(rig.routing.effect_presets()[1].name, "From a friend");
    assert_ne!(rig.routing.effect_presets()[1].id, written.id, "a free id");

    // A file the port refuses says why and adds nothing.
    click(&mut rig, "effect-preset-import");
    rig.cx
        .simulate_path_prompt_response(|_| Some(vec!["garbage.json".into()]));
    frames(&mut rig.cx, 3);
    let error = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.error.clone())
        .expect("the reason");
    assert!(error.contains("The preset was not imported"), "{error}");
    assert_eq!(rig.routing.effect_presets().len(), 2);
}

/// The default routing with a microphone feeding the Master bus, and no
/// monitoring bus.
fn with_microphone() -> RoutingDocument {
    let mut document = default_document();
    let add = document.add_input_command("Microphone", InputKind::DefaultCapture);
    add.apply(&mut document).expect("an input");
    let mic = NodeRef::Input(document.inputs[1].id);
    let master = NodeRef::Bus(document.master().expect("a master").id);
    let connect = document.connect_command(mic, master, TapPoint::PostFader);
    connect.apply(&mut document).expect("a connection");
    document
}

/// A plugin's sound is mixed as any other input (ADR-0342).
#[test]
fn the_input_of_a_plugin_has_a_strip_like_the_others() {
    let plugin = PluginId::parse("org.example.tone").expect("an identifier");
    let mut document = with_microphone();
    document.inputs[1].name = "Tone".into();
    document.inputs[1].kind = InputKind::of_plugin(&plugin);
    let mut rig = open(document);
    let node = NodeRef::Input(rig.routing.document().inputs[1].id);
    let index = index_of(&rig, node);
    let name = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].name.clone());
    assert_eq!(name.as_ref(), "Tone");
    assert!(rig.cx.debug_bounds("mixer-monitor-1").is_some());
    focus_fader(&mut rig, index);
    press(&mut rig.cx, "up");
    assert!((db(strip_of(&rig, node).gain) - 1.0).abs() < 1e-3);
}

fn monitor_of(rig: &Rig, index: usize) -> MonitorMode {
    rig.routing.document().inputs[index].monitor
}

/// Whether the monitoring menu is open, and on which entry.
fn monitor_menu(rig: &Rig) -> Option<usize> {
    rig.panel.read_with(&rig.cx, |panel, _| {
        panel.monitor_menu.map(|m| m.highlighted)
    })
}

fn menu_focused(rig: &mut Rig) -> bool {
    let panel = rig.panel.clone();
    rig.cx
        .update(|window, cx| panel.read_with(cx, |panel, _| panel.monitor_focus.is_focused(window)))
}

#[test]
fn the_monitoring_menu_is_reached_and_used_from_the_keyboard() {
    let mut rig = open(with_microphone());
    let mic = NodeRef::Input(rig.routing.document().inputs[1].id);
    let index = index_of(&rig, mic);
    assert_eq!(index, 1);
    // Every input strip has the button; a bus or a track has none.
    assert!(rig.cx.debug_bounds("mixer-monitor-0").is_some());
    assert!(rig.cx.debug_bounds("mixer-monitor-1").is_some());
    assert!(rig.cx.debug_bounds("mixer-monitor-2").is_none());
    let spoken = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[index].texts.monitor.clone()
    });
    assert_eq!(spoken.as_ref(), "Monitoring of Microphone: Monitor off");

    // Tab: the effects button, then the monitoring button, then the fader.
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.effects.clone());
        window.focus(&focus, cx);
    });
    frames(&mut rig.cx, 1);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 1);
    assert_eq!(focused(&mut rig, index), Some("monitor"));

    // Enter opens the menu on the current mode, with the focus in it.
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), Some(0));
    assert!(menu_focused(&mut rig));
    assert!(rig.cx.debug_bounds("mixer-monitor-menu-1").is_some());
    // The arrows move along the three modes and stop at the ends.
    press(&mut rig.cx, "up");
    assert_eq!(monitor_menu(&rig), Some(0));
    press(&mut rig.cx, "end");
    assert_eq!(monitor_menu(&rig), Some(2));
    press(&mut rig.cx, "up");
    assert_eq!(monitor_menu(&rig), Some(1));
    // Enter chooses "Monitor only": the routing takes it with a new
    // monitoring bus, the menu closes and the button has the focus back.
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 3);
    assert_eq!(monitor_menu(&rig), None);
    assert_eq!(focused(&mut rig, index), Some("monitor"));
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorOnly);
    let document = rig.routing.document();
    let bus = document.monitoring_bus().expect("a monitoring bus").id;
    // The plan sends the microphone to it and nowhere else.
    let graph = rig.routing.plan().graph.expect("a graph");
    let from_mic: Vec<NodeKey> = graph
        .connections
        .iter()
        .filter(|c| c.from == NodeKey::Input(SourceKey(document.inputs[1].id.get())))
        .map(|c| c.to)
        .collect();
    assert_eq!(from_mic, [NodeKey::Bus(bus)]);
    // The strips are read again: the monitoring bus has one.
    let roles: Vec<&str> = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips.iter().map(|r| r.role).collect()
    });
    assert!(roles.contains(&"Monitor"), "{roles:?}");
    let spoken = rig.panel.read_with(&rig.cx, |panel, _| {
        panel.strips[index].texts.monitor.clone()
    });
    assert_eq!(
        spoken.as_ref(),
        "Monitoring of Microphone: Monitor only (mute output)"
    );

    // Escape closes the menu without a change; so does Tab.
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), Some(1));
    press(&mut rig.cx, "down");
    press(&mut rig.cx, "escape");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), None);
    assert_eq!(focused(&mut rig, index), Some("monitor"));
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    press(&mut rig.cx, "tab");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), None);
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorOnly);

    // One undo takes back the mode and the bus it brought.
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    focus_fader(&mut rig, index);
    press(&mut rig.cx, undo);
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_of(&rig, 1), MonitorMode::Off);
    assert!(rig.routing.document().monitoring_bus().is_none());
    assert!(!rig.routing.can_undo());
    let shown = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].monitor);
    assert_eq!(shown, Some(MonitorMode::Off));
}

#[test]
fn a_mode_is_chosen_by_pointer_and_feedback_is_shown_disabled() {
    let mut rig = open(with_microphone());
    // The microphone: monitor and output, by pointer.
    click(&mut rig, "mixer-monitor-1");
    assert_eq!(monitor_menu(&rig), Some(0));
    click(&mut rig, "mixer-monitor-item-2");
    assert_eq!(monitor_menu(&rig), None);
    assert_eq!(monitor_of(&rig, 1), MonitorMode::MonitorAndOutput);
    // A press out of the menu closes it.
    click(&mut rig, "mixer-monitor-1");
    assert!(monitor_menu(&rig).is_some());
    click(&mut rig, "mixer-fader-3");
    assert_eq!(monitor_menu(&rig), None);
    // A second press on the button closes it too.
    click(&mut rig, "mixer-monitor-1");
    click(&mut rig, "mixer-monitor-1");
    assert_eq!(monitor_menu(&rig), None);

    // Desktop Audio records the default speakers, where the monitor
    // plays: the monitored modes are disabled and refused.
    let undone = rig.routing.document();
    click(&mut rig, "mixer-monitor-0");
    assert_eq!(monitor_menu(&rig), Some(0));
    click(&mut rig, "mixer-monitor-item-1");
    assert_eq!(monitor_menu(&rig), Some(1), "a disabled entry stays open");
    press(&mut rig.cx, "enter");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), Some(1));
    assert_eq!(rig.routing.document(), undone);
    press(&mut rig.cx, "escape");
    frames(&mut rig.cx, 2);
    assert_eq!(monitor_menu(&rig), None);
    assert_eq!(monitor_of(&rig, 0), MonitorMode::Off);

    // Were the routing to refuse a mode anyway, the strip says why and
    // shows what the routing holds.
    rig.panel.update(&mut rig.cx, |panel, cx| {
        panel.change_monitor(0, MonitorMode::MonitorOnly, cx);
    });
    frames(&mut rig.cx, 3);
    let error = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.error.clone())
        .expect("the reason");
    assert!(
        error.contains("The monitoring was not changed: Desktop Audio cannot be monitored"),
        "{error}"
    );
    let shown = rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[0].monitor);
    assert_eq!(shown, Some(MonitorMode::Off));
}

#[test]
fn each_strip_says_its_aux_sends_and_whether_the_monitor_hears_it() {
    // Desktop Audio and Track 1 feed the monitoring bus, named the
    // monitoring route; Desktop Audio also sends to an Aux bus.
    let mut document = with_monitor();
    let monitor = document
        .buses
        .iter()
        .find(|bus| bus.kind == BusKind::Monitor)
        .expect("a monitor")
        .id;
    document.routes.monitoring.bus = Some(monitor);
    let add = document.add_bus_command("Reverb", BusKind::Aux, ChannelLayout::Stereo);
    add.apply(&mut document).expect("an aux");
    let aux = NodeRef::Bus(document.buses.last().expect("the aux").id);
    let input = NodeRef::Input(document.inputs[0].id);
    let send = document.connect_command(input, aux, TapPoint::PostFader);
    send.apply(&mut document).expect("a send");
    let master = NodeRef::Bus(document.master().expect("a master").id);
    let mut rig = open(document);
    let badge = |rig: &Rig, node: NodeRef| {
        let index = index_of(rig, node);
        rig.panel
            .read_with(&rig.cx, |panel, _| panel.strips[index].routes.clone())
    };

    let desktop = badge(&rig, input);
    assert_eq!((desktop.sends, desktop.heard), (1, true));
    assert_eq!(
        desktop.spoken.as_ref(),
        "Desktop Audio: sends to 1 Aux bus; heard on the monitor"
    );
    assert!(badge(&rig, master).heard, "through Track 1");
    assert!(!badge(&rig, aux).heard, "the Aux bus feeds nothing");
    assert!(
        !badge(&rig, NodeRef::Bus(monitor)).heard,
        "the bus is not its own source"
    );
    // The line is drawn in the strip, clear of its clipping indicator: on
    // the name's line at the mixer's default height.
    let index = index_of(&rig, input);
    let line = rig
        .cx
        .debug_bounds(Box::leak(format!("mixer-routes-{index}").into_boxed_str()))
        .expect("the routing line is drawn");
    let clip = rig
        .cx
        .debug_bounds(Box::leak(format!("mixer-clip-{index}").into_boxed_str()))
        .expect("the clipping indicator is drawn");
    let fader = rig
        .cx
        .debug_bounds(Box::leak(format!("mixer-fader-{index}").into_boxed_str()))
        .expect("the fader is drawn");
    assert!(line.left() > fader.left(), "{line:?} in the strip");
    assert!(!line.intersects(&clip), "{line:?} clear of {clip:?}");

    // Soloing the Aux bus: the monitor hears it, and Desktop Audio
    // through it, no longer Master.
    rig.routing
        .set_strip(
            aux,
            Strip {
                solo: true,
                ..strip_of(&rig, aux)
            },
            None,
        )
        .expect("a solo");
    rig.panel.update(&mut rig.cx, MixerPanel::reload);
    frames(&mut rig.cx, 2);
    assert!(badge(&rig, aux).heard);
    assert!(badge(&rig, input).heard, "through the Aux bus");
    assert!(!badge(&rig, master).heard, "solo replaces what it heard");
    assert_eq!(
        badge(&rig, master).spoken.as_ref(),
        "Master: no Aux send; not heard on the monitor"
    );
}

#[test]
fn a_solo_pressed_on_a_strip_relights_every_monitoring_dot_without_a_reload() {
    let mut document = with_monitor();
    let monitor = document
        .buses
        .iter()
        .find(|bus| bus.kind == BusKind::Monitor)
        .expect("a monitor")
        .id;
    document.routes.monitoring.bus = Some(monitor);
    let input = NodeRef::Input(document.inputs[0].id);
    let master = NodeRef::Bus(document.master().expect("a master").id);
    let mut rig = open(document);
    let heard = |rig: &Rig, node: NodeRef| {
        let index = index_of(rig, node);
        rig.panel
            .read_with(&rig.cx, |panel, _| panel.strips[index].routes.heard)
    };
    assert!(heard(&rig, master), "through Track 1");

    // Solo Desktop Audio from its strip: the monitor hears it alone, and
    // Master's dot goes out with no reload asked.
    let index = index_of(&rig, input);
    let panel = rig.panel.clone();
    rig.cx.update(|window, cx| {
        let focus = panel.read_with(cx, |panel, _| panel.strips[index].focus.solo.clone());
        window.focus(&focus, cx);
    });
    press(&mut rig.cx, "space");
    frames(&mut rig.cx, 4);
    assert!(strip_of(&rig, input).solo);
    assert!(heard(&rig, input));
    assert!(!heard(&rig, master), "solo replaces what it heard");

    // Undone from the routing, as another view would: lit again.
    rig.routing.undo().expect("the solo undone");
    frames(&mut rig.cx, 4);
    assert!(heard(&rig, master));
}

#[test]
fn a_change_of_language_says_the_strips_again_in_it() {
    use crate::locale::{choose, Language, LanguageChoice};

    let mut rig = open(with_monitor());
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    let index = index_of(&rig, input);
    let said = |rig: &Rig| {
        rig.panel.read_with(&rig.cx, |panel, _| {
            let row = &panel.strips[index];
            (
                row.texts.fader.to_string(),
                row.texts.pan_value.to_string(),
                row.routes.spoken.to_string(),
            )
        })
    };
    let (fader, pan, _) = said(&rig);
    let name = rig.routing.draft().inputs[0].name.clone();
    assert_eq!(fader, format!("Fader of {name}"));
    assert_eq!(pan, "Centre");

    rig.cx
        .update(|_, cx| choose(LanguageChoice::Fixed(Language::French), cx));
    frames(&mut rig.cx, 4);
    let (fader, pan, routes) = said(&rig);
    assert_eq!(fader, format!("Fader de {name}"));
    assert_eq!(pan, "Centre");
    assert!(routes.starts_with(&format!("{name}\u{a0}: ")), "{routes}");
    assert!(routes.ends_with("sur le retour"), "{routes}");

    // And back, leaving the thread in English.
    rig.cx
        .update(|_, cx| choose(LanguageChoice::Fixed(Language::English), cx));
    frames(&mut rig.cx, 4);
    assert_eq!(said(&rig).0, format!("Fader of {name}"));
}

/// What the line above the strips says.
fn said(rig: &Rig) -> Option<String> {
    rig.panel.read_with(&rig.cx, |panel, _| {
        panel.message().map(|said| said.to_string())
    })
}

#[test]
fn a_change_the_routing_keeps_pending_is_never_shown_as_done() {
    let mut document = with_microphone();
    document.routes.recording.truncate(1);
    let mut rig = open(document);
    let mic = NodeRef::Input(rig.routing.document().inputs[1].id);
    let index = index_of(&rig, mic);
    assert_eq!(said(&rig), None);

    // The only recorded track is deleted in another view: the engine
    // keeps the routing it had, and the strips say so at once.
    let recorded = rig.routing.document().routes.recording[0].track;
    let remove = RoutingCommand::Remove {
        node: NodeRef::Track(recorded),
    };
    rig.routing.edit(&remove).expect("an edit");
    assert_eq!(rig.routing.issues().len(), 1);
    frames(&mut rig.cx, 3);
    let pending = "The routing has 1 problem to fix; the engine keeps the last valid routing.";
    assert_eq!(said(&rig).as_deref(), Some(pending));

    // A mute is in the draft and not in what the engine runs: still said.
    rig.panel
        .update(&mut rig.cx, |panel, cx| panel.toggle_mute(index, cx));
    frames(&mut rig.cx, 3);
    assert!(rig.routing.draft().strip(mic).expect("a strip").muted);
    assert!(!strip_of(&rig, mic).muted);
    assert_eq!(said(&rig).as_deref(), Some(pending));

    // The undo of the mute leaves the problem; the undo of the deletion
    // takes it away, and the line with it.
    rig.panel
        .update(&mut rig.cx, |panel, cx| panel.history(false, cx));
    frames(&mut rig.cx, 3);
    assert_eq!(said(&rig).as_deref(), Some(pending));
    rig.panel
        .update(&mut rig.cx, |panel, cx| panel.history(false, cx));
    frames(&mut rig.cx, 3);
    assert_eq!(rig.routing.issues(), []);
    assert_eq!(said(&rig), None);
}

#[test]
fn monitoring_on_the_device_desktop_audio_records_is_said() {
    let mut rig = open(with_microphone());
    let mic = rig.routing.document().inputs[1].id;
    assert_eq!(said(&rig), None);
    rig.routing
        .set_input_monitoring(mic, MonitorMode::MonitorOnly)
        .expect("a monitored microphone");
    frames(&mut rig.cx, 3);
    let recorded = "Desktop Audio records what you monitor a second time. Choose another \
                    monitoring device in Settings > Audio.";
    assert_eq!(said(&rig).as_deref(), Some(recorded));
    let headset = DeviceRef {
        endpoint_id: "headset".into(),
        name_hint: None,
        stable_id: None,
    };
    let chosen = rig.routing.set_monitoring_device(Some(&headset));
    chosen.expect("another device");
    frames(&mut rig.cx, 3);
    assert_eq!(said(&rig), None);
}

#[test]
fn a_mute_that_cannot_be_saved_works_and_is_said() {
    let mut rig = open(with_microphone());
    let mic = NodeRef::Input(rig.routing.document().inputs[1].id);
    let index = index_of(&rig, mic);
    // The disk is full while the user is live.
    rig.repository.fail_saves(true);
    let mute = |rig: &mut Rig| {
        rig.panel
            .update(&mut rig.cx, |panel, cx| panel.toggle_mute(index, cx));
        frames(&mut rig.cx, 3);
    };
    mute(&mut rig);
    assert!(strip_of(&rig, mic).muted, "what the engine runs");
    assert!(rig
        .panel
        .read_with(&rig.cx, |panel, _| panel.strips[index].strip.muted));
    let said_now = said(&rig).expect("a line above the strips");
    assert!(said_now.starts_with("Audio changes work now but are not saved"));
    rig.repository.fail_saves(false);
    mute(&mut rig);
    assert!(!strip_of(&rig, mic).muted);
    assert_eq!(said(&rig), None, "saved again");
}

#[test]
fn choosing_the_same_monitoring_mode_again_brings_back_a_removed_bus() {
    let mut rig = open(with_microphone());
    let mic = NodeRef::Input(rig.routing.document().inputs[1].id);
    let index = index_of(&rig, mic);
    let choose = |rig: &mut Rig| {
        rig.panel.update(&mut rig.cx, |panel, cx| {
            panel.change_monitor(index, MonitorMode::MonitorAndOutput, cx);
        });
        frames(&mut rig.cx, 3);
    };
    choose(&mut rig);
    assert_eq!(rig.routing.heard_on_monitor(), [mic]);
    let bus = rig.routing.document().monitoring_bus().expect("a bus").id;
    let remove = RoutingCommand::Remove {
        node: NodeRef::Bus(bus),
    };
    rig.routing.edit(&remove).expect("an edit");
    frames(&mut rig.cx, 3);
    assert_eq!(rig.routing.heard_on_monitor(), []);
    choose(&mut rig);
    assert_eq!(rig.routing.heard_on_monitor(), [mic]);
}
