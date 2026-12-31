//! The buttons of a plugin's actions in its source's menu.

use std::sync::{Arc, Mutex};

use gpui::{px, size, TestAppContext, VisualTestContext};
use openrecord_application::services::plugin_actions::{ActionTarget, NewAction};
use openrecord_domain::plugin::settings::{LocalText, SettingValues};
use openrecord_domain::plugin::PluginId;

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

#[derive(Debug, Default)]
struct Plugin(Mutex<Vec<String>>);

impl ActionTarget for Plugin {
    fn press(&self, action: &str) -> bool {
        self.0.lock().unwrap().push(action.to_owned());
        true
    }
}

fn action(name: &str, label: &str) -> NewAction {
    NewAction {
        action: name.into(),
        label: LocalText::new([("en".into(), label.into())].into()).unwrap(),
    }
}

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.into(),
        label: "Timer".into(),
    }
}

#[test]
fn a_source_has_the_actions_of_its_plugin_and_a_press_reaches_it() {
    let services = UiServices::in_memory();
    let scene = services.scenes.service.add_scene(None).unwrap();
    let kind = SourceKind::Plugin {
        plugin: Some(target("org.example.timer")),
        settings: SettingValues::new(),
    };
    let added = services.scenes.service.add_source(scene, kind, None);
    let (source, _) = added.unwrap();
    let actions = Arc::clone(&services.plugin_actions);
    let plugin = Arc::new(Plugin::default());
    let timer = PluginId::parse("org.example.timer").unwrap();
    let other = PluginId::parse("org.example.blur").unwrap();
    let list = vec![action("start", "Start"), action("reset", "Reset")];
    let offering = actions.offer(&timer, "Timer", list, plugin.clone());
    let _blur = actions.offer(&other, "Blur", vec![action("on", "On")], plugin.clone());

    let lines = action_lines(source, Some(&target("org.example.timer")), &actions.all());
    let labels: Vec<&str> = lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Entry(entry) => Some(entry.label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["Start", "Reset"]);
    assert_eq!(action_lines(source, None, &actions.all()), []);
    let other = target("a.b");
    assert_eq!(action_lines(source, Some(&other), &actions.all()), []);

    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    let ask = |cx: &mut VisualTestContext| {
        rail.update(cx, |rail, cx| rail.ask_plugin(source, 1, cx));
    };
    rail.update(&mut cx, |rail, _| {
        rail.captures.plugin_actions = actions.all();
    });
    ask(&mut cx);
    assert_eq!(*plugin.0.lock().unwrap(), ["reset"]);
    let notice = |cx: &VisualTestContext| rail.read_with(cx, |rail, _| rail.notice.is_some());
    assert!(!notice(&cx));
    // It stopped with the menu open: said, not silent.
    drop(offering);
    ask(&mut cx);
    assert_eq!(plugin.0.lock().unwrap().len(), 1);
    assert!(notice(&cx));
}
