//! The whole window at each interface scale (TASK.md 11.8, ADR-0161):
//! 80 % to 150 % of the design sizes, saved in the preferences and read
//! when the shell opens, over in-memory services in GPUI's test window
//! (ADR-0040), nothing on screen. At each step, on a 1920 x 1080 window,
//! a 1280 x 720 one and the smallest, 960 x 600, every tab and Settings
//! page is drawn and the parts the tests can see (GPUI debug bounds) stay
//! inside the window, the controls at their design height times the
//! scale. Above 100 % a small window gets the largest scale that leaves
//! the layout its smallest room (`display_settings::fitted_scale`); 1920 x 1080
//! has room for every step.
//!
//! The test platform measures text with GPUI's stand-in text system
//! (0.6 em a character), not DirectWrite: a label that fits here may still
//! be a few pixels longer on screen.

use std::sync::Arc;

use gpui::{px, size, Bounds, Entity, Pixels, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{
    DisplaySettings, PreferencesStore, UI_SCALE_STEPS,
};

use super::{Shell, Tab};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::tokens::{self, control};
use crate::views::settings::SettingsCategory;
use crate::views::title_bar::HEIGHT as TITLE_BAR_HEIGHT;

/// The windows of the check: a 1080p display at 100 %, a 720p one (the
/// smallest display of TASK.md 11.10) and the window's smallest size.
const WINDOWS: [(f32, f32); 3] = [(1920.0, 1080.0), (1280.0, 720.0), (960.0, 600.0)];
/// How far a bound may stray past an edge: GPUI snaps to device pixels.
const SLACK: f32 = 0.5;

/// Debug selectors of shared controls drawn at one height wherever they
/// are, each with that design height: drawn at the scale, they are that
/// height times the scale. The slider is its band and 2 px above and
/// below it.
const CONTROLS: [(&str, f32); 3] = [
    ("segmented-well", control::LG),
    ("segment-selected", control::MD),
    ("slider", control::SM + 4.0),
];

/// The shell in a `width` x `height` window, with `percent` saved as the
/// interface scale, drawn with motion reduced.
fn open(percent: u16, width: f32, height: f32) -> (VisualTestContext, Entity<Shell>) {
    let store = Arc::new(InMemoryPreferencesStore::default());
    store
        .save_display_settings(DisplaySettings {
            ui_scale: percent,
            ..DisplaySettings::DEFAULT
        })
        .expect("a step of the scale");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(&store) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(width), px(height)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    // Entrances drawn at their end: the test reads where things settle.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frames(&mut cx, 3);
    (cx, shell)
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

fn show(
    shell: &Entity<Shell>,
    tab: Tab,
    category: Option<SettingsCategory>,
    cx: &mut VisualTestContext,
) {
    shell.update(cx, |shell, cx| {
        if let Some(category) = category {
            shell
                .settings_view
                .update(cx, |settings, cx| settings.select(category, cx));
        }
        shell.select_tab(tab, cx);
    });
    frames(cx, 3);
}

fn right(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.x + bounds.size.width)
}

fn bottom(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.y + bounds.size.height)
}

fn across(part: Bounds<Pixels>, width: f32) -> bool {
    f32::from(part.origin.x) >= -SLACK && right(part) <= width + SLACK
}

fn inside(part: Bounds<Pixels>, (width, height): (f32, f32)) -> bool {
    across(part, width) && f32::from(part.origin.y) >= -SLACK && bottom(part) <= height + SLACK
}

fn overlap(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let apart_x = right(a).min(right(b)) - f32::from(a.origin.x.max(b.origin.x)) <= SLACK;
    let apart_y = bottom(a).min(bottom(b)) - f32::from(a.origin.y.max(b.origin.y)) <= SLACK;
    !(apart_x || apart_y)
}

/// The controls drawn now sit across the window, below the title bar, at
/// their design height times `scale`. In Settings the page scrolls, so a
/// control may sit below the window's foot; elsewhere it must not.
fn check_controls(
    case: &str,
    window: (f32, f32),
    scale: f32,
    scrolls: bool,
    seen: &mut Vec<&'static str>,
    cx: &mut VisualTestContext,
) {
    let title_foot = 1.0 + TITLE_BAR_HEIGHT * scale;
    for (selector, height) in CONTROLS {
        let Some(part) = cx.debug_bounds(selector) else {
            continue;
        };
        if !seen.contains(&selector) {
            seen.push(selector);
        }
        let fits = if scrolls {
            across(part, window.0) && f32::from(part.origin.y) >= -SLACK
        } else {
            inside(part, window)
        };
        assert!(fits, "{case}: {selector} {part:?} leaves the window");
        let drawn = f32::from(part.size.height);
        let wanted = height * scale;
        assert!(
            (drawn - wanted).abs() <= 1.0,
            "{case}: {selector} is {drawn} px high, not {wanted} at the scale"
        );
        assert!(
            f32::from(part.origin.y) >= title_foot - 1.0,
            "{case}: {selector} {part:?} rides over the title bar"
        );
    }
    let tab = cx
        .debug_bounds("tab-active")
        .unwrap_or_else(|| panic!("{case}: no active tab drawn"));
    assert!(
        bottom(tab) <= title_foot + 1.0,
        "{case}: the tab bar {tab:?} spills out of the title bar"
    );
    assert!(
        across(tab, window.0),
        "{case}: the tab {tab:?} leaves the window"
    );
}

