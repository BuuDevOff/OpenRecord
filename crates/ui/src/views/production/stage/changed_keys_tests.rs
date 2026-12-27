//! The keys of the scenes rail and the preview once the user changed them
//! on the Hotkeys page (ADR-0345), in the whole Production tab: the new
//! ones act, the old ones do nothing, and the menus name the new ones.

// macOS has other default keys.
#![cfg(not(target_os = "macos"))]

use gpui::{Modifiers, VisualTestContext};
use openrecord_application::ports::preferences::HotkeyOverrides;

use super::super::hotkeys::{
    part_keys, part_keys_of, set_shortcuts, NamedKeys, DUPLICATE, INSPECT,
};
use super::super::scenes::keys::{FIT_KEYS, UNDO_KEYS};
use super::super::transform::EDIT_KEYS;
use super::arrange_tests::{frames, open, open_with, tap, FIRST, SECOND};

const LEFT: &str = "preview_stage::NudgeLeft";
const FIT: &str = "scene_rail::FitToCanvas";
const UNDO: &str = "scene_rail::Undo";
const RENAME: &str = "scene_rail::Rename";
const EDIT: &str = "transform_editor::EditTransform";

/// Bind `pairs` as the page does once they are saved.
fn change(cx: &mut VisualTestContext, pairs: &[(&str, &str)]) {
    let mut overrides = HotkeyOverrides::new();
    for (action, keys) in pairs {
        assert!(overrides.set(action, keys), "{action} {keys}");
    }
    cx.update(|_, cx| set_shortcuts(cx, &overrides));
    frames(cx, 1);
}

#[test]
fn the_preview_moves_and_undoes_with_the_keys_the_user_chose() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();
    change(
        &mut opened.cx,
        &[(LEFT, "ctrl-left"), (FIT, "f7"), (UNDO, "f8")],
    );

    tap(&mut opened.cx, "left");
    assert_eq!(opened.position(FIRST), (100.0, 100.0), "the old key");
    tap(&mut opened.cx, "ctrl-left");
    assert_eq!(opened.position(FIRST), (99.0, 100.0), "the new key");
    tap(&mut opened.cx, "right");
    assert_eq!(opened.position(FIRST), (100.0, 100.0), "untouched");

    tap(&mut opened.cx, FIT_KEYS[0]);
    assert!(opened.transform(FIRST).bounds.is_none(), "the old key");
    tap(&mut opened.cx, "f7");
    assert!(opened.transform(FIRST).bounds.is_some(), "the new key");

    assert_eq!(opened.service.undo_depth(), 3);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.service.undo_depth(), 3, "the old key");
    tap(&mut opened.cx, "f8");
    assert_eq!(opened.service.undo_depth(), 2, "the new key");

    // Every default back.
    change(&mut opened.cx, &[]);
    tap(&mut opened.cx, "ctrl-left");
    tap(&mut opened.cx, "f8");
    assert_eq!(opened.service.undo_depth(), 2);
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.service.undo_depth(), 1);
    assert_eq!(opened.position(FIRST), (99.0, 100.0), "one step undone");
    tap(&mut opened.cx, "left");
    assert_eq!(opened.position(FIRST), (98.0, 100.0));
    assert_eq!(opened.service.undo_depth(), 2);
}

