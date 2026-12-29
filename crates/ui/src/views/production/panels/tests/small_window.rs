//! What floats over a panel, in a window smaller than the main one ever
//! is: it stays inside, and scrolls when it has more to show.

use openrecord_application::in_memory::{
    InMemoryAudioRoutingRepository, NoAudioMeters, UnavailablePresetCodec,
};
use openrecord_application::ports::audio_meters::NoMeterLevels;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_domain::audio_routing::{default_document, AudioRoutingState};
use openrecord_domain::source::SourceKindTag;

use super::canvas_menu::{open_scene, open_scene_of, SOURCE};
use super::*;
use crate::services::AudioServices;
use crate::views::production::scenes::ScenesRail;

/// The tab over the audio routing the app starts with.
fn open_mixer() -> Rig {
    let repository = Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
        document: default_document(),
        presets: Vec::new(),
        effect_presets: Vec::new(),
    }));
    let routing = AudioRoutingService::open(repository, Arc::new(UnavailablePresetCodec))
        .expect("the routing opens");
    let services = UiServices::in_memory();
    open_with(UiServices {
        audio: AudioServices {
            routing: Some(Arc::new(routing)),
            meters: Arc::new(NoAudioMeters),
            levels: Arc::new(NoMeterLevels),
            unavailable: String::new(),
            preset_files: services.audio.preset_files.clone(),
        },
        ..services
    })
}

/// That `selector` is drawn inside the window of `cx`.
fn assert_inside(cx: &mut VisualTestContext, selector: &'static str) {
    let window = cx.update(|window, _| window.viewport_size());
    let shown = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("nothing tagged {selector} was drawn"));
    assert!(
        shown.left() >= px(0.0)
            && shown.top() >= px(0.0)
            && shown.right() <= window.width
            && shown.bottom() <= window.height,
        "{selector} at {shown:?} in a window of {window:?}"
    );
}

#[test]
fn what_opens_over_the_mixer_fits_its_window() {
    let mut rig = open_mixer();
    click(&mut rig.cx, "panel-detach-mixer");
    let mut mixer = rig.panel(PanelKind::Mixer);
    // As it opens, then at its smallest.
    for smallest in [false, true] {
        if smallest {
            let (width, height) = min_size(PanelKind::Mixer);
            mixer.simulate_resize(size(px(width), px(height)));
            frames(&mut mixer, 3);
        }
        click(&mut mixer, "mixer-effects-0");
        assert_inside(&mut mixer, "effect-editor");
        assert_inside(&mut mixer, "effect-close");
        click(&mut mixer, "effect-close");
        click(&mut mixer, "mixer-label-0");
        assert_inside(&mut mixer, "mixer-label-menu-0");
        press(&mut mixer, "escape");
        frames(&mut mixer, 2);
    }
}

#[test]
fn the_menu_of_the_patchbay_fits_the_smallest_window_of_the_mixer() {
    let mut rig = open_mixer();
    click(&mut rig.cx, "panel-detach-mixer");
    let mut mixer = rig.panel(PanelKind::Mixer);
    click(&mut mixer, "mixer-tab-patchbay");
    let (width, height) = min_size(PanelKind::Mixer);
    mixer.simulate_resize(size(px(width), px(height)));
    frames(&mut mixer, 3);
    click(&mut mixer, "patchbay");
    // The menu of a node: it lists the most.
    press(&mut mixer, "secondary-a");
    press(&mut mixer, "shift-f10");
    frames(&mut mixer, 3);
    assert_inside(&mut mixer, "patchbay-menu");
}

#[test]
fn a_menu_of_the_scenes_fits_their_smallest_window() {
    let (mut rig, _service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    let (width, height) = min_size(PanelKind::Scenes);
    scenes.simulate_resize(size(px(width), px(height)));
    frames(&mut scenes, 3);
    rig.view.update_in(&mut scenes, |view, _, cx| {
        view.scenes.update(cx, ScenesRail::open_longest_menu);
    });
    frames(&mut scenes, 3);
    assert_inside(&mut scenes, "scene-rail-menu");
}

/// Both lists of sources are reached there: the panel scrolls.
#[test]
fn the_two_source_lists_stay_in_the_smallest_window_of_the_scenes() {
    let (mut rig, _service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    let (width, height) = min_size(PanelKind::Scenes);
    scenes.simulate_resize(size(px(width), px(height)));
    frames(&mut scenes, 3);
    assert_inside(&mut scenes, "sources-panel");
    let lists = scenes.debug_bounds("source-lists").expect("they are drawn");
    assert!(lists.size.height >= px(30.0), "{lists:?}");
    let last = scenes
        .debug_bounds("sources-of-mobile")
        .expect("so is this");
    scenes.simulate_event(gpui::ScrollEvent {
        position: lists.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-2000.0))),
        ..Default::default()
    });
    frames(&mut scenes, 3);
    let after = scenes.debug_bounds("sources-of-mobile").expect("still");
    assert!(after.bottom() <= last.bottom());
    assert!(
        after.bottom() <= lists.bottom() + px(1.0),
        "{after:?} in {lists:?}"
    );
}

