//! The mixer dock's tabs in a headless window (ADR-0040, ADR-0151): the
//! Production view at 1440 x 900 over in-memory services and an
//! in-memory audio routing, drawn into memory, nothing on screen.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui::{
    px, size, Entity, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, InMemoryPreferencesStore, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_engine::{MeterTarget, SourceKey, MAX_METER_CHANNELS};
use openrecord_application::ports::audio_meters::{AudioMeterLevels, MeterLevels};
use openrecord_application::ports::preferences::{AudioRoutingMode, PreferencesStore};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{Camera, Size};
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout,
};

use super::dock::MixerTab;
use super::panel::METER_PERIOD;
use super::patchbay::{PatchbayView, VIEWPORT_SAVE_DELAY};
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::surfaces::Drawer;
use crate::views::production::ProductionView;
use crate::views::routing_modes::tests::NoRoutingMode;
use crate::views::RoutingModesView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    routing: Option<Arc<AudioRoutingService>>,
    repository: Arc<InMemoryAudioRoutingRepository>,
    meters: Arc<FakeLevels>,
}

/// Meter levels the test sets, as the engine would show them.
#[derive(Debug, Default)]
struct FakeLevels {
    levels: Mutex<Vec<MeterLevels>>,
}

impl FakeLevels {
    /// Both channels of `target` peaking at `peak` dBFS.
    fn set(&self, target: MeterTarget, peak: f32) {
        let mut peak_dbfs = [f32::NEG_INFINITY; MAX_METER_CHANNELS];
        peak_dbfs[..2].fill(peak);
        *self.levels.lock().unwrap_or_else(PoisonError::into_inner) = vec![MeterLevels {
            target,
            channels: 2,
            peak_dbfs,
            hold_dbfs: peak_dbfs,
            rms_dbfs: peak_dbfs,
            clip_mask: 0,
            blocks: 1,
        }];
    }
}

