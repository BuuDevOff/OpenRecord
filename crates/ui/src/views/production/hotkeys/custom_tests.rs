//! The rules a changed shortcut meets, and the changes put into GPUI's
//! keymap, checked with keystrokes sent to a headless window
//! (ADR-0160).

// Some helpers serve only the tests that macOS leaves out (its keys differ).
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::sync::Arc;

use gpui::{
    div, prelude::*, px, size, Action, Context, FocusHandle, Keystroke, Render, TestAppContext,
    VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{HotkeyOverrides, PreferencesStore};

use super::custom::{canonical, captured, changeable, Captured, Refusal, ShortcutTable};
use super::keymap;
use crate::locale::{Key, Language};
use crate::services::UiServices;
use crate::views::production::actions::{self, CloseDrawer, ToggleChat, ToggleRecord};

const RECORD: &str = "production::ToggleRecord";
const CHAT: &str = "production::ToggleChat";
const CLOSE: &str = "production::CloseDrawer";
/// No action set off.
const NOTHING: [&str; 0] = [];

fn keys(text: &'static str) -> Keystroke {
    Keystroke::parse(text).expect("a keystroke")
}

fn overrides(pairs: &[(&str, &str)]) -> HotkeyOverrides {
    let mut overrides = HotkeyOverrides::new();
    for (action, keys) in pairs {
        assert!(overrides.set(action, keys), "{action} {keys}");
    }
    overrides
}

#[test]
fn every_binding_of_the_tab_may_be_changed_under_its_page_name() {
    let rows = changeable();
    assert_eq!(rows.len(), actions::bindings().len());
    for (row, binding) in rows.iter().zip(actions::bindings()) {
        assert_eq!(row.id, binding.action().name());
        assert!(row.action.id().starts_with("settings.hotkeys."), "{row:?}");
        assert!(super::custom::parse(&row.default).is_some(), "{row:?}");
    }
    assert_eq!(ToggleRecord.name(), RECORD);
    assert_eq!(ToggleChat.name(), CHAT);
    assert_eq!(CloseDrawer.name(), CLOSE);
    let ids: std::collections::BTreeSet<_> = rows.iter().map(|row| row.id).collect();
    assert_eq!(ids.len(), rows.len(), "one row per action");
}

#[test]
fn keys_are_written_with_their_modifiers_in_one_order() {
    assert_eq!(canonical(&keys("shift-ctrl-r")), "ctrl-shift-r");
    assert_eq!(canonical(&keys("cmd-alt-k")), "alt-cmd-k");
    assert_eq!(canonical(&keys("f9")), "f9");
    assert_eq!(canonical(&keys("ctrl--")), "ctrl--");
}

#[test]
fn recording_waits_for_a_key_and_stops_on_escape_or_tab() {
    let modifier = Keystroke {
        modifiers: gpui::Modifiers::control(),
        key: "control".to_owned(),
        key_char: None,
    };
    assert_eq!(captured(&modifier), Captured::Waiting);
    assert_eq!(captured(&keys("escape")), Captured::Cancel);
    assert_eq!(captured(&keys("tab")), Captured::Leave);
    assert_eq!(captured(&keys("shift-tab")), Captured::Leave);
    assert_eq!(
        captured(&keys("ctrl-alt-r")),
        Captured::Keys("ctrl-alt-r".to_owned())
    );
    // Escape with a modifier is keys like any other, refused later.
    assert_eq!(
        captured(&keys("ctrl-escape")),
        Captured::Keys("ctrl-escape".to_owned())
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn keys_that_would_catch_typing_or_editing_are_refused() {
    let table = ShortcutTable::defaults();
    assert_eq!(table.check(RECORD, "r"), Err(Refusal::NeedsModifier));
    assert_eq!(table.check(RECORD, "shift-r"), Err(Refusal::NeedsModifier));
    assert_eq!(table.check(RECORD, "ctrl-enter"), Err(Refusal::ControlKey));
    assert_eq!(table.check(RECORD, "alt-left"), Err(Refusal::ControlKey));
    assert_eq!(
        table.check(RECORD, "alt-up"),
        Err(Refusal::Taken(Key::HotkeysMoveUp)),
        "the scenes rail has these"
    );
    assert_eq!(table.check(RECORD, "ctrl-tab"), Err(Refusal::ControlKey));
    assert_eq!(table.check(RECORD, "ctrl-c"), Err(Refusal::TextEditing));
    assert_eq!(table.check(RECORD, "ctrl-v"), Err(Refusal::TextEditing));
    assert_eq!(
        table.check(RECORD, "ctrl-shift-v"),
        Ok(()),
        "not a text field key"
    );
    assert_eq!(table.check(RECORD, "cmd-r"), Err(Refusal::SystemKey));
    assert_eq!(table.check(RECORD, "ctrl-a b"), Err(Refusal::Unreadable));
    assert_eq!(
        table.check("production::Unknown", "f9"),
        Err(Refusal::Unreadable)
    );
    assert_eq!(table.check(RECORD, "f9"), Ok(()), "a function key alone");
    assert_eq!(table.check(RECORD, "ctrl-alt-r"), Ok(()));
    assert_eq!(table.check(RECORD, "alt-shift-1"), Ok(()));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn keys_held_by_another_shortcut_are_refused_with_its_name() {
    let table = ShortcutTable::defaults();
    assert_eq!(
        table.check(RECORD, "ctrl-shift-c"),
        Err(Refusal::Taken(Key::HotkeysChat))
    );
    // The scenes rail's undo, in a deeper key context.
    assert_eq!(
        table.check(RECORD, "ctrl-z"),
        Err(Refusal::Taken(Key::HotkeysUndo))
    );
    assert_eq!(
        table.check(RECORD, "shift-f10"),
        Err(Refusal::Taken(Key::HotkeysRowMenu))
    );
    // Its own default is always its own.
    assert_eq!(table.check(RECORD, "ctrl-shift-r"), Ok(()));
    assert_eq!(table.check(CLOSE, "escape"), Ok(()));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_key_freed_by_one_shortcut_may_go_to_another_and_reset_says_who_holds_it() {
    let table = ShortcutTable::defaults();
    let moved = table.with(CHAT, "ctrl-alt-c").expect("free keys");
    let table = ShortcutTable::new(&moved);
    assert_eq!(table.keys(CHAT), Some("ctrl-alt-c"));
    let taken = table
        .with(RECORD, "ctrl-shift-c")
        .expect("freed by the chat");
    let table = ShortcutTable::new(&taken);
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-c"));
    assert!(table.is_changed(RECORD) && table.is_changed(CHAT));
    assert_eq!(table.without(CHAT), Err(Refusal::Taken(Key::HotkeysRecord)));
    let back = table.without(RECORD).expect("its default is free");
    assert_eq!(back.get(RECORD), None);
    assert_eq!(back.get(CHAT), Some("ctrl-alt-c"));
    // Choosing the default keys drops the change.
    let table = ShortcutTable::new(&back);
    assert!(table.with(CHAT, "ctrl-shift-c").unwrap().is_empty());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn saved_changes_that_no_longer_pass_keep_their_defaults() {
    let saved = overrides(&[
        // Taken by the chat's default.
        (RECORD, "ctrl-shift-c"),
        // Not an action of this build.
        ("production::Gone", "f8"),
        // Fine.
        (CLOSE, "f12"),
    ]);
    let table = ShortcutTable::new(&saved);
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-r"));
    assert_eq!(table.keys(CLOSE), Some("f12"));
    assert_eq!(table.overrides(), &overrides(&[(CLOSE, "f12")]));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn saved_changes_load_whatever_order_they_were_made_in() {
    // Recording left its default first, then the chat, an earlier row,
    // took the keys it freed.
    let table = ShortcutTable::defaults();
    let first = table.with(RECORD, "f9").unwrap();
    let then = ShortcutTable::new(&first)
        .with(CHAT, "ctrl-shift-r")
        .unwrap();
    let table = ShortcutTable::new(&then);
    assert_eq!(table.keys(RECORD), Some("f9"));
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-r"));
    assert_eq!(table.overrides(), &then);

    // Two actions may swap keys.
    let swapped = overrides(&[(RECORD, "ctrl-shift-c"), (CHAT, "ctrl-shift-r")]);
    let table = ShortcutTable::new(&swapped);
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-c"));
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-r"));

    // A change left out gives its default back, which can leave out the
    // change that took that default.
    let chained = overrides(&[(CHAT, "ctrl-shift-r"), (RECORD, "ctrl-z")]);
    let table = ShortcutTable::new(&chained);
    assert_eq!(
        table.keys(RECORD),
        Some("ctrl-shift-r"),
        "Ctrl+Z is the rail's"
    );
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-c"));
    assert!(!table.any_changed());
}

/// The GPUI name of the action that lowers the Instant Delay.
#[cfg(not(target_os = "macos"))]
const LOWER: &str = "production::DelayDecrease";

#[test]
fn no_default_takes_the_keys_of_the_notifications_or_of_another_row() {
    let notifications = canonical(&keys(crate::native::notifications::SHORTCUT));
    let rows = changeable();
    for (index, row) in rows.iter().enumerate() {
        assert_ne!(row.default, notifications, "{row:?}");
        assert!(
            rows[index + 1..]
                .iter()
                .all(|other| other.default != row.default),
            "{row:?}"
        );
    }
}

#[test]
fn the_keys_of_the_notifications_are_refused_to_every_action() {
    let table = ShortcutTable::defaults();
    let notifications = crate::native::notifications::SHORTCUT;
    for row in changeable() {
        assert_eq!(
            table.check(row.id, notifications),
            Err(Refusal::Notifications),
            "{row:?}"
        );
    }
    assert_eq!(
        table.check_preset(0, notifications),
        Err(Refusal::Notifications),
        "nor to a delay preset"
    );
    // Saved by an earlier build, on another action: it gets its default
    // back rather than hide the notifications.
    let table = ShortcutTable::new(&overrides(&[(CHAT, notifications)]));
    assert!(!table.any_changed());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_binding_of_the_users_is_kept_when_the_lower_delay_default_moves_onto_it() {
    let table = ShortcutTable::defaults();
    assert_eq!(table.keys(LOWER), Some("ctrl-shift-j"));

    // The user had the chat on Ctrl+Shift+J before it became a default:
    // the chat keeps it, and lowering the delay takes spare keys.
    let table = ShortcutTable::new(&overrides(&[(CHAT, "ctrl-shift-j")]));
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-j"));
    assert_eq!(table.keys(LOWER), Some("ctrl-shift-u"));
    // It holds after a save and a load, and Reset says who has the keys.
    let again = ShortcutTable::new(table.overrides());
    assert_eq!(again.overrides(), table.overrides());
    assert_eq!(table.without(LOWER), Err(Refusal::Taken(Key::HotkeysChat)));

    // Spare keys the user has given away are passed over.
    let table = ShortcutTable::new(&overrides(&[
        (CHAT, "ctrl-shift-j"),
        (RECORD, "ctrl-shift-u"),
    ]));
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-j"));
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-u"));
    assert_eq!(table.keys(LOWER), Some("ctrl-shift-b"));

    // The user's own keys for lowering the delay stay.
    let mine = overrides(&[(LOWER, "f7"), (CHAT, "ctrl-shift-j")]);
    assert_eq!(ShortcutTable::new(&mine).overrides(), &mine);
}

#[test]
fn every_refusal_reads_as_sentences() {
    // macOS calls the Alt key Option.
    let keys = if cfg!(target_os = "macos") {
        "Ctrl+Option+R"
    } else {
        "Ctrl+Alt+R"
    };
    for refusal in [
        Refusal::Unreadable,
        Refusal::ControlKey,
        Refusal::NeedsModifier,
        Refusal::SystemKey,
        Refusal::TextEditing,
        Refusal::Taken(Key::HotkeysChat),
        Refusal::Notifications,
    ] {
        for language in Language::ALL {
            let sentence = refusal.sentence("ctrl-alt-r").said_in(language);
            assert!(sentence.starts_with(&format!("{keys} ")), "{sentence}");
            assert!(sentence.ends_with('.'), "{sentence}");
        }
    }
}

/// A view in the tab's key context that counts the actions it receives.
struct Probe {
    focus: FocusHandle,
    fired: Vec<&'static str>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .key_context(actions::KEY_CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .on_action(cx.listener(|probe, _: &ToggleRecord, _, _| probe.fired.push("record")))
            .on_action(cx.listener(|probe, _: &ToggleChat, _, _| probe.fired.push("chat")))
            .on_action(cx.listener(|probe, _: &CloseDrawer, _, _| probe.fired.push("close")))
    }
}

/// A window whose focus is in the tab's key context, with the tab's
/// shortcuts bound as the preferences `saved` say.
fn probe(saved: &HotkeyOverrides) -> (gpui::Entity<Probe>, VisualTestContext) {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_hotkey_overrides(saved).expect("valid");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: preferences as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.update(keymap::bind);
    let window = app.open_window(size(px(400.0), px(300.0)), |_, cx| Probe {
        focus: cx.focus_handle(),
        fired: Vec::new(),
    });
    let view = window.root(&mut app).expect("the probe");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    let focus = view.read_with(&cx, |probe, _| probe.focus.clone());
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (view, cx)
}

/// What `keystrokes` set off, in order.
fn press(
    view: &gpui::Entity<Probe>,
    cx: &mut VisualTestContext,
    keystrokes: &str,
) -> Vec<&'static str> {
    view.update(cx, |probe, _| probe.fired.clear());
    cx.simulate_keystrokes(keystrokes);
    cx.run_until_parked();
    view.read_with(cx, |probe, _| probe.fired.clone())
}

#[cfg(not(target_os = "macos"))]
#[test]
fn saved_shortcuts_are_bound_at_start_and_the_old_keys_do_nothing() {
    let (view, mut cx) = probe(&overrides(&[(RECORD, "ctrl-alt-r")]));
    assert_eq!(press(&view, &mut cx, "ctrl-alt-r"), ["record"]);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), NOTHING);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-c"), ["chat"], "untouched");
    assert_eq!(press(&view, &mut cx, "escape"), ["close"], "untouched");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn changes_reset_and_reset_all_reach_the_keymap() {
    let (view, mut cx) = probe(&HotkeyOverrides::new());
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), ["record"]);

    // The chat moves away, and recording takes the keys it freed.
    let table = cx.update(|_, cx| keymap::table(cx));
    let moved = table.with(CHAT, "ctrl-alt-c").unwrap();
    let moved = ShortcutTable::new(&moved)
        .with(RECORD, "ctrl-shift-c")
        .unwrap();
    cx.update(|_, cx| keymap::set(cx, &moved));
    assert_eq!(press(&view, &mut cx, "ctrl-shift-c"), ["record"]);
    assert_eq!(press(&view, &mut cx, "ctrl-alt-c"), ["chat"]);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), NOTHING);

    // Recording gets its default back; the chat keeps its change.
    let table = cx.update(|_, cx| keymap::table(cx));
    let reset = table.without(RECORD).unwrap();
    cx.update(|_, cx| keymap::set(cx, &reset));
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), ["record"]);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-c"), NOTHING);
    assert_eq!(press(&view, &mut cx, "ctrl-alt-c"), ["chat"]);

    // Every default back.
    cx.update(|_, cx| keymap::set(cx, &HotkeyOverrides::new()));
    assert_eq!(press(&view, &mut cx, "ctrl-shift-c"), ["chat"]);
    assert_eq!(press(&view, &mut cx, "ctrl-alt-c"), NOTHING);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), ["record"]);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_key_taken_by_an_earlier_row_is_bound_at_start() {
    let (view, mut cx) = probe(&overrides(&[(RECORD, "f9"), (CHAT, "ctrl-shift-r")]));
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), ["chat"]);
    assert_eq!(press(&view, &mut cx, "f9"), ["record"]);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-c"), NOTHING);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn binding_the_defaults_again_keeps_the_changes_on_top() {
    let (view, mut cx) = probe(&overrides(&[(RECORD, "f9")]));
    // A second Production view binds the defaults again as it is made.
    cx.update(|_, cx| keymap::bind(cx));
    assert_eq!(press(&view, &mut cx, "f9"), ["record"]);
    assert_eq!(press(&view, &mut cx, "ctrl-shift-r"), NOTHING);
}

#[test]
fn save_clip_leaves_f8_to_what_the_user_gave_it() {
    const CLIP: &str = "production::SaveClip";
    assert_eq!(ShortcutTable::defaults().keys(CLIP), Some("f8"));
    let table = ShortcutTable::new(&overrides(&[(RECORD, "f8")]));
    assert_eq!(table.keys(RECORD), Some("f8"));
    assert_eq!(table.keys(CLIP), Some("f10"));
    let table = ShortcutTable::new(&overrides(&[(RECORD, "f8"), (CHAT, "f10")]));
    assert_eq!(table.keys(CLIP), Some("f7"));
}
