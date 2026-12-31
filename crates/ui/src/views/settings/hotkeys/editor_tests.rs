//! The shortcut editor of the Hotkeys page in a headless window: keys
//! recorded from the keyboard, refused with the name of the action that
//! holds them, saved through the preferences port and reset (ADR-0160).

// Some helpers serve only the tests that macOS leaves out (its keys differ).
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{px, size, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::errors::ApplicationError;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{Chord, ChordKey, GlobalHotkeys, Modifiers};
use openrecord_application::ports::preferences::{
    AppearancePreferences, DiskSpaceLimits, HotkeyOverrides, PreferencesStore,
};
use openrecord_application::ports::virtual_camera::CameraName;
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;
use openrecord_domain::naming::FileNameTemplate;

use super::editor::Said;
use crate::locale::Sentence;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::a11y_audit;
use crate::views::production::hotkeys::{shortcut_table, BackgroundShortcuts, Part, Standing};
use crate::views::settings::{SettingsCategory, SettingsView};

const RECORD: &str = "production::ToggleRecord";
const CHAT: &str = "production::ToggleChat";

/// The Hotkeys page over `preferences`.
fn page(preferences: Arc<dyn PreferencesStore>) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(700.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Hotkeys, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

/// The row of `id` on the page.
fn slot(cx: &mut VisualTestContext, id: &str) -> u64 {
    let table = cx.update(|_, cx| shortcut_table(cx));
    let index = [Part::Tab, Part::Scenes, Part::Preview]
        .into_iter()
        .flat_map(|part| table.rows_of(part))
        .find(|(_, row)| row.id == id)
        .map(|(index, _)| index)
        .expect("a row for the action");
    u64::try_from(index).expect("a small index")
}

/// Press the control `kind` of row `slot` from the keyboard.
fn press(view: &Entity<SettingsView>, cx: &mut VisualTestContext, kind: &'static str, slot: u64) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, slot, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    // A key down and up on a focused element is a click.
    let keystroke = Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

/// Send `keystrokes` to the focused control, then let the save finish.
fn keys(cx: &mut VisualTestContext, keystrokes: &str) {
    cx.simulate_keystrokes(keystrokes);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

fn recording(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<&'static str> {
    view.read_with(cx, |view, _| view.hotkeys.recording)
}

/// What the page said last, as it is drawn.
#[derive(Debug, PartialEq, Eq)]
enum Shown {
    Saved(String),
    Refused(String),
}

fn said(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<Shown> {
    view.read_with(cx, |view, _| {
        view.hotkeys.said.as_ref().map(|said| match said {
            Said::Saved(sentence) => Shown::Saved(sentence.said()),
            Said::Refused(sentence) => Shown::Refused(sentence.said()),
        })
    })
}

#[cfg(not(target_os = "macos"))]
#[test]
fn change_records_the_next_keys_saves_them_and_binds_them() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let record = slot(&mut cx, RECORD);

    press(&view, &mut cx, "hotkey-change", record);
    assert_eq!(recording(&view, &cx), Some(RECORD));
    assert!(
        cx.debug_bounds("hotkey-capture").is_some(),
        "the field is drawn"
    );
    let capture = view.update(&mut cx, |view, cx| {
        view.focus.get("hotkey-capture", record, cx)
    });
    assert!(
        cx.update(|window, _| capture.is_focused(window)),
        "the field takes the focus"
    );

    // Ctrl alone is a modifier: still recording.
    cx.simulate_event(gpui::ModifiersChangedEvent {
        modifiers: gpui::Modifiers::control(),
        capslock: gpui::Capslock::default(),
    });
    assert_eq!(recording(&view, &cx), Some(RECORD));

    keys(&mut cx, "ctrl-alt-r");
    assert_eq!(recording(&view, &cx), None);
    assert_eq!(
        preferences.hotkey_overrides().unwrap().get(RECORD),
        Some("ctrl-alt-r"),
        "saved through the preferences port"
    );
    let table = cx.update(|_, cx| shortcut_table(cx));
    assert_eq!(table.keys(RECORD), Some("ctrl-alt-r"), "bound");
    assert_eq!(
        said(&view, &cx),
        Some(Shown::Saved(
            "\"Start recording, or stop it\" is now Ctrl+Alt+R.".to_owned()
        ))
    );
    assert!(cx.debug_bounds("hotkeys-said").is_some());
    let change = view.update(&mut cx, |view, cx| {
        view.focus.get("hotkey-change", record, cx)
    });
    assert!(
        cx.update(|window, _| change.is_focused(window)),
        "the focus is back on Change"
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn taken_keys_are_refused_with_the_name_of_the_action_that_holds_them() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let record = slot(&mut cx, RECORD);
    press(&view, &mut cx, "hotkey-change", record);

    keys(&mut cx, "ctrl-shift-c");
    let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
        panic!("{:?}", said(&view, &cx));
    };
    assert_eq!(
        sentence,
        "Ctrl+Shift+C is taken by \"Open or close the chat\". Choose other keys, or change that shortcut first."
    );
    assert_eq!(recording(&view, &cx), Some(RECORD), "still recording");

    keys(&mut cx, "ctrl-z");
    let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
        panic!("{:?}", said(&view, &cx));
    };
    assert!(sentence.contains("Undo the last scene edit"), "{sentence}");

    keys(&mut cx, "r");
    let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
        panic!("{:?}", said(&view, &cx));
    };
    assert!(sentence.starts_with("R would catch typing."), "{sentence}");

    // Escape stops recording and changes nothing.
    keys(&mut cx, "escape");
    assert_eq!(recording(&view, &cx), None);
    assert!(preferences.hotkey_overrides().unwrap().is_empty());
    let table = cx.update(|_, cx| shortcut_table(cx));
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-r"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn keys_freed_by_a_later_row_go_to_an_earlier_one_and_stay_bound() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let record = slot(&mut cx, RECORD);
    let chat = slot(&mut cx, CHAT);
    assert!(chat < record, "the chat's row comes first");

    press(&view, &mut cx, "hotkey-change", record);
    keys(&mut cx, "f9");
    press(&view, &mut cx, "hotkey-change", chat);
    keys(&mut cx, "ctrl-shift-r");
    let saved = preferences.hotkey_overrides().unwrap();
    assert_eq!(saved.get(RECORD), Some("f9"));
    assert_eq!(saved.get(CHAT), Some("ctrl-shift-r"));
    let table = cx.update(|_, cx| shortcut_table(cx));
    assert_eq!(table.keys(CHAT), Some("ctrl-shift-r"), "bound as saved");
    assert_eq!(table.keys(RECORD), Some("f9"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn reset_gives_one_default_back_and_reset_all_every_one() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut saved = HotkeyOverrides::new();
    assert!(saved.set(RECORD, "f9"));
    assert!(saved.set(CHAT, "ctrl-alt-c"));
    preferences.save_hotkey_overrides(&saved).unwrap();
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let record = slot(&mut cx, RECORD);
    assert!(cx.debug_bounds("hotkey-capture").is_none());

    press(&view, &mut cx, "hotkey-reset", record);
    let kept = preferences.hotkey_overrides().unwrap();
    assert_eq!(kept.get(RECORD), None);
    assert_eq!(kept.get(CHAT), Some("ctrl-alt-c"));
    assert_eq!(
        said(&view, &cx),
        Some(Shown::Saved(
            "\"Start recording, or stop it\" is back on Ctrl+Shift+R.".to_owned()
        ))
    );

    press(&view, &mut cx, "hotkeys-reset-all", 0);
    assert!(preferences.hotkey_overrides().unwrap().is_empty());
    let table = cx.update(|_, cx| shortcut_table(cx));
    assert!(!table.any_changed());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_reset_whose_default_was_taken_is_refused() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut saved = HotkeyOverrides::new();
    assert!(saved.set(CHAT, "ctrl-alt-c"));
    assert!(saved.set(RECORD, "ctrl-shift-c"));
    preferences.save_hotkey_overrides(&saved).unwrap();
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let chat = slot(&mut cx, CHAT);

    press(&view, &mut cx, "hotkey-reset", chat);
    let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
        panic!("{:?}", said(&view, &cx));
    };
    assert!(
        sentence.contains("\"Start recording, or stop it\""),
        "{sentence}"
    );
    assert_eq!(preferences.hotkey_overrides().unwrap(), saved, "unchanged");
}

/// A store that keeps nothing but refuses shortcuts, as an older adapter
/// would.
struct NoShortcuts;

impl PreferencesStore for NoShortcuts {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        Ok(None)
    }
    fn save_appearance(&self, _: AppearancePreferences) -> Result<(), ApplicationError> {
        Ok(())
    }
    fn checks_for_updates(&self) -> Result<bool, ApplicationError> {
        Ok(true)
    }
    fn save_checks_for_updates(&self, _: bool) -> Result<(), ApplicationError> {
        Ok(())
    }
    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(None)
    }
    fn save_recordings_folder(&self, _: Option<&Path>) -> Result<(), ApplicationError> {
        Ok(())
    }
    fn file_name_template(&self) -> Result<Option<FileNameTemplate>, ApplicationError> {
        Ok(None)
    }
    fn save_file_name_template(
        &self,
        _: Option<&FileNameTemplate>,
    ) -> Result<(), ApplicationError> {
        Ok(())
    }
    fn camera_name(&self) -> Result<Option<CameraName>, ApplicationError> {
        Ok(None)
    }
    fn save_camera_name(&self, _: &CameraName) -> Result<(), ApplicationError> {
        Ok(())
    }
    fn disk_space_limits(&self) -> Result<Option<DiskSpaceLimits>, ApplicationError> {
        Ok(None)
    }
    fn save_disk_space_limits(&self, _: Option<DiskSpaceLimits>) -> Result<(), ApplicationError> {
        Ok(())
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_save_that_fails_changes_no_shortcut_and_says_so() {
    let (view, mut cx) = page(Arc::new(NoShortcuts));
    let record = slot(&mut cx, RECORD);
    press(&view, &mut cx, "hotkey-change", record);
    keys(&mut cx, "f9");
    let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
        panic!("{:?}", said(&view, &cx));
    };
    assert!(
        sentence.starts_with("Could not save the shortcuts: "),
        "{sentence}"
    );
    assert!(sentence.ends_with("Nothing changed."), "{sentence}");
    let table = cx.update(|_, cx| shortcut_table(cx));
    assert_eq!(table.keys(RECORD), Some("ctrl-shift-r"));
}

#[test]
fn leaving_the_page_stops_recording() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = page(preferences as Arc<dyn PreferencesStore>);
    let record = slot(&mut cx, RECORD);
    press(&view, &mut cx, "hotkey-change", record);
    assert_eq!(recording(&view, &cx), Some(RECORD));
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::General, cx);
    });
    assert_eq!(recording(&view, &cx), None);
}