impl AudioMeterLevels for FakeLevels {
    fn levels(&self, out: &mut Vec<MeterLevels>) {
        out.clear();
        out.extend_from_slice(&self.levels.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn clear_clip(&self, _: MeterTarget) -> bool {
        false
    }

    fn clear_all_clips(&self) {}
}

/// Production over the default routing, or over none.
fn open(with_routing: bool) -> Rig {
    open_with(with_routing, Arc::new(InMemoryPreferencesStore::default()))
}

/// Production over the default routing, or over none, with `preferences`.
fn open_with(with_routing: bool, preferences: Arc<dyn PreferencesStore>) -> Rig {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document: default_document(),
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = with_routing.then(|| {
        Arc::new(
            AudioRoutingService::open(repository.clone(), Arc::new(UnavailablePresetCodec))
                .expect("the routing opens"),
        )
    });
    let meters = Arc::new(FakeLevels::default());
    let audio = match &routing {
        Some(routing) => AudioServices {
            routing: Some(Arc::clone(routing)),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::clone(&meters) as Arc<dyn AudioMeterLevels>,
            ..AudioServices::unavailable("")
        },
        None => AudioServices::unavailable("No audio routing in this test."),
    };
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences,
        audio,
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
    Rig {
        cx,
        view,
        routing,
        repository,
        meters,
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

impl Rig {
    fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
        frames(&mut self.cx, 2);
    }

    fn tab(&self) -> MixerTab {
        self.view.read_with(&self.cx, |v, _| v.mixer_dock.tab())
    }

    fn patchbay(&self) -> Option<Entity<PatchbayView>> {
        self.view
            .read_with(&self.cx, |v, _| v.mixer_dock.patchbay().cloned())
    }

    fn key(&mut self, key: &'static str) {
        let keystroke = Keystroke::parse(key).expect("a keystroke");
        self.cx.simulate_event(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(KeyUpEvent { keystroke });
        frames(&mut self.cx, 1);
    }

    /// The window position of canvas point `p` in the patchbay.
    fn on_graph(
        &mut self,
        patchbay: &Entity<PatchbayView>,
        p: openrecord_domain::audio_routing::Point,
    ) -> gpui::Point<gpui::Pixels> {
        let bounds = self.cx.debug_bounds("patchbay").expect("the graph");
        let viewport = patchbay.read_with(&self.cx, |v, _| v.viewport());
        let view = Size::new(f32::from(bounds.size.width), f32::from(bounds.size.height));
        let s = Camera::new(viewport, view).to_screen(p);
        gpui::point(bounds.origin.x + px(s.x), bounds.origin.y + px(s.y))
    }

    /// The routing modes' switch, as the Audio page of Settings shows
    /// it, in the same app.
    fn modes(&mut self) -> Entity<RoutingModesView> {
        self.cx
            .update(|_, cx| gpui::AppContext::new(cx, RoutingModesView::new))
    }

    fn set_mode(&mut self, modes: &Entity<RoutingModesView>, mode: AudioRoutingMode) {
        modes.update(&mut self.cx, |view, cx| view.set_mode(mode, cx));
        self.cx.run_until_parked();
        frames(&mut self.cx, 2);
    }

    fn patchbay_metering(&self) -> bool {
        self.patchbay()
            .is_some_and(|p| p.read_with(&self.cx, |v, _| v.is_metering()))
    }

    fn strips_metering(&self) -> bool {
        let panel = self.view.read_with(&self.cx, |v, _| v.mixer.clone());
        panel.read_with(&self.cx, |panel, _| panel.is_metering())
    }
}

#[test]
fn the_patchbay_tab_shows_the_routing_in_place_of_the_strips() {
    let mut rig = open(true);
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_some());
    assert!(rig.patchbay().is_none(), "made only when first shown");
    assert!(rig.strips_metering());

    rig.click("mixer-tab-patchbay");
    assert_eq!(rig.tab(), MixerTab::Patchbay);
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_none());
    let patchbay = rig.patchbay().expect("the patchbay");
    let stats = patchbay.read_with(&rig.cx, |v, _| v.stats());
    assert!(stats.paints > 0 && stats.nodes > 0, "{stats:?}");
    // Only the shown tab reads the meters.
    assert!(!rig.strips_metering());
    assert!(patchbay.read_with(&rig.cx, |v, _| v.is_metering()));

    // An edit made elsewhere shows when the patchbay comes forward.
    rig.click("mixer-tab-strips");
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_some());
    assert!(rig.strips_metering());
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.is_metering()));
    let routing = rig.routing.clone().expect("a routing");
    routing
        .edit_with(|draft| Some(draft.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo)))
        .expect("a bus");
    rig.click("mixer-tab-patchbay");
    let nodes = rig
        .patchbay()
        .expect("the same patchbay")
        .read_with(&rig.cx, |v, _| v.scene().nodes().len());
    assert_eq!(nodes, routing.draft().nodes().count());
}

