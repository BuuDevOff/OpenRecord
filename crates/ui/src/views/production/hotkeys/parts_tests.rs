//! The shortcuts of the scenes rail and the preview in the table the
//! Hotkeys page changes (ADR-0345): every binding has a row, and the rules
//! a change of one meets.

use std::collections::BTreeSet;

use openrecord_application::ports::preferences::HotkeyOverrides;

use super::custom::{parse, Refusal, ShortcutTable};
use super::parts::{all, listed, Part, DUPLICATE};
use crate::locale::{shortcut_label, Key};
use crate::views::production::scenes::keys as rail;
use crate::views::production::stage::keys as stage;

#[cfg(not(target_os = "macos"))]
const RENAME: &str = "scene_rail::Rename";
#[cfg(not(target_os = "macos"))]
const REMOVE: &str = "scene_rail::Remove";
#[cfg(not(target_os = "macos"))]
const UNDO: &str = "scene_rail::Undo";
#[cfg(not(target_os = "macos"))]
const REDO: &str = "scene_rail::Redo";
#[cfg(not(target_os = "macos"))]
const LEFT: &str = "preview_stage::NudgeLeft";
#[cfg(not(target_os = "macos"))]
const RECORD: &str = "production::ToggleRecord";

#[cfg(not(target_os = "macos"))]
fn overrides(pairs: &[(&str, &str)]) -> HotkeyOverrides {
    let mut overrides = HotkeyOverrides::new();
    for (action, keys) in pairs {
        assert!(overrides.set(action, keys), "{action} {keys}");
    }
    overrides
}

#[test]
fn every_key_of_the_rail_and_the_preview_has_a_row_that_reads_it() {
    let table = ShortcutTable::defaults();
    for (part, bindings) in [
        (Part::Scenes, rail::bindings()),
        (Part::Preview, stage::bindings()),
    ] {
        let read: BTreeSet<String> = table
            .rows_of(part)
            .flat_map(|(_, row)| row.defaults())
            .map(shortcut_label)
            .chain(listed(part, &table).into_iter().flat_map(|row| row.keys))
            .collect();
        for binding in bindings {
            let stroke = binding.keystrokes()[0].inner();
            let held = [
                (stroke.modifiers.control, "ctrl-"),
                (stroke.modifiers.alt, "alt-"),
                (stroke.modifiers.shift, "shift-"),
                (stroke.modifiers.platform, "cmd-"),
            ];
            let held = held.iter().filter(|held| held.0).map(|held| held.1);
            let keys: String = held.chain([stroke.key.as_str()]).collect();
            assert!(read.contains(&shortcut_label(&keys)), "{part:?} {keys}");
        }
    }
}

