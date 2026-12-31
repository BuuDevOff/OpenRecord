//! The shortcuts of the actions of plugins (ADR-0462): the rules they meet,
//! and their way from the system to the plugin, over stand-ins.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::{GlobalHotkeys, HotkeyId};
use openrecord_application::ports::preferences::{
    HotkeyOverrides, PluginHotkeys, PreferencesStore, UserDelayPreset,
};
use openrecord_application::services::plugin_actions::{
    ActionTarget, NewAction, Offering, PluginAction, PluginActions,
};
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::plugin::PluginId;
use openrecord_domain::stream::delay::StreamDelay;

use super::{set_plugin_shortcuts, set_shortcuts, BackgroundShortcuts, Refusal, ShortcutTable};
use crate::locale::{Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

const START: &str = "org.example.timer:start";
const STOP: &str = "org.example.timer:stop";

#[derive(Debug, Default)]
struct Plugin(Mutex<Vec<String>>);

impl ActionTarget for Plugin {
    fn press(&self, action: &str) -> bool {
        self.0.lock().unwrap().push(action.to_owned());
        true
    }
}

fn offer(actions: &Arc<PluginActions>, plugin: &Arc<Plugin>) -> Offering {
    let action = |name: &str, label: &str| NewAction {
        action: name.into(),
        label: LocalText::new([("en".into(), label.into())].into()).unwrap(),
    };
    let id = PluginId::parse("org.example.timer").unwrap();
    let list = vec![action("start", "Start"), action("stop", "Stop")];
    let target = Arc::clone(plugin) as Arc<dyn ActionTarget>;
    actions.offer(&id, "Timer", list, target).unwrap()
}

fn offered() -> Vec<PluginAction> {
    let actions = Arc::new(PluginActions::default());
    let _offering = offer(&actions, &Arc::default());
    actions.all()
}

fn keys(of: &[(&str, &str)]) -> PluginHotkeys {
    let mut keys = PluginHotkeys::default();
    for (id, chosen) in of {
        assert!(keys.set(id, chosen));
    }
    keys
}

fn table(saved: &PluginHotkeys) -> ShortcutTable {
    ShortcutTable::defaults().with_plugins(&offered(), saved, Language::English)
}

#[test]
fn an_action_has_no_shortcut_until_one_is_chosen_and_it_is_its_own() {
    assert_eq!(table(&PluginHotkeys::default()).plugins(), []);
    let table = table(&keys(&[(START, "ctrl-alt-1")]));
    assert_eq!(table.plugins().len(), 1);
    assert_eq!(
        table.check_plugin(START, "ctrl-alt-1"),
        Ok("ctrl-alt-1".into())
    );
    let taken = Refusal::TakenByPlugin {
        plugin: "Timer".into(),
        action: "Start".into(),
    };
    assert_eq!(table.check_plugin(STOP, "ctrl-alt-1"), Err(taken.clone()));
    // Neither Open Record nor a delay preset takes it.
    assert_eq!(
        table.with("production::ToggleRecord", "ctrl-alt-1"),
        Err(taken.clone())
    );
    assert_eq!(table.check_preset(0, "ctrl-alt-1"), Err(taken.clone()));
    let said = taken.sentence("ctrl-alt-1").said();
    assert!(said.contains("\"Start\" of the plugin Timer"), "{said}");
}

#[test]
fn an_action_takes_no_keys_of_open_record_nor_ones_that_type() {
    let preset = UserDelayPreset {
        name: "Ranked".into(),
        delay: StreamDelay::from_seconds(120).unwrap(),
        keys: Some("f9".into()),
    };
    let table = ShortcutTable::defaults().with_presets(&[preset]);
    let record = table.keys("production::ToggleRecord").unwrap().to_owned();
    assert_eq!(
        table.check_plugin(START, &record),
        Err(Refusal::Taken(Key::HotkeysRecord))
    );
    assert_eq!(
        table.check_plugin(START, "f9"),
        Err(Refusal::TakenByPreset("Ranked".into()))
    );
    assert_eq!(table.check_plugin(START, "k"), Err(Refusal::NeedsModifier));
}

#[test]
fn of_two_actions_on_the_same_keys_the_first_has_them() {
    let table = table(&keys(&[(START, "f9"), (STOP, "f9")]));
    let works: Vec<&str> = table.plugins().iter().map(|one| one.id.as_ref()).collect();
    assert_eq!(works, [START]);
}

struct Opened {
    cx: VisualTestContext,
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    actions: Arc<PluginActions>,
    plugin: Arc<Plugin>,
}

impl Opened {
    fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
        }
    }

    fn pressed(&self) -> Vec<String> {
        self.plugin.0.lock().unwrap().clone()
    }
}

fn open(saved: &PluginHotkeys) -> Opened {
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    preferences.save_plugin_hotkeys(saved).unwrap();
    let services = UiServices {
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        preferences,
        ..UiServices::in_memory()
    };
    let actions = Arc::clone(&services.plugin_actions);
    services.scenes.service.add_scene(None).unwrap();
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let mut opened = Opened {
        cx: VisualTestContext::from_window(window.into(), &app),
        hotkeys,
        actions,
        plugin: Arc::default(),
    };
    opened.settle();
    opened
}

#[test]
fn a_shortcut_reaches_the_plugin_from_every_program_while_it_runs() {
    let mut opened = open(&keys(&[(START, "ctrl-alt-1")]));
    assert!(!opened.hotkeys.is_registered(), "its plugin does not run");
    let offering = offer(&opened.actions, &opened.plugin);
    opened.settle();
    assert!(opened.hotkeys.press(HotkeyId(0)));
    opened.settle();
    assert_eq!(opened.pressed(), ["start"]);

    // The plugin ends: the keys go back to the other programs.
    drop(offering);
    opened.settle();
    assert!(!opened.hotkeys.is_registered());
    assert!(!opened.hotkeys.press(HotkeyId(0)));

    // It runs again: the user's choice was kept.
    let _offering = offer(&opened.actions, &opened.plugin);
    opened.settle();
    assert!(opened.hotkeys.press(HotkeyId(0)));
    opened.settle();
    assert_eq!(opened.pressed(), ["start", "start"]);
}

#[test]
fn a_shortcut_works_in_the_window_too_and_follows_a_change() {
    let mut opened = open(&keys(&[(START, "ctrl-alt-1")]));
    let _offering = offer(&opened.actions, &opened.plugin);
    opened.settle();
    opened.cx.simulate_keystrokes("ctrl-alt-1");
    assert_eq!(opened.pressed(), ["start"]);
    let moved = keys(&[(STOP, "ctrl-alt-2")]);
    opened.cx.update(|_, cx| set_plugin_shortcuts(cx, &moved));
    opened.settle();
    opened.cx.simulate_keystrokes("ctrl-alt-1");
    opened.cx.simulate_keystrokes("ctrl-alt-2");
    assert_eq!(opened.pressed(), ["start", "stop"]);
    // Another change of the page keeps them.
    opened
        .cx
        .update(|_, cx| set_shortcuts(cx, &HotkeyOverrides::new()));
    opened.settle();
    let shortcuts = opened.cx.update(|_, cx| BackgroundShortcuts::get(cx));
    let on = shortcuts.read_with(&opened.cx, |shortcuts, _| {
        shortcuts.standing(STOP).is_some()
    });
    assert!(on);
}