#[test]
fn hiding_the_patchbay_keeps_its_viewport() {
    let mut rig = open(true);
    rig.click("mixer-tab-patchbay");
    let patchbay = rig.patchbay().expect("the patchbay");
    let before = rig.repository.stored().map(|s| s.document.editor.viewport);
    // Panned with a trackpad over the graph, then hidden at once.
    let over = rig.cx.debug_bounds("patchbay").expect("the graph").center();
    rig.cx.simulate_event(ScrollEvent {
        position: over,
        delta: ScrollDelta::Pixels(gpui::point(px(-200.0), px(0.0))),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let panned = patchbay.read_with(&rig.cx, |v, _| v.viewport());
    assert_ne!(Some(panned), before, "the scroll panned the graph");
    rig.click("mixer-tab-strips");
    assert!(VIEWPORT_SAVE_DELAY > FRAME * 3, "kept before its delay");
    let stored = rig.repository.stored().expect("stored").document;
    assert_eq!(stored.editor.viewport, panned);
}

#[test]
fn without_a_routing_the_patchbay_tab_does_nothing() {
    let mut rig = open(false);
    rig.click("mixer-tab-patchbay");
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.patchbay().is_none());
}

#[test]
fn the_mounted_patchbay_takes_the_pointer_the_keys_and_the_meters() {
    let mut rig = open(true);
    let routing = rig.routing.clone().expect("a routing");
    let draft = routing.draft();
    let input = draft.inputs[0].id;
    rig.meters
        .set(MeterTarget::Source(SourceKey(input.get())), -12.0);
    rig.click("mixer-tab-patchbay");
    let patchbay = rig.patchbay().expect("the patchbay");
    for _ in 0..3 {
        rig.cx.executor().advance_clock(METER_PERIOD);
        frames(&mut rig.cx, 1);
    }
    assert!(patchbay.read_with(&rig.cx, |v, _| v.stats().active) >= 1);

    // A click on the graph gives it the keys.
    let bounds = rig.cx.debug_bounds("patchbay").expect("the graph");
    let empty = gpui::point(bounds.origin.x + px(16.0), bounds.bottom() - px(16.0));
    rig.cx.simulate_click(empty, Modifiers::none());
    frames(&mut rig.cx, 2);
    let focus = patchbay.read_with(&rig.cx, |v, _| v.focus_handle());
    assert!(rig.cx.update(|window, _| focus.is_focused(window)));
    let zoom = patchbay.read_with(&rig.cx, |v, _| v.viewport().zoom);
    rig.key("+");
    assert!(patchbay.read_with(&rig.cx, |v, _| v.viewport().zoom) > zoom);

    // Find, then Escape back to the graph.
    rig.key("ctrl-f");
    assert!(patchbay.read_with(&rig.cx, |v, _| v.has_prompt()));
    rig.cx.simulate_input("track");
    frames(&mut rig.cx, 1);
    let found = patchbay.read_with(&rig.cx, |v, _| v.selection().items().len());
    assert_eq!(found, draft.tracks.len());
    rig.key("escape");
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.has_prompt()));
    assert!(rig.cx.update(|window, _| focus.is_focused(window)));
    // Escape on the graph clears the selection.
    rig.key("escape");
    assert!(patchbay.read_with(&rig.cx, |v, _| v.selection().is_empty()));

    // A drag released outside the dock ends there.
    let grab = rig.on_graph(&patchbay, point(30.0, 10.0));
    rig.cx.simulate_event(MouseDownEvent {
        position: grab,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    assert!(patchbay.read_with(&rig.cx, |v, _| v.has_gesture()));
    let outside = gpui::point(bounds.origin.x + px(40.0), bounds.origin.y - px(200.0));
    rig.cx.simulate_event(MouseUpEvent {
        position: outside,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 1,
    });
    frames(&mut rig.cx, 1);
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.has_gesture()));
    // Back over the graph with no button: nothing follows the pointer.
    rig.cx.simulate_event(MouseMoveEvent {
        position: empty,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    frames(&mut rig.cx, 1);
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.has_gesture()));
    assert_eq!(routing.draft().editor.positions, draft.editor.positions);
}

#[test]
fn in_simple_mode_the_dock_has_no_patchbay_tab() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences
        .save_audio_routing_mode(AudioRoutingMode::Simple)
        .expect("kept");
    let mut rig = open_with(true, preferences);
    assert!(rig.cx.debug_bounds("mixer-tab-patchbay").is_none());
    assert!(rig.cx.debug_bounds("mixer-tab-strips").is_none());
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_some());
    // Asked for all the same, as a shortcut would: the strips stay.
    let view = rig.view.clone();
    view.update(&mut rig.cx, |view, cx| {
        view.show_mixer_tab(MixerTab::Patchbay, cx);
    });
    frames(&mut rig.cx, 2);
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.patchbay().is_none());
    assert!(rig.strips_metering());

    // Advanced mode chosen on the Audio page: the tabs come back.
    let modes = rig.modes();
    rig.set_mode(&modes, AudioRoutingMode::Advanced);
    rig.click("mixer-tab-patchbay");
    assert_eq!(rig.tab(), MixerTab::Patchbay);
    assert!(rig.patchbay_metering());
}

