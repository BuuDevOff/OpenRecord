//! The mixer dock's tabs in a headless window (ADR-0040, ADR-0151): the
//! Production view at 1440 x 900 over in-memory services and an
//! in-memory audio routing, drawn into memory, nothing on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Entity, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext,
    Window,
};
use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_meters::NoMeterLevels;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{
    default_document, AudioRoutingState, BusKind, ChannelLayout,
};

use super::dock::MixerTab;
use super::patchbay::{PatchbayView, VIEWPORT_SAVE_DELAY};
use crate::services::{AudioServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

struct Rig {
    cx: VisualTestContext,
    view: Entity<ProductionView>,
    routing: Option<Arc<AudioRoutingService>>,
    repository: Arc<InMemoryAudioRoutingRepository>,
}

/// Production over the default routing, or over none.
fn open(with_routing: bool) -> Rig {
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
    let audio = match &routing {
        Some(routing) => AudioServices {
            routing: Some(Arc::clone(routing)),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::new(NoMeterLevels),
            ..AudioServices::unavailable("")
        },
        None => AudioServices::unavailable("No audio routing in this test."),
    };
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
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