/// The Production tab: the stage, the transport bar, the mixer bar and
/// the rails inside the window and clear of one another.
fn check_production(case: &str, window: (f32, f32), scale: f32, cx: &mut VisualTestContext) {
    let stage = cx
        .debug_bounds("stage-host")
        .unwrap_or_else(|| panic!("{case}: no stage drawn"));
    assert!(
        f32::from(stage.size.width) >= 320.0 && f32::from(stage.size.height) >= 180.0,
        "{case}: the stage shrank to {stage:?}"
    );
    for selector in [
        "stage-host",
        "record",
        "go-live",
        "transport-status",
        "splitter-mixer",
        "splitter-left",
        "splitter-right",
        "layout-menu-button",
    ] {
        if let Some(part) = cx.debug_bounds(selector) {
            assert!(
                inside(part, window),
                "{case}: {selector} {part:?} leaves the window"
            );
            if selector != "stage-host" {
                assert!(!overlap(stage, part), "{case}: the stage covers {selector}");
            }
        }
    }
    let record = cx
        .debug_bounds("record")
        .unwrap_or_else(|| panic!("{case}: Record is not drawn"));
    assert!(
        f32::from(record.size.height) >= control::MIN_TARGET * scale.min(1.0) - SLACK,
        "{case}: Record collapsed to {record:?}"
    );
}

#[test]
fn every_tab_and_settings_page_fits_at_each_interface_scale() {
    let mut seen = Vec::new();
    for percent in UI_SCALE_STEPS {
        for window in WINDOWS {
            let (mut cx, shell) = open(percent, window.0, window.1);
            let case = format!("{percent} % in a {}x{} window", window.0, window.1);
            let scale = super::display_settings::fitted_scale(percent, window);
            if window.0 >= 1920.0 {
                assert!(
                    (scale - f32::from(percent) / 100.0).abs() < 1e-6,
                    "{case}: room for the step itself"
                );
            }
            assert!(
                (tokens::ui_scale() - scale).abs() < 1e-6,
                "{case}: the saved scale is in force, at {}",
                tokens::ui_scale()
            );

            show(&shell, Tab::Production, None, &mut cx);
            let production = format!("{case}, Production");
            check_controls(&production, window, scale, false, &mut seen, &mut cx);
            check_production(&production, window, scale, &mut cx);

            for category in SettingsCategory::ALL {
                show(&shell, Tab::Settings, Some(category), &mut cx);
                let page = format!("{case}, Settings > {}", category.label());
                check_controls(&page, window, scale, true, &mut seen, &mut cx);
            }

            show(&shell, Tab::Library, None, &mut cx);
            let library = format!("{case}, Library");
            check_controls(&library, window, scale, false, &mut seen, &mut cx);

            show(&shell, Tab::Marketplace, None, &mut cx);
            let marketplace = format!("{case}, Marketplace");
            check_controls(&marketplace, window, scale, false, &mut seen, &mut cx);
        }
    }
    tokens::set_ui_scale(100);
    // Every kind of control was drawn somewhere, so none went unchecked.
    for (selector, _) in CONTROLS {
        assert!(seen.contains(&selector), "no page drew {selector}");
    }
}

#[test]
fn a_new_scale_redraws_the_open_window_at_once() {
    let (mut cx, shell) = open(100, 1920.0, 1080.0);
    show(
        &shell,
        Tab::Settings,
        Some(SettingsCategory::Appearance),
        &mut cx,
    );
    let well = |cx: &mut VisualTestContext| {
        f32::from(
            cx.debug_bounds("segmented-well")
                .expect("a segmented control on Appearance")
                .size
                .height,
        )
    };
    assert!((well(&mut cx) - control::LG).abs() <= 0.5);
    for percent in UI_SCALE_STEPS {
        cx.update(|_, cx| {
            super::display_settings::change(cx, |settings| settings.ui_scale = percent);
        });
        frames(&mut cx, 2);
        let scale = f32::from(percent) / 100.0;
        let drawn = well(&mut cx);
        assert!(
            (drawn - control::LG * scale).abs() <= 1.0,
            "{percent} %: the well is {drawn} px high"
        );
    }
    tokens::set_ui_scale(100);
}
