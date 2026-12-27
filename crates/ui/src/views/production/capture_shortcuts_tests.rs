//! The replay's shortcut in the whole tab, over fakes: with the window in
//! front, from the background through the system's shortcuts, several
//! times in a row, and on the Hotkeys page.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{px, size, AppContext as _, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{GlobalHotkeys, HotkeyId};
use openrecord_application::ports::preferences::{HotkeyOverrides, PreferencesStore};
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;

use super::{action, all, is};
use crate::media::MediaServices;
use crate::native::notifications::Notifications;
use crate::native::BackgroundEvent;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::hotkeys::{
    shortcut_table, works_in_background, BackgroundShortcuts, Part,
};
use crate::views::production::media_fakes::{file, frames, press, FakeReplay};
use crate::views::production::ProductionView;

fn id() -> &'static str {
    all()[0].0
}

/// Production over `replay`, whose shortcut the user put on Ctrl+Alt+7.
fn open(replay: &Arc<FakeReplay>) -> (VisualTestContext, Arc<InMemoryGlobalHotkeys>) {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut keys = HotkeyOverrides::new();
    assert!(keys.set(id(), "ctrl-alt-7"));
    preferences.save_hotkey_overrides(&keys).expect("saved");
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        media: MediaServices {
            replay: Some(Arc::clone(replay) as _),
            ..MediaServices::none()
        },
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        preferences: preferences as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    frames(&mut cx, 5);
    (cx, hotkeys)
}

fn saving() -> Arc<FakeReplay> {
    let saved: PathBuf = file("Replay 2026-12-23 14-03-05.mp4");
    FakeReplay::answering(Ok(saved))
}

#[test]
fn the_shortcut_saves_a_replay_each_time_it_is_pressed() {
    let replay = saving();
    let (mut cx, _hotkeys) = open(&replay);
    for saves in 1..=3 {
        press(&mut cx, "ctrl-alt-7");
        assert_eq!(replay.saves(), saves);
    }
}

#[test]
fn a_press_from_the_background_saves_it_and_a_failure_is_told_outside() {
    let replay = saving();
    let (mut cx, hotkeys) = open(&replay);
    let centre = cx.update(|_, cx| cx.new(|cx| Notifications::new(None, cx)));
    assert!(!hotkeys.is_registered(), "nothing on, nothing asked");
    let shortcuts = cx.update(|_, cx| BackgroundShortcuts::get(cx));
    shortcuts.update(&mut cx, |shortcuts, cx| shortcuts.set(id(), true, cx));
    frames(&mut cx, 2);

    // A game has the focus: the press arrives through the port.
    assert!(hotkeys.press(HotkeyId(0)));
    frames(&mut cx, 4);
    assert_eq!(replay.saves(), 1);
    *replay.answer.lock().expect("the answer") =
        Err("The replay buffer holds nothing to save yet.".to_owned());
    assert!(hotkeys.press(HotkeyId(0)));
    frames(&mut cx, 4);
    assert_eq!(replay.saves(), 2);
    let mut told: Vec<_> = centre.read_with(&cx, |centre, _| {
        let posted = centre.centre().all();
        posted
            .filter_map(|posted| posted.notification.outside)
            .collect()
    });
    told.sort_by_key(|event| *event != BackgroundEvent::ReplaySaved);
    assert_eq!(
        told,
        [BackgroundEvent::ReplaySaved, BackgroundEvent::ReplayFailed]
    );
}

#[test]
fn the_hotkeys_page_lists_it_without_keys_with_its_background_switch() {
    let app = TestAppContext::single();
    let table = app.read(shortcut_table);
    assert!(table.rows_of(Part::Tab).any(|(_, row)| row.id == id()));
    assert_eq!(table.keys(id()), None);
    assert!(works_in_background(id()));
    assert!(action(id()).is_some_and(|action| action.name() == id()));
    assert!(!is("production::ToggleRecord"));
}
