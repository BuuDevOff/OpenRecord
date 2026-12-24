//! The whole window on four displays at four scales (TASK.md 11.10): the
//! shell, title bar and tab bar included, over in-memory services in
//! GPUI's test window (ADR-0040), nothing on screen. Every tab and every
//! Settings page is drawn at each size, and the parts the tests can see
//! (GPUI debug bounds) must stay inside the window and keep their size.
//! The rail of Settings is checked by clicking down it: every category
//! must be reachable inside the window, even at the smallest one. The
//! keyboard alone walks the whole rail in the smallest window, and a
//! layout saved on a large display opens whole on every smaller one and
//! stays saved as it was.
//!
//! The test platform measures text with GPUI's stand-in text system
//! (0.6 em a character), not DirectWrite: a label that fits here may still
//! be a few pixels longer on screen.

use std::sync::Arc;

use gpui::{
    point, px, size, Bounds, Entity, FocusHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
    Pixels, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemoryWorkspaceStore;
use openrecord_application::ports::workspace::{
    MixerDock, WorkspaceLayout, WorkspaceState, WorkspaceStore, MIXER_MAX, RAIL_MAX,
};

use super::{Shell, Tab};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::tokens::control;
use crate::views::settings::SettingsCategory;
use crate::views::title_bar::HEIGHT as TITLE_BAR_HEIGHT;

/// The displays of TASK.md 11.10: 720p, 1080p, 1440p and 4K.
const DISPLAYS: [(f32, f32); 4] = [
    (1280.0, 720.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3840.0, 2160.0),
];
/// The Windows display scales: 100, 125, 150 and 200 %.
const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
/// The window's smallest size (`app.rs`).
const MIN_WINDOW: (f32, f32) = (960.0, 600.0);
/// Width of each of the three window buttons the title bar draws on
/// Windows (`title_bar.rs`).
const WINDOW_BUTTON_WIDTH: f32 = 46.0;
/// Half the height of a row of the Settings rail (`settings/rail.rs`).
const ROW_STEP: f32 = 16.0;
/// The shell's border, around the title bar too (`shell.rs`).
const BORDER: f32 = 1.0;
/// Where the title bar ends, from the window's top.
const TITLE_BAR_FOOT: f32 = BORDER + TITLE_BAR_HEIGHT;
/// How far a bound may stray past an edge: GPUI snaps to device pixels.
const SLACK: f32 = 0.5;

/// Debug selectors of the shared components drawn anywhere in a tab, each
/// with the smallest height it may have. The last one drawn of each kind
/// is the one checked.
const CONTROLS: [(&str, f32); 7] = [
    ("tab-active", control::MIN_TARGET),
    ("segmented-well", control::MIN_TARGET),
    ("segment-selected", control::MIN_TARGET),
    ("slider", control::MIN_TARGET),
    ("text-input-field", control::MIN_TARGET),
    ("icon-button", control::MIN_TARGET),
    ("toggle-knob", 0.0),
];

/// The window the app opens on a display of `physical` pixels at
/// `scale`: the display's size in logical pixels, never below the
/// window's smallest size.
fn window_on(physical: (f32, f32), scale: f32) -> (f32, f32) {
    (
        (physical.0 / scale).max(MIN_WINDOW.0),
        (physical.1 / scale).max(MIN_WINDOW.1),
    )
}

fn open(width: f32, height: f32, scale: f32) -> (VisualTestContext, Entity<Shell>) {
    open_over(UiServices::in_memory(), width, height, scale)
}

/// The shell over `services`, `width` x `height` at `scale`, drawn.
fn open_over(
    services: UiServices,
    width: f32,
    height: f32,
    scale: f32,
) -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    let window = app.open_window(size(px(width), px(height)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.simulate_scale_factor_change(scale);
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

/// Show `tab`, on `category` for Settings, and draw it.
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

/// The shared controls drawn now sit across the window, below the title
/// bar, and keep their height. In Settings the page scrolls, so a control
/// may sit below the window's foot; elsewhere it must not. Each selector
/// found is added to `seen`.
fn check_controls(
    case: &str,
    window: (f32, f32),
    scrolls: bool,
    seen: &mut Vec<&'static str>,
    cx: &mut VisualTestContext,
) {
    for (selector, least) in CONTROLS {
        let Some(part) = cx.debug_bounds(selector) else {
            continue;
        };
        if !seen.contains(&selector) {
            seen.push(selector);
        }
        let fits = if scrolls || selector == "tab-active" {
            across(part, window.0) && f32::from(part.origin.y) >= -SLACK
        } else {
            inside(part, window)
        };
        assert!(fits, "{case}: {selector} {part:?} leaves the window");
        assert!(
            f32::from(part.size.height) >= least - SLACK && f32::from(part.size.width) > 0.0,
            "{case}: {selector} collapsed to {part:?}"
        );
        if selector != "tab-active" {
            assert!(
                f32::from(part.origin.y) >= TITLE_BAR_FOOT - SLACK,
                "{case}: {selector} {part:?} rides over the title bar"
            );
        }
    }
    let tab = cx
        .debug_bounds("tab-active")
        .unwrap_or_else(|| panic!("{case}: no active tab drawn"));
    assert!(
        bottom(tab) <= TITLE_BAR_FOOT + SLACK,
        "{case}: the tab bar {tab:?} spills out of the title bar"
    );
    if cfg!(target_os = "windows") {
        // The window buttons follow the tabs at the right of the bar.
        let room = window.0 - BORDER - 3.0 * WINDOW_BUTTON_WIDTH;
        assert!(
            right(tab) <= room + SLACK,
            "{case}: the active tab {tab:?} runs under the window buttons"
        );
    }
}

/// The Production tab: the stage, the transport bar, the mixer bar and
/// the rails inside the window and clear of one another.
fn check_production(case: &str, window: (f32, f32), cx: &mut VisualTestContext) {
    let stage = cx
        .debug_bounds("stage-host")
        .unwrap_or_else(|| panic!("{case}: no stage drawn"));
    assert!(
        f32::from(stage.size.width) >= 320.0 && f32::from(stage.size.height) >= 180.0,
        "{case}: the stage shrank to {stage:?}"
    );
    assert!(
        f32::from(stage.origin.y) >= TITLE_BAR_FOOT - SLACK,
        "{case}: the stage {stage:?} rides over the title bar"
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
        f32::from(record.size.height) >= control::MIN_TARGET - SLACK,
        "{case}: Record collapsed to {record:?}"
    );
}

fn overlap(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let apart_x = right(a).min(right(b)) - f32::from(a.origin.x.max(b.origin.x)) <= SLACK;
    let apart_y = bottom(a).min(bottom(b)) - f32::from(a.origin.y.max(b.origin.y)) <= SLACK;
    !(apart_x || apart_y)
}

/// The category a click at `y` on the rail of Settings picks, if any.
/// The click is made twice when needed, from two selected categories, so
/// that a click on the selected row is told from a click beside the rail.
fn category_at(
    shell: &Entity<Shell>,
    y: f32,
    cx: &mut VisualTestContext,
) -> Option<SettingsCategory> {
    // Inside the rail: past the shell's border and padding.
    const X: f32 = 100.0;
    let from = |before: SettingsCategory, cx: &mut VisualTestContext| {
        shell.update(cx, |shell, cx| {
            shell
                .settings_view
                .update(cx, |settings, cx| settings.select(before, cx));
        });
        frames(cx, 1);
        cx.simulate_click(point(px(X), px(y)), Modifiers::none());
        frames(cx, 1);
        shell.read_with(cx, |shell, cx| shell.settings_view.read(cx).category())
    };
    let first = from(SettingsCategory::LAST, cx);
    if first != SettingsCategory::LAST {
        return Some(first);
    }
    let second = from(SettingsCategory::FIRST, cx);
    (second == SettingsCategory::LAST).then_some(second)
}

#[test]
fn every_tab_and_settings_page_fits_four_displays_at_four_scales() {
    let mut seen = Vec::new();
    for display in DISPLAYS {
        for scale in SCALES {
            let window = window_on(display, scale);
            let (mut cx, shell) = open(window.0, window.1, scale);
            let case = format!(
                "{}x{} at {} % ({}x{} window)",
                display.0,
                display.1,
                scale * 100.0,
                window.0,
                window.1
            );
            assert_eq!(cx.update(|window, _| window.scale_factor()), scale);
            let viewport = cx.update(|window, _| window.viewport_size());
            assert_eq!(viewport, size(px(window.0), px(window.1)), "{case}");

            show(&shell, Tab::Production, None, &mut cx);
            check_controls(
                &format!("{case}, Production"),
                window,
                false,
                &mut seen,
                &mut cx,
            );
            check_production(&format!("{case}, Production"), window, &mut cx);

            for category in SettingsCategory::ALL {
                show(&shell, Tab::Settings, Some(category), &mut cx);
                let page = format!("{case}, Settings > {}", category.label());
                check_controls(&page, window, true, &mut seen, &mut cx);
                assert_eq!(
                    cx.debug_bounds("stage-host"),
                    None,
                    "{page}: Production still drawn"
                );
            }

            show(&shell, Tab::Library, None, &mut cx);
            check_controls(
                &format!("{case}, Library"),
                window,
                false,
                &mut seen,
                &mut cx,
            );

            show(&shell, Tab::Marketplace, None, &mut cx);
            check_controls(
                &format!("{case}, Marketplace"),
                window,
                false,
                &mut seen,
                &mut cx,
            );
        }
    }
    // Every kind of control was drawn somewhere, so none went unchecked.
    for (selector, _) in CONTROLS {
        assert!(seen.contains(&selector), "no page drew {selector}");
    }
}

#[test]
fn every_settings_category_can_be_clicked_inside_the_window_at_each_size() {
    for window in window_sizes() {
        let (mut cx, shell) = open(window.0, window.1, 1.0);
        show(
            &shell,
            Tab::Settings,
            Some(SettingsCategory::FIRST),
            &mut cx,
        );
        let case = format!("{}x{} window", window.0, window.1);
        // Down the rail, half a row at a time, from the title bar to the
        // foot of the window: each row is hit, in rail order.
        let mut rows: Vec<SettingsCategory> = Vec::new();
        let mut y = TITLE_BAR_FOOT + ROW_STEP / 2.0;
        while y < window.1 - 1.0 {
            match category_at(&shell, y, &mut cx) {
                Some(category) if rows.last() != Some(&category) => rows.push(category),
                // Past the last row: nothing more to find.
                None if rows.last() == Some(&SettingsCategory::LAST) => break,
                _ => {}
            }
            y += ROW_STEP;
        }
        assert_eq!(
            rows,
            SettingsCategory::ALL,
            "{case}: clicking down the rail reached {rows:?}"
        );
    }
}

/// The window sizes of [`DISPLAYS`] at [`SCALES`], each once.
fn window_sizes() -> Vec<(f32, f32)> {
    let mut sizes: Vec<(f32, f32)> = Vec::new();
    for display in DISPLAYS {
        for scale in SCALES {
            let window = window_on(display, scale);
            if !sizes.contains(&window) {
                sizes.push(window);
            }
        }
    }
    sizes
}

#[test]
fn a_layout_saved_on_a_large_display_opens_whole_on_every_smaller_one_and_is_kept() {
    // The widest rails and the tallest mixer the store accepts, as a 4K
    // display allows, in either dock.
    for dock in [MixerDock::Bottom, MixerDock::Right] {
        let saved = WorkspaceState {
            layout: WorkspaceLayout {
                left_rail: RAIL_MAX,
                right_rail: RAIL_MAX,
                mixer: MIXER_MAX,
                mixer_dock: dock,
                ..WorkspaceLayout::DEFAULT
            },
            ..WorkspaceState::default()
        };
        for window in window_sizes() {
            let store = Arc::new(InMemoryWorkspaceStore::with(saved.clone()));
            let services = UiServices {
                workspace: Arc::clone(&store) as Arc<dyn WorkspaceStore>,
                ..UiServices::in_memory()
            };
            let (mut cx, shell) = open_over(services, window.0, window.1, 1.0);
            let case = format!("{dock:?} dock, {}x{} window", window.0, window.1);
            show(&shell, Tab::Production, None, &mut cx);
            check_production(&case, window, &mut cx);
            let stage = cx.debug_bounds("stage-host").expect("the stage is drawn");
            if let Some(mixer) = cx.debug_bounds("splitter-mixer") {
                if dock == MixerDock::Bottom {
                    assert!(
                        f32::from(mixer.origin.y) >= bottom(stage) - SLACK,
                        "{case}: the mixer bar is not under the stage"
                    );
                }
            }
            // The room the window gives is used, not saved: the store keeps
            // the layout asked for, ready for the large display again.
            frames(&mut cx, 30);
            assert_eq!(store.saves(), 0, "{case}: opening wrote the layout");
            assert_eq!(store.load().unwrap().layout, saved.layout, "{case}");
        }
    }
}

/// Press and release `key`, as a keyboard does, then draw.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frames(cx, 1);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

fn category(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> SettingsCategory {
    shell.read_with(cx, |shell, cx| shell.settings_view.read(cx).category())
}

#[test]
fn the_keyboard_opens_settings_and_walks_the_whole_rail_in_the_smallest_window() {
    let (mut cx, shell) = open(MIN_WINDOW.0, MIN_WINDOW.1, 1.5);
    let bar = shell.read_with(&cx, |shell, _| shell.tabs_focus.clone());
    cx.update(|window, cx| window.focus(&bar, cx));
    frames(&mut cx, 1);
    // The tab bar: Right past Library, then Enter opens Settings.
    press(&mut cx, "right");
    press(&mut cx, "right");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Settings);
    // Tab past the search field to the rail, then Down through every
    // category: each page is drawn, and the tab bar stays where it was.
    press(&mut cx, "tab");
    press(&mut cx, "tab");
    let rail = focused(&mut cx).expect("the rail has the focus");
    assert_ne!(rail, bar);
    let tab = cx.debug_bounds("tab-active").expect("the tab bar is drawn");
    for expected in SettingsCategory::ALL.into_iter().skip(1) {
        press(&mut cx, "down");
        assert_eq!(category(&shell, &mut cx), expected);
        assert_eq!(focused(&mut cx).as_ref(), Some(&rail), "{expected:?}");
        assert_eq!(cx.debug_bounds("tab-active"), Some(tab), "{expected:?}");
        check_controls(
            &format!("Settings > {}", expected.label()),
            MIN_WINDOW,
            true,
            &mut Vec::new(),
            &mut cx,
        );
    }
    // Down at the end stays; Home and End jump; Up at the top stays.
    press(&mut cx, "down");
    assert_eq!(category(&shell, &mut cx), SettingsCategory::LAST);
    press(&mut cx, "home");
    assert_eq!(category(&shell, &mut cx), SettingsCategory::FIRST);
    press(&mut cx, "up");
    assert_eq!(category(&shell, &mut cx), SettingsCategory::FIRST);
    press(&mut cx, "end");
    assert_eq!(category(&shell, &mut cx), SettingsCategory::LAST);
    press(&mut cx, "up");
    assert_eq!(category(&shell, &mut cx), SettingsCategory::LAST.prev());
    // Shift+Tab goes back past the search field to the tab bar; Left
    // past Library then Enter, Production.
    press(&mut cx, "shift-tab");
    press(&mut cx, "shift-tab");
    assert_eq!(focused(&mut cx), Some(bar));
    press(&mut cx, "left");
    press(&mut cx, "left");
    press(&mut cx, "enter");
    assert_eq!(shell.read_with(&cx, |shell, _| shell.tab), Tab::Production);
    assert!(cx.debug_bounds("stage-host").is_some());
}

/// The bounds of the selected option of the last segmented control drawn.
fn selected_option(cx: &mut VisualTestContext, case: &str) -> Bounds<Pixels> {
    cx.debug_bounds("segment-selected")
        .unwrap_or_else(|| panic!("{case}: no option selected"))
}

fn within(part: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    f32::from(part.origin.x) >= f32::from(outer.origin.x) - SLACK
        && right(part) <= right(outer) + SLACK
        && f32::from(part.origin.y) >= f32::from(outer.origin.y) - SLACK
        && bottom(part) <= bottom(outer) + SLACK
}

#[test]
fn the_platform_filter_wraps_inside_the_picker_in_the_smallest_window() {
    // The smallest window at every scale, and 1080p, where the seven
    // labels are still wider than the widest page.
    let mut cases: Vec<((f32, f32), f32)> = SCALES.iter().map(|&s| (MIN_WINDOW, s)).collect();
    cases.push(((1920.0, 1080.0), 1.0));
    for (window, scale) in cases {
        let case = format!("{}x{} at {} %", window.0, window.1, scale * 100.0);
        let (mut cx, shell) = open(window.0, window.1, scale);
        show(
            &shell,
            Tab::Settings,
            Some(SettingsCategory::Destinations),
            &mut cx,
        );
        // By keyboard: the tab bar, Tab to the search field, to the rail,
        // to Add destination, Enter opens the picker on its search; Tab to
        // the filter.
        let bar = shell.read_with(&cx, |shell, _| shell.tabs_focus.clone());
        cx.update(|window, cx| window.focus(&bar, cx));
        frames(&mut cx, 1);
        press(&mut cx, "tab");
        press(&mut cx, "tab");
        press(&mut cx, "tab");
        press(&mut cx, "enter");
        let panel = cx
            .debug_bounds("platform-picker")
            .unwrap_or_else(|| panic!("{case}: Enter did not open the picker"));
        press(&mut cx, "tab");
        assert!(
            right(panel) <= window.0 + SLACK && f32::from(panel.origin.x) >= -SLACK,
            "{case}: the picker {panel:?} leaves the window"
        );
        let well = cx
            .debug_bounds("segmented-well")
            .unwrap_or_else(|| panic!("{case}: no platform filter drawn"));
        assert!(
            within(well, panel),
            "{case}: the filter {well:?} runs out of the picker {panel:?}"
        );
        assert!(
            f32::from(well.size.height) >= control::LG - SLACK,
            "{case}: the filter collapsed to {well:?}"
        );

        // Right from the first option to the last: every option, on
        // whichever row it wrapped to, lies inside the filter.
        press(&mut cx, "home");
        let first = selected_option(&mut cx, &case);
        let mut options = vec![first];
        loop {
            press(&mut cx, "right");
            let now = selected_option(&mut cx, &case);
            if Some(&now) == options.last() {
                break;
            }
            assert!(options.len() < 16, "{case}: Right never stops");
            options.push(now);
        }
        // "All" and at least the six categories of the real catalog.
        assert!(
            options.len() >= 7,
            "{case}: Right visited {} options; the filter has no focus",
            options.len()
        );
        let well = cx.debug_bounds("segmented-well").expect("the filter");
        for (index, option) in options.iter().enumerate() {
            assert!(
                within(*option, well),
                "{case}: option {index} {option:?} runs out of the filter {well:?}"
            );
            assert!(
                f32::from(option.size.height) >= control::MIN_TARGET - SLACK,
                "{case}: option {index} collapsed to {option:?}"
            );
        }
        if window == MIN_WINDOW {
            // At least one option starts a row below the first.
            let wrapped = options
                .iter()
                .any(|option| f32::from(option.origin.y - first.origin.y) > SLACK);
            assert!(wrapped, "{case}: the filter did not wrap");
        }
        // End and Home reach the last and the first again.
        press(&mut cx, "end");
        assert_eq!(selected_option(&mut cx, &case), options[options.len() - 1]);
        press(&mut cx, "home");
        assert_eq!(selected_option(&mut cx, &case), first, "{case}");
    }
}