#[test]
fn the_display_picker_fits_the_smallest_window_of_the_scenes() {
    let (mut rig, _service) = open_scene_of(SourceKindTag::Display.default_kind());
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    let (width, height) = min_size(PanelKind::Scenes);
    scenes.simulate_resize(size(px(width), px(height)));
    rig.view.update_in(&mut scenes, |view, _, cx| {
        view.scenes
            .update(cx, |rail, cx| rail.choose_area(SOURCE, cx));
    });
    frames(&mut scenes, 3);
    assert_inside(&mut scenes, "display-picker");
}

/// Its smallest size follows the interface scale, as what it shows does.
#[test]
fn a_panel_opens_no_smaller_than_its_smallest_size_at_the_interface_scale() {
    // 420 logical pixels wide when it was last out, enough at 100 %.
    let mut rig = open_with(over(&left_out(&[PanelKind::Mixer])));
    let width = |rig: &Rig| {
        rig.panel(PanelKind::Mixer)
            .update(|window, _| f32::from(window.viewport_size().width))
    };
    assert_eq!(width(&rig), 420.0);
    rig.bring_back(PanelKind::Mixer);
    rig.cx.update(|_, cx| {
        crate::views::shell::display_settings::change(cx, |settings| settings.ui_scale = 125);
    });
    frames(&mut rig.cx, 2);
    click(&mut rig.cx, "panel-detach-mixer");
    assert!(width(&rig) >= 525.0, "{}", width(&rig));
}

/// With the arrows alone, the highlighted entry of a menu longer than its
/// window is seen: the menu scrolls to it, and starts at the top again.
fn assert_keys_scroll(
    cx: &mut VisualTestContext,
    entry: impl Fn(usize) -> String,
    mut open: impl FnMut(&mut VisualTestContext),
) {
    let entry = |index| -> &'static str { Box::leak(entry(index).into_boxed_str()) };
    open(cx);
    frames(cx, 3);
    let last = (0..100)
        .take_while(|index| cx.debug_bounds(entry(*index)).is_some())
        .last()
        .expect("a menu with entries");
    press(cx, "end");
    frames(cx, 3);
    assert_inside(cx, entry(last));
    press(cx, "home");
    frames(cx, 3);
    assert_inside(cx, entry(0));
    press(cx, "end");
    press(cx, "escape");
    frames(cx, 3);
    open(cx);
    frames(cx, 3);
    assert_inside(cx, entry(0));
}

#[test]
fn the_arrows_scroll_a_menu_of_the_scenes() {
    let (mut rig, _service) = open_scene();
    click(&mut rig.cx, "panel-detach-scenes");
    let mut scenes = rig.panel(PanelKind::Scenes);
    let (width, height) = min_size(PanelKind::Scenes);
    scenes.simulate_resize(size(px(width), px(height)));
    frames(&mut scenes, 3);
    let view = rig.view.clone();
    assert_keys_scroll(
        &mut scenes,
        |index| format!("scene-rail-menu-item-{index}"),
        |cx| {
            view.update_in(cx, |view, _, cx| {
                view.scenes.update(cx, ScenesRail::open_longest_menu);
            });
        },
    );
}

#[test]
fn the_arrows_scroll_the_menus_of_the_mixer() {
    let mut rig = open_mixer();
    click(&mut rig.cx, "panel-detach-mixer");
    let mut mixer = rig.panel(PanelKind::Mixer);
    let (width, height) = min_size(PanelKind::Mixer);
    mixer.simulate_resize(size(px(width), px(height)));
    frames(&mut mixer, 3);
    assert_keys_scroll(
        &mut mixer,
        |index| format!("mixer-label-item-{index}"),
        |cx| click(cx, "mixer-label-0"),
    );
    press(&mut mixer, "escape");
    click(&mut mixer, "mixer-tab-patchbay");
    click(&mut mixer, "patchbay");
    press(&mut mixer, "secondary-a");
    assert_keys_scroll(
        &mut mixer,
        |index| format!("patchbay-menu-item-{index}"),
        |cx| press(cx, "shift-f10"),
    );
}