/// The keys of the last session work from the start of the next one: the
/// keymap is made from the saved ones, and so is what the tab hears itself.
#[test]
fn the_keys_chosen_before_a_restart_work_after_it() {
    let mut saved = HotkeyOverrides::new();
    for (action, keys) in [
        (LEFT, "ctrl-left"),
        (UNDO, "f8"),
        (EDIT, "f7"),
        (INSPECT, "f6"),
    ] {
        assert!(saved.set(action, keys));
    }
    let mut opened = open_with(&saved);
    opened.select(&[FIRST]);
    opened.focus_stage();

    tap(&mut opened.cx, "left");
    assert_eq!(opened.position(FIRST), (100.0, 100.0), "the old key");
    tap(&mut opened.cx, "ctrl-left");
    assert_eq!(opened.position(FIRST), (99.0, 100.0));
    tap(&mut opened.cx, UNDO_KEYS[0]);
    assert_eq!(opened.service.undo_depth(), 1, "the old key");
    tap(&mut opened.cx, "f8");
    assert_eq!(opened.service.undo_depth(), 0);

    let view = opened.view.clone();
    let editing = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| view.transform.read(cx).is_open())
    };
    tap(&mut opened.cx, EDIT_KEYS[0]);
    assert!(!editing(&opened.cx), "the old key");
    tap(&mut opened.cx, "f7");
    assert!(editing(&opened.cx));
    tap(&mut opened.cx, "f7");
    assert!(!editing(&opened.cx));

    let inspecting = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| view.inspector.read(cx).target().is_some())
    };
    opened.focus_stage();
    tap(&mut opened.cx, "alt-enter");
    assert!(!inspecting(&opened.cx), "the old key");
    tap(&mut opened.cx, "f6");
    assert!(inspecting(&opened.cx));
}

#[test]
fn the_sources_list_uses_the_keys_the_user_chose_and_a_freed_one_goes_elsewhere() {
    let mut opened = open();
    // Rename moves away, and hands its key to Fit.
    change(&mut opened.cx, &[(RENAME, "f9"), (FIT, "f2")]);
    let row: &'static str = Box::leak(format!("source-row-{}", SECOND.get()).into_boxed_str());
    let at = opened.cx.debug_bounds(row).expect("the row").center();
    opened.cx.simulate_click(at, Modifiers::none());
    frames(&mut opened.cx, 2);

    tap(&mut opened.cx, "f2");
    assert!(opened.transform(SECOND).bounds.is_some(), "F2 fits");
    let list = opened.cx.update(|window, cx| window.focused(cx));
    tap(&mut opened.cx, "f9");
    let field = opened.cx.update(|window, cx| window.focused(cx));
    assert_ne!(field, list, "F9 opens the name field");
}

#[test]
fn the_transform_editor_opens_and_undoes_with_the_keys_the_user_chose() {
    let mut opened = open();
    opened.select(&[FIRST]);
    opened.focus_stage();
    change(&mut opened.cx, &[(EDIT, "f6"), (UNDO, "f8")]);
    tap(&mut opened.cx, "right");
    assert_eq!(opened.service.undo_depth(), 1);

    tap(&mut opened.cx, EDIT_KEYS[0]);
    assert!(
        opened.cx.debug_bounds("transform-close").is_none(),
        "the old key"
    );
    tap(&mut opened.cx, "f6");
    frames(&mut opened.cx, 2);
    assert!(
        opened.cx.debug_bounds("transform-close").is_some(),
        "the new key"
    );
    // The focus is in the editor, whose own undo follows the same change.
    tap(&mut opened.cx, "f8");
    assert_eq!(opened.service.undo_depth(), 0);
}

#[test]
fn the_menus_name_the_keys_as_they_are_now() {
    let mut opened = open();
    let named = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| (part_keys(FIT_KEYS, cx), part_keys_of(DUPLICATE(), cx)))
    };
    let keys = |label: &str, aria: &str| {
        Some(NamedKeys {
            label: label.to_owned(),
            aria: aria.to_owned(),
        })
    };
    let (fit, duplicate) = named(&mut opened.cx);
    assert_eq!(fit.expect("a key").label, "Ctrl+F");
    // Windows gives Duplicate no keys.
    let default = if cfg!(windows) {
        None
    } else {
        keys("Ctrl+U", "Control+U")
    };
    assert_eq!(duplicate, default);

    change(&mut opened.cx, &[(FIT, "f7"), (DUPLICATE(), "ctrl-alt-d")]);
    let (fit, duplicate) = named(&mut opened.cx);
    assert_eq!(fit, keys("F7", "F7"));
    assert_eq!(duplicate, keys("Ctrl+Alt+D", "Control+Alt+D"));
}