/// The Hotkeys page over `preferences` and the in-memory `hotkeys`, with
/// a screen reader attached.
fn page_with_hotkeys(
    preferences: Arc<dyn PreferencesStore>,
    hotkeys: &Arc<InMemoryGlobalHotkeys>,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences,
        global_hotkeys: Arc::clone(hotkeys) as Arc<dyn GlobalHotkeys>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(700.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Hotkeys, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

/// The switches of the page that let a shortcut work in the
/// background, by name, with whether each is on.
fn background_switches(cx: &mut VisualTestContext) -> Vec<String> {
    a11y_audit::tree(cx)
        .nodes
        .into_iter()
        .filter(|node| node.role == "Switch")
        .filter_map(|node| node.name().map(str::to_owned))
        .filter(|name| name.ends_with("works when Open Record is in the background"))
        .collect()
}

fn background_standing(cx: &mut VisualTestContext, id: &str) -> Option<Standing> {
    let shortcuts = cx.update(|_, cx| BackgroundShortcuts::get(cx));
    shortcuts.read_with(cx, |shortcuts, _| shortcuts.standing(id).cloned())
}

#[test]
fn only_the_shortcuts_that_run_without_the_window_have_a_background_switch() {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let (_view, mut cx) =
        page_with_hotkeys(Arc::new(InMemoryPreferencesStore::default()), &hotkeys);
    let switches = background_switches(&mut cx);
    // Record, the four clip lengths, the four studio commands, the seven Instant Delay ones,
    // the nine that show a scene, the nine that switch a layer and the one that hides the inputs.
    assert_eq!(switches.len(), 35, "{switches:?}");
    assert!(switches
        .iter()
        .any(|name| name.starts_with("Start recording, or stop it")));
    assert!(switches
        .iter()
        .any(|name| name.starts_with("Emergency protection")));
    assert!(switches
        .iter()
        .any(|name| name.starts_with("Show scene 9 of the list")));
    assert!(!switches
        .iter()
        .any(|name| name.starts_with("Open or close the chat")));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_background_switch_saves_registers_and_says_when_another_program_holds_the_keys() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    hotkeys.hold_elsewhere(Chord {
        modifiers: Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        },
        key: ChordKey::Letter(b'R'),
    });
    let (view, mut cx) = page_with_hotkeys(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        &hotkeys,
    );
    let record = slot(&mut cx, RECORD);
    assert!(cx.debug_bounds("hotkey-background-said").is_none());

    press(&view, &mut cx, "hotkey-background", record);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert!(preferences
        .background_hotkeys()
        .expect("readable")
        .contains(RECORD));
    assert_eq!(hotkeys.registrations(), 1);
    assert_eq!(background_standing(&mut cx, RECORD), Some(Standing::Taken));
    let said: Vec<String> = a11y_audit::tree(&mut cx)
        .nodes
        .into_iter()
        .filter(|node| node.role == "Alert")
        .filter_map(|node| node.label)
        .collect();
    assert!(
        said.iter().any(|sentence| sentence.starts_with(
            "Another program uses Ctrl+Shift+R, so Open Record does not get these keys, in front or behind, while that program runs."
        )),
        "{said:?}"
    );
    assert!(cx.debug_bounds("hotkey-background-said").is_some());

    // Switched off: nothing is registered and nothing is said.
    press(&view, &mut cx, "hotkey-background", record);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert!(!hotkeys.is_registered());
    assert!(preferences
        .background_hotkeys()
        .expect("readable")
        .is_empty());
    assert!(cx.debug_bounds("hotkey-background-said").is_none());
}

#[test]
fn a_background_switch_that_cannot_be_saved_changes_nothing_and_says_why() {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let (view, mut cx) = page_with_hotkeys(Arc::new(NoShortcuts), &hotkeys);
    let record = slot(&mut cx, RECORD);
    press(&view, &mut cx, "hotkey-background", record);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    assert!(!hotkeys.is_registered());
    assert_eq!(hotkeys.registrations(), 0);
    let shortcuts = cx.update(|_, cx| BackgroundShortcuts::get(cx));
    let (on, error) = shortcuts.read_with(&cx, |shortcuts, _| {
        (
            shortcuts.is_on(RECORD),
            shortcuts.save_error().map(Sentence::said),
        )
    });
    assert!(!on);
    let error = error.expect("the page says why");
    assert!(error.starts_with("Could not save the switch:"), "{error}");
    assert!(error.ends_with("Nothing changed."), "{error}");
}

#[test]
fn settings_search_opens_the_first_row_with_a_background_switch() {
    use crate::views::production::hotkeys::{works_in_background, ShortcutTable};

    let table = ShortcutTable::defaults();
    let first = table
        .rows()
        .iter()
        .position(|row| works_in_background(row.id))
        .expect("a row with the switch");
    assert_eq!(
        u64::try_from(first).expect("a small index"),
        super::FIRST_BACKGROUND_ROW
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn recording_keys_holds_the_background_shortcuts_back_until_it_ends() {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let (view, mut cx) = page_with_hotkeys(Arc::new(InMemoryPreferencesStore::default()), &hotkeys);
    let record = slot(&mut cx, RECORD);
    let chat = slot(&mut cx, CHAT);
    press(&view, &mut cx, "hotkey-background", record);
    assert!(hotkeys.is_registered());

    // The keys of Record reach the field, which names their action.
    press(&view, &mut cx, "hotkey-change", chat);
    assert!(!hotkeys.is_registered(), "the keys go to the window");
    keys(&mut cx, "ctrl-shift-r");
    assert!(
        matches!(said(&view, &cx), Some(Shown::Refused(_))),
        "{:?}",
        said(&view, &cx)
    );
    keys(&mut cx, "escape");
    keys(&mut cx, "a");
    assert_eq!(recording(&view, &cx), None);
    assert!(hotkeys.is_registered(), "registered again after Escape");
    assert_eq!(background_standing(&mut cx, RECORD), Some(Standing::Active));

    // Leaving the tab ends a recording too, with no later draw.
    press(&view, &mut cx, "hotkey-change", chat);
    assert!(!hotkeys.is_registered());
    view.update(&mut cx, SettingsView::leave);
    cx.run_until_parked();
    assert!(hotkeys.is_registered(), "registered again after the tab");

    // So does the window going behind another.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    press(&view, &mut cx, "hotkey-change", chat);
    assert!(!hotkeys.is_registered());
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    assert_eq!(recording(&view, &cx), None);
    assert!(hotkeys.is_registered(), "registered again behind");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_keys_of_the_scenes_rail_and_of_the_preview_change_like_the_others() {
    const RENAME: &str = "scene_rail::Rename";
    const LEFT: &str = "preview_stage::NudgeLeft";
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (view, mut cx) = page(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let saved = |id: &str| {
        let kept = preferences.hotkey_overrides().expect("readable");
        kept.get(id).map(str::to_owned)
    };

    let rename = slot(&mut cx, RENAME);
    press(&view, &mut cx, "hotkey-change", rename);
    assert_eq!(recording(&view, &cx), Some(RENAME));
    keys(&mut cx, "f9");
    assert_eq!(saved(RENAME).as_deref(), Some("f9"));

    // The preview may not take what the rail has now, nor what the tab has.
    let left = slot(&mut cx, LEFT);
    press(&view, &mut cx, "hotkey-change", left);
    for (taken, by) in [("f9", "Rename"), ("ctrl-shift-c", "the chat")] {
        keys(&mut cx, taken);
        let Some(Shown::Refused(sentence)) = said(&view, &cx) else {
            panic!("{taken}: {:?}", said(&view, &cx));
        };
        assert!(sentence.contains(by), "{sentence}");
        assert_eq!(saved(LEFT), None);
    }
    assert!(
        cx.debug_bounds("hotkeys-said").is_some(),
        "in its own panel"
    );
    // F2 is free since Rename left it.
    keys(&mut cx, "f2");
    assert_eq!(saved(LEFT).as_deref(), Some("f2"));

    // Reset all gives the keys of every part back.
    press(&view, &mut cx, "hotkeys-reset-all", 0);
    assert_eq!((saved(RENAME), saved(LEFT)), (None, None));
}