#[test]
fn the_patchbay_gives_way_in_simple_mode_and_comes_back_as_it_was() {
    let mut rig = open(true);
    rig.click("mixer-tab-patchbay");
    let patchbay = rig.patchbay().expect("the patchbay");
    let over = rig.cx.debug_bounds("patchbay").expect("the graph").center();
    rig.cx.simulate_event(ScrollEvent {
        position: over,
        delta: ScrollDelta::Pixels(gpui::point(px(-200.0), px(0.0))),
        ..ScrollEvent::default()
    });
    frames(&mut rig.cx, 1);
    let panned = patchbay.read_with(&rig.cx, |v, _| v.viewport());
    let before = rig.routing.clone().expect("a routing").draft();

    // Simple mode chosen on the Audio page while the patchbay shows.
    let modes = rig.modes();
    rig.set_mode(&modes, AudioRoutingMode::Simple);
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.cx.debug_bounds("mixer-tab-patchbay").is_none());
    assert!(rig.cx.debug_bounds("patchbay").is_none());
    assert!(rig.cx.debug_bounds("mixer-fader-0").is_some());
    assert!(rig.strips_metering());
    assert!(!rig.patchbay_metering());
    // Its viewport was kept as it was hidden; nothing else changed.
    let stored = rig.repository.stored().expect("stored").document;
    assert_eq!(stored.editor.viewport, panned);
    let mut after = rig.routing.clone().expect("a routing").draft();
    after.editor.viewport = before.editor.viewport;
    assert_eq!(after, before);

    // Back to Advanced: the tab is offered again, the strips stay until
    // it is chosen, and the same patchbay comes back where it was.
    rig.set_mode(&modes, AudioRoutingMode::Advanced);
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.cx.debug_bounds("mixer-tab-patchbay").is_some());
    rig.click("mixer-tab-patchbay");
    let again = rig.patchbay().expect("the patchbay");
    assert_eq!(again.entity_id(), patchbay.entity_id());
    assert_eq!(again.read_with(&rig.cx, |v, _| v.viewport()), panned);
    assert!(rig.patchbay_metering());
    assert!(!rig.strips_metering());
}

#[test]
fn the_dock_follows_a_mode_the_preferences_cannot_keep() {
    let mut rig = open_with(true, Arc::new(NoRoutingMode::default()));
    rig.click("mixer-tab-patchbay");
    assert_eq!(rig.tab(), MixerTab::Patchbay);
    let modes = rig.modes();
    rig.set_mode(&modes, AudioRoutingMode::Simple);
    assert!(modes.read_with(&rig.cx, |view, _| view.problem().is_some()));
    assert_eq!(rig.tab(), MixerTab::Strips);
    assert!(rig.cx.debug_bounds("mixer-tab-patchbay").is_none());
}

#[test]
fn the_patchbay_menu_keeps_its_keys_from_production() {
    let mut rig = open(true);
    let routing = rig.routing.clone().expect("a routing");
    let input = routing.draft().inputs[0].id;
    let muted = |routing: &AudioRoutingService| routing.draft().inputs[0].strip.muted;
    rig.click("mixer-tab-patchbay");
    let patchbay = rig.patchbay().expect("the patchbay");
    // A drawer open, which Production's Escape would close.
    let view = rig.view.clone();
    view.update(&mut rig.cx, |view, cx| {
        view.toggle_drawer(Drawer::Performance, cx);
    });
    frames(&mut rig.cx, 2);
    let drawer_open = |rig: &Rig| {
        rig.view
            .read_with(&rig.cx, |v, _| v.surfaces.is_open(Drawer::Performance))
    };
    assert!(drawer_open(&rig));

    // The graph takes the keys; everything selected, Shift+F10 opens the
    // menu of the first box, Desktop Audio, with the focus in it.
    let bounds = rig.cx.debug_bounds("patchbay").expect("the graph");
    let empty = gpui::point(bounds.origin.x + px(16.0), bounds.bottom() - px(16.0));
    rig.cx.simulate_click(empty, Modifiers::none());
    frames(&mut rig.cx, 2);
    rig.key("ctrl-a");
    rig.key("shift-f10");
    assert!(patchbay.read_with(&rig.cx, |v, _| v.has_menu()));
    let menu_focus = patchbay.read_with(&rig.cx, |v, _| v.menu_focus_handle());
    assert!(rig.cx.update(|window, _| menu_focus.is_focused(window)));
    // Down to Mute, Enter runs it.
    rig.key("down");
    rig.key("enter");
    assert!(muted(&routing), "{input:?} muted from the menu");
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.has_menu()));
    let focus = patchbay.read_with(&rig.cx, |v, _| v.focus_handle());
    assert!(rig.cx.update(|window, _| focus.is_focused(window)));

    // Escape closes the menu, not the drawer.
    rig.key("shift-f10");
    rig.key("escape");
    assert!(!patchbay.read_with(&rig.cx, |v, _| v.has_menu()));
    assert!(drawer_open(&rig));
    assert!(rig.cx.update(|window, _| focus.is_focused(window)));

    // Space runs an entry too: Unmute.
    rig.key("shift-f10");
    rig.key("down");
    rig.key("space");
    assert!(!muted(&routing));
    assert!(drawer_open(&rig));
}
