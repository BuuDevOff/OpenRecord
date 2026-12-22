//! The shell as a screen reader meets it (TASK.md 3, 11.3b): with a
//! screen reader attached to GPUI's test window, Tab walks every stop of
//! the Production tab and of every Settings page, and each stop must be
//! a node of the accessibility tree with a control's role, a name and
//! the value its role announces. Every node that can be pressed or
//! focused, Tab stop or not, is held to the same rule. The shell is
//! driven from the keyboard alone, as its user would; nothing is on
//! screen and the services are in memory.

use gpui::{px, size, TestAppContext, VisualTestContext};

use super::a11y_audit::{frame, press, tree, walk_tab_stops};
use super::settings::SettingsCategory;
use super::Shell;
use crate::services::UiServices;
use crate::theme::ThemeSettings;

/// More presses than any tab has stops.
const MOST_STOPS: usize = 400;

/// The shell at 1440 x 900 over in-memory services, with a screen reader
/// attached.
fn open() -> VisualTestContext {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    for _ in 0..10 {
        frame(&mut cx);
    }
    cx
}

/// Press Tab until the focus is on the element whose id is `element`.
fn tab_to(cx: &mut VisualTestContext, element: &str) {
    if cx.update(|window, cx| window.focused(cx)).is_none() {
        cx.update(gpui::Window::focus_next);
        frame(cx);
    }
    for _ in 0..MOST_STOPS {
        if tree(cx)
            .focused()
            .is_some_and(|node| node.element.contains(element))
        {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reaches {element}");
}

/// The tab bar's element id.
const TAB_BAR: &str = "\"tab-bar\"";
/// The Settings category rail's element id.
const RAIL: &str = "\"settings-rail\"";

/// The tab bar's tabs, by name, and the one selected.
fn tabs(cx: &mut VisualTestContext) -> Vec<String> {
    tree(cx)
        .nodes
        .iter()
        .filter(|node| node.role == "Tab" && node.element.contains("\"tab\""))
        .filter_map(|node| node.name().map(str::to_owned))
        .collect()
}

#[test]
fn every_stop_of_production_has_a_role_and_a_name() {
    let mut cx = open();
    tab_to(&mut cx, TAB_BAR);
    let walk = walk_tab_stops(&mut cx, "Production");
    println!("Production: {} stops {:?}", walk.stops.len(), walk.stops);
    let mut problems = walk.problems;
    problems.extend(
        tree(&mut cx)
            .unnamed_controls()
            .into_iter()
            .map(|problem| format!("Production: {problem}")),
    );
    assert!(walk.stops.len() >= 16, "only {} stops", walk.stops.len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_stop_of_every_settings_page_has_a_role_and_a_name() {
    let mut cx = open();
    tab_to(&mut cx, TAB_BAR);
    // Right then Enter opens Settings, on its first category.
    press(&mut cx, "right");
    press(&mut cx, "enter");
    let mut problems = Vec::new();
    for (index, category) in SettingsCategory::ALL.into_iter().enumerate() {
        if index > 0 {
            // Down on the category rail opens the next page.
            tab_to(&mut cx, RAIL);
            press(&mut cx, "down");
        }
        for _ in 0..4 {
            frame(&mut cx);
        }
        let place = format!("Settings > {}", category.label());
        let walk = walk_tab_stops(&mut cx, &place);
        println!("{place}: {} stops {:?}", walk.stops.len(), walk.stops);
        // The tab bar and the category rail at least.
        assert!(walk.stops.len() >= 2, "{place}: {} stops", walk.stops.len());
        problems.extend(walk.problems);
        problems.extend(
            tree(&mut cx)
                .unnamed_controls()
                .into_iter()
                .map(|problem| format!("{place}: {problem}")),
        );
    }
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn the_tab_bar_is_a_named_list_of_three_named_tabs() {
    let mut cx = open();
    tab_to(&mut cx, TAB_BAR);
    let bar = tree(&mut cx)
        .focused()
        .cloned()
        .expect("the tab bar is a node");
    assert_eq!(
        (bar.role.as_str(), bar.name()),
        ("TabList", Some("Sections"))
    );
    assert_eq!(tabs(&mut cx), ["Production", "Settings", "Marketplace"]);
}
