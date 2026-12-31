//! The panel of the actions of plugins in a headless window.

use std::sync::Arc;

use gpui::{px, size, Entity, Keystroke, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::global_hotkeys::GlobalHotkeys;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::plugin_actions::{
    ActionTarget, NewAction, Offering, PluginActions,
};
use openrecord_application::stand_ins::InMemoryGlobalHotkeys;
use openrecord_domain::plugin::settings::LocalText;
use openrecord_domain::plugin::PluginId;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::hotkeys::chord_of;
use crate::views::settings::SettingsCategory;

const START: &str = "org.example.timer:start";

#[derive(Debug)]
struct Plugin;

impl ActionTarget for Plugin {
    fn press(&self, _: &str) -> bool {
        true
    }
}

fn offer(actions: &Arc<PluginActions>) -> Offering {
    let label = LocalText::new([("en".into(), "Start".into())].into()).unwrap();
    let start = NewAction {
        action: "start".into(),
        label,
    };
    let id = PluginId::parse("org.example.timer").unwrap();
    let offering = actions.offer(&id, "Timer", vec![start], Arc::new(Plugin));
    offering.unwrap()
}

struct Opened {
    view: Entity<SettingsView>,
    cx: VisualTestContext,
    preferences: Arc<InMemoryPreferencesStore>,
    hotkeys: Arc<InMemoryGlobalHotkeys>,
    actions: Arc<PluginActions>,
}

fn open() -> Opened {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let hotkeys = Arc::new(InMemoryGlobalHotkeys::default());
    let services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        global_hotkeys: Arc::clone(&hotkeys) as Arc<dyn GlobalHotkeys>,
        ..UiServices::in_memory()
    };
    let actions = Arc::clone(&services.plugin_actions);
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(700.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Hotkeys, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut opened = Opened {
        view,
        cx: VisualTestContext::from_window(window.into(), &app),
        preferences,
        hotkeys,
        actions,
    };
    opened.settle();
    opened
}

impl Opened {
    fn settle(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
        }
    }

    /// Press the control `kind` of the first row from the keyboard.
    fn press(&mut self, kind: &'static str) {
        let focus = self
            .view
            .update(&mut self.cx, |view, cx| view.focus.get(kind, 0, cx));
        self.cx.update(|window, cx| window.focus(&focus, cx));
        self.cx.run_until_parked();
        let keystroke = Keystroke::parse("space").expect("a key name");
        self.cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        self.cx.simulate_event(gpui::KeyUpEvent { keystroke });
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.settle();
    }

    fn saved(&self) -> Option<String> {
        let saved = self.preferences.plugin_hotkeys().unwrap();
        saved.get(START).map(str::to_owned)
    }

    fn said(&self) -> Option<String> {
        self.view.read_with(&self.cx, |view, _| {
            let said = view.hotkeys.plugins.said.as_ref()?;
            Some(match said {
                Said::Saved(sentence) | Said::Refused(sentence) => sentence.said(),
            })
        })
    }
}

#[test]
fn the_panel_is_there_while_a_plugin_offers_an_action() {
    let mut opened = open();
    assert!(opened.cx.debug_bounds("hotkeys-plugins").is_none());
    let offering = offer(&opened.actions);
    opened.settle();
    assert!(opened.cx.debug_bounds("hotkeys-plugins").is_some());
    drop(offering);
    opened.settle();
    assert!(opened.cx.debug_bounds("hotkeys-plugins").is_none());
}

#[test]
fn a_shortcut_is_recorded_refused_saved_and_removed() {
    let mut opened = open();
    let _offering = offer(&opened.actions);
    opened.settle();
    assert_eq!(opened.saved(), None, "none is given by default");
    opened.press(CHANGE);
    opened.keys("k");
    assert_eq!(opened.saved(), None);
    assert!(opened.said().is_some_and(|said| said.starts_with('K')));
    opened.keys("ctrl-alt-1");
    assert_eq!(opened.saved().as_deref(), Some("ctrl-alt-1"));
    assert!(opened
        .said()
        .unwrap()
        .starts_with("\"Timer: Start\" is now"));
    assert!(opened.hotkeys.is_registered(), "it works in every program");
    opened.press(CHANGE);
    opened.keys("escape");
    assert_eq!(opened.saved().as_deref(), Some("ctrl-alt-1"));
    opened.press(REMOVE);
    assert_eq!(opened.saved(), None);
    assert!(!opened.hotkeys.is_registered());
}

#[test]
fn keys_another_program_holds_are_told_under_the_row() {
    let mut opened = open();
    opened
        .hotkeys
        .hold_elsewhere(chord_of("ctrl-alt-1").unwrap());
    let _offering = offer(&opened.actions);
    opened.settle();
    opened.press(CHANGE);
    opened.keys("ctrl-alt-1");
    assert!(opened.cx.debug_bounds("hotkey-plugin-trouble").is_some());
}
