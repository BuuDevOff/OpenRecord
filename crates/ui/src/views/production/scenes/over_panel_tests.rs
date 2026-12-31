//! The block of the layers over all scenes (ADR-0464), in GPUI's test
//! window (ADR-0040) over scenes kept in memory, nothing on screen: added,
//! switched, edited and removed by their buttons, and switched by a
//! shortcut.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::{LayerTransitionKind, SceneLayer};

use super::menus::Command;
use super::ScenesRail;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

const FRAME: Duration = Duration::from_micros(16_667);

struct Opened {
    cx: VisualTestContext,
    service: Arc<SceneService>,
    rail: Entity<ScenesRail>,
    game: SceneId,
    logo: SceneId,
}

impl Opened {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    fn is_drawn(&mut self, selector: &str) -> bool {
        let selector: &'static str = selector.to_owned().leak();
        self.cx.debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &str) {
        let selector: &'static str = selector.to_owned().leak();
        let bounds = self.cx.debug_bounds(selector);
        let at = bounds
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.frames(3);
    }

    fn layers(&self) -> Vec<SceneLayer> {
        self.service.snapshot().layers().to_vec()
    }
}

/// The tab over a scene on air and one with a logo.
fn open() -> Opened {
    let services = UiServices::in_memory();
    let service = Arc::clone(&services.scenes.service);
    let [game, logo] =
        ["Game", "Logo"].map(|name| service.add_scene(Some(name)).expect("a scene is added"));
    service.set_active(game).expect("the scene is there");
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    // Tall enough for the settings of a layer.
    let window = app.open_window(size(px(1440.0), px(2_400.0)), |_, cx| {
        ProductionView::new(cx)
    });
    let view = window.root(&mut app).expect("the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    let mut opened = Opened {
        cx,
        service,
        rail,
        game,
        logo,
    };
    opened.frames(4);
    opened
}

#[test]
fn a_scene_becomes_a_layer_is_switched_and_is_taken_away() {
    let mut opened = open();
    let (game, logo) = (opened.game, opened.logo);
    // Without a layer the block takes no room; the menu of the panel opens it.
    assert!(!opened.is_drawn("layers-panel"));
    let rail = opened.rail.clone();
    rail.update_in(&mut opened.cx, |rail, window, cx| {
        rail.run_command(Command::AddLayer, window, cx);
    });
    opened.frames(3);
    assert!(opened.is_drawn("layers-panel"));
    opened.click(&format!("layers-choice-{}", logo.get()));
    assert_eq!(opened.layers(), [SceneLayer::new(logo)]);
    // Its settings open, the list of scenes closes, and the scene on air
    // stays there.
    assert!(!opened.is_drawn("layers-choice-0"));
    assert!(opened.is_drawn("layer-transition"));
    assert_eq!(opened.service.active(), Some(game));

    opened.click(&format!("layer-switch-{}", logo.get()));
    assert!(!opened.layers()[0].visible);
    opened.click(&format!("layer-remove-{}", logo.get()));
    assert_eq!(opened.layers(), []);
    assert!(opened.service.snapshot().scene(logo).is_some());
}

#[test]
fn a_layer_is_told_where_it_shows_and_the_cost_is_said_only_when_there_is_one() {
    let mut opened = open();
    let (game, logo) = (opened.game, opened.logo);
    opened.service.add_layer(logo).unwrap();
    opened.frames(3);
    opened.click(&format!("layer-settings-{}", logo.get()));
    assert!(!opened.is_drawn("layers-cost"));
    opened.click(&format!("layer-in-recording-{}", logo.get()));
    assert!(opened.is_drawn("layers-cost"));
    opened.click(&format!("layer-on-mobile-{}", logo.get()));
    opened.click(&format!("layer-over-{}", game.get()));
    let expected = SceneLayer {
        in_recording: false,
        on_mobile: false,
        excluded: vec![game],
        ..SceneLayer::new(logo)
    };
    assert_eq!(opened.layers(), [expected]);
    opened.click(&format!("layer-over-{}", game.get()));
    assert_eq!(opened.layers()[0].excluded, []);
}

#[test]
fn the_first_layer_of_the_list_is_the_front_one_and_moves_back() {
    let mut opened = open();
    let (game, logo) = (opened.game, opened.logo);
    opened.service.add_layer(logo).unwrap();
    opened.service.add_layer(game).unwrap();
    opened.frames(3);
    opened.click(&format!("layer-settings-{}", game.get()));
    opened.click(&format!("layer-back-{}", game.get()));
    let order: Vec<SceneId> = opened.layers().iter().map(|layer| layer.scene).collect();
    assert_eq!(order, [game, logo]);
    // The shortcut of the first place switches the one in front.
    opened.cx.update(|window, cx| {
        use crate::views::production::layer_shortcuts;
        let action = layer_shortcuts::action(layer_shortcuts::all()[0].0).unwrap();
        window.dispatch_action(action, cx);
    });
    opened.frames(3);
    let on: Vec<bool> = opened.layers().iter().map(|layer| layer.visible).collect();
    assert_eq!(on, [true, false]);
}

#[test]
fn a_slide_asks_for_its_edge() {
    let mut opened = open();
    let logo = opened.logo;
    opened.service.add_layer(logo).unwrap();
    opened.frames(3);
    opened.click(&format!("layer-settings-{}", logo.get()));
    assert!(!opened.is_drawn("layer-edge"));
    let slide = SceneLayer {
        transition: LayerTransitionKind::SlideTop,
        ..SceneLayer::new(logo)
    };
    opened.service.edit_layer(slide, None).unwrap();
    opened.frames(3);
    assert!(opened.is_drawn("layer-edge"));
    assert!(opened.is_drawn("layer-duration"));
}

#[test]
fn the_menu_of_a_scene_shows_it_over_the_others_and_no_more() {
    let mut opened = open();
    let logo = opened.logo;
    for over in [true, false] {
        let rail = opened.rail.clone();
        rail.update_in(&mut opened.cx, |rail, window, cx| {
            rail.run_command(Command::ShowOverAll(logo, over), window, cx);
        });
        opened.frames(3);
        assert_eq!(opened.layers().len(), usize::from(over));
        assert_eq!(opened.is_drawn("layers-panel"), over);
    }
}
