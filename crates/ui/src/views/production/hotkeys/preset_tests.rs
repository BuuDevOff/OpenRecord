//! The shortcuts the user gives their delay presets (`TASK.md` 17.10c,
//! ADR-0302): the rules they meet and who wins a key.

use openrecord_application::ports::preferences::{HotkeyOverrides, UserDelayPreset};
use openrecord_domain::stream::delay::StreamDelay;

use super::{Refusal, ShortcutTable};
use crate::locale::Key;

fn preset(name: &str, seconds: u32, keys: Option<&str>) -> UserDelayPreset {
    UserDelayPreset {
        name: name.to_owned(),
        delay: StreamDelay::from_seconds(seconds).unwrap(),
        keys: keys.map(str::to_owned),
    }
}

#[test]
fn a_preset_takes_free_keys_that_meet_the_rules_of_every_shortcut() {
    let table = ShortcutTable::defaults().with_presets(&[
        preset("Ranked", 120, Some("ctrl-alt-1")),
        preset("Casual", 30, None),
    ]);
    assert_eq!(table.preset_keys(0), Some("ctrl-alt-1"));
    assert_eq!(table.preset_keys(1), None);
    // Its own keys again, and free ones.
    assert_eq!(table.check_preset(0, "ctrl-alt-1"), Ok("ctrl-alt-1".into()));
    assert_eq!(table.check_preset(1, "f9"), Ok("f9".into()));
    assert_eq!(
        table.check_preset(1, "ctrl-alt-1"),
        Err(Refusal::TakenByPreset("Ranked".into()))
    );
    assert_eq!(table.check_preset(1, "d"), Err(Refusal::NeedsModifier));
    assert_eq!(table.check_preset(1, "tab"), Err(Refusal::ControlKey));
    let record = table
        .keys("production::ToggleRecord")
        .expect("Record has keys")
        .to_owned();
    assert_eq!(
        table.check_preset(1, &record),
        Err(Refusal::Taken(Key::HotkeysRecord))
    );
}

#[test]
fn a_shortcut_of_the_tab_cannot_take_the_keys_of_a_preset() {
    let presets = [preset("Ranked", 120, Some("ctrl-alt-1"))];
    let table = ShortcutTable::defaults().with_presets(&presets);
    let refusal = table.with("production::ToggleRecord", "ctrl-alt-1");
    assert_eq!(refusal, Err(Refusal::TakenByPreset("Ranked".into())));
    let said = Refusal::TakenByPreset("Ranked".into())
        .sentence("ctrl-alt-1")
        .said();
    // macOS calls the Alt key Option.
    let keys = if cfg!(target_os = "macos") {
        "Ctrl+Option+1"
    } else {
        "Ctrl+Alt+1"
    };
    assert!(
        said.starts_with(&format!("{keys} applies your delay preset")),
        "{said}"
    );
    assert!(said.ends_with('.'));
}

#[test]
fn keys_a_shortcut_of_the_tab_has_now_are_the_tabs() {
    // Record moved away, a preset took its keys, then every shortcut was
    // reset: Record has them again and the preset's do nothing.
    let mut moved = HotkeyOverrides::new();
    assert!(moved.set("production::ToggleRecord", "ctrl-alt-r"));
    let record = ShortcutTable::defaults()
        .keys("production::ToggleRecord")
        .unwrap()
        .to_owned();
    let presets = [preset("Ranked", 120, Some(&record))];
    let table = ShortcutTable::new(&moved).with_presets(&presets);
    assert_eq!(table.preset_keys(0), Some(record.as_str()));
    let table = ShortcutTable::defaults().with_presets(&presets);
    assert_eq!(table.preset_keys(0), None);
    assert_eq!(table.presets().len(), 0);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_preset_keeps_its_keys_when_the_lower_delay_default_moves_onto_them() {
    const LOWER: &str = "production::DelayDecrease";
    // Saved while lowering the delay was on other keys.
    let presets = [
        preset("Ranked", 120, Some("ctrl-shift-j")),
        preset("Casual", 30, Some("ctrl-shift-u")),
    ];
    let table = ShortcutTable::defaults().with_presets(&presets);
    assert_eq!(table.preset_keys(0), Some("ctrl-shift-j"));
    assert_eq!(table.preset_keys(1), Some("ctrl-shift-u"));
    assert_eq!(table.keys(LOWER), Some("ctrl-shift-b"));
    // It holds once saved with another change.
    let again = ShortcutTable::new(table.overrides()).with_presets(&presets);
    assert_eq!(again, table);

    // Another action has the new default and a preset the first spare
    // keys: both keep them.
    let mut mine = HotkeyOverrides::new();
    assert!(mine.set("production::ToggleChat", "ctrl-shift-j"));
    let table = ShortcutTable::new(&mine).with_presets(&presets[1..]);
    assert_eq!(table.keys("production::ToggleChat"), Some("ctrl-shift-j"));
    assert_eq!(table.preset_keys(0), Some("ctrl-shift-u"));
    assert_eq!(table.keys(LOWER), Some("ctrl-shift-b"));

    // Without such a preset nothing changes.
    let table = ShortcutTable::defaults().with_presets(&[preset("Ranked", 120, Some("f9"))]);
    assert!(!table.any_changed());
}