#[test]
fn the_defaults_parse_and_no_two_shortcuts_share_one() {
    let table = ShortcutTable::defaults();
    let mut seen = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for part in [Part::Tab, Part::Scenes, Part::Preview] {
        for (_, row) in table.rows_of(part) {
            assert!(ids.insert(row.id), "{row:?}");
            for keys in row.defaults() {
                assert!(parse(keys).is_some(), "{row:?}");
                assert!(seen.insert(keys.to_owned()), "{row:?}");
                assert_eq!(table.check(row.id, keys), Ok(()), "{row:?}");
            }
        }
    }
    assert_eq!(all().len(), 22);
    #[cfg(not(target_os = "macos"))]
    assert!(table.all_keys(DUPLICATE()).is_empty(), "it has none here");
    #[cfg(target_os = "macos")]
    assert!(!table.all_keys(DUPLICATE()).is_empty());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_conflict_names_the_action_whatever_its_part() {
    let table = ShortcutTable::defaults();
    assert_eq!(
        table.check(RENAME, "ctrl-shift-r"),
        Err(Refusal::Taken(Key::HotkeysRecord)),
        "the rail does not hide a key of the tab"
    );
    assert_eq!(
        table.check(RECORD, "f2"),
        Err(Refusal::Taken(Key::HotkeysRename))
    );
    assert_eq!(
        table.check(RECORD, "ctrl-shift-z"),
        Err(Refusal::Taken(Key::HotkeysRedo)),
        "the second key of Redo is taken too"
    );
    assert_eq!(
        table.check(LEFT, "alt-up"),
        Err(Refusal::Taken(Key::HotkeysMoveUp))
    );
    assert_eq!(
        table.check_preset(0, "ctrl-e"),
        Err(Refusal::Taken(Key::HotkeysEditTransform)),
        "nor may a delay preset have them"
    );

    // Once Rename has moved, its old key is free, for any part.
    let table = ShortcutTable::new(&overrides(&[(RENAME, "f9")]));
    assert_eq!(table.keys(RENAME), Some("f9"));
    assert_eq!(table.check(RECORD, "f2"), Ok(()));
    assert_eq!(
        table.check(RECORD, "f9"),
        Err(Refusal::Taken(Key::HotkeysRename))
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn keys_that_move_or_delete_may_be_given_away_from_text_fields_only() {
    let table = ShortcutTable::defaults();
    assert_eq!(table.check(REMOVE, "backspace"), Ok(()));
    assert_eq!(table.check(LEFT, "ctrl-left"), Ok(()));
    assert_eq!(table.check(RENAME, "home"), Err(Refusal::MovesInLists));
    assert_eq!(
        table.check(REMOVE, "shift-end"),
        Err(Refusal::MovesInLists),
        "it selects in the lists"
    );
    // Undo also works beside the fields of the inspector.
    assert_eq!(table.check(UNDO, "ctrl-left"), Err(Refusal::ControlKey));
    for id in [RENAME, LEFT, UNDO] {
        assert_eq!(
            table.check(id, "escape"),
            Err(Refusal::Taken(Key::HotkeysClose)),
            "{id}"
        );
        for keys in ["tab", "space", "enter"] {
            assert_eq!(table.check(id, keys), Err(Refusal::ControlKey), "{id}");
        }
        assert_eq!(table.check(id, "r"), Err(Refusal::NeedsModifier), "{id}");
        assert_eq!(table.check(id, "ctrl-c"), Err(Refusal::TextEditing), "{id}");
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn choosing_one_of_two_default_keys_frees_the_other() {
    let table = ShortcutTable::defaults();
    assert_eq!(table.all_keys(REDO), ["ctrl-y", "ctrl-shift-z"]);
    let one = ShortcutTable::new(&table.with(REDO, "ctrl-y").unwrap());
    assert_eq!(one.all_keys(REDO), ["ctrl-y"]);
    assert!(one.is_changed(REDO));

    // Another shortcut takes the freed key, and Reset says who has it.
    let taken = ShortcutTable::new(&one.with(RENAME, "ctrl-shift-z").unwrap());
    assert_eq!(taken.all_keys(RENAME), ["ctrl-shift-z"]);
    assert_eq!(taken.all_keys(REDO), ["ctrl-y"], "both are kept on load");
    assert_eq!(taken.without(REDO), Err(Refusal::Taken(Key::HotkeysRename)));
    // Free again, Reset gives both keys back.
    let back = ShortcutTable::new(&one.without(REDO).unwrap());
    assert_eq!(back.all_keys(REDO), ["ctrl-y", "ctrl-shift-z"]);
    assert!(!back.any_changed());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_shortcut_of_the_users_keeps_keys_the_transform_editor_has_by_default() {
    // Before the rail's keys were in the table, Ctrl+E could be given to a
    // shortcut of the tab, which then won over the editor.
    let table = ShortcutTable::new(&overrides(&[(RECORD, "ctrl-e")]));
    assert_eq!(table.keys(RECORD), Some("ctrl-e"));
    assert_eq!(
        table.keys("transform_editor::EditTransform"),
        Some("ctrl-alt-e")
    );
}
