//! The Marketplace tab in the shell (ADR-0290): its button, reached with
//! Tab alone, opens Settings > Plugins, where a plugin is installed.

use std::sync::Arc;

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::stand_ins::InMemoryPluginHost;
use openrecord_domain::plugin::PluginVersion;

use super::{SettingsCategory, Shell, Tab};
use crate::services::UiServices;
use crate::test_keys;
use crate::theme::ThemeSettings;

/// More presses than the tab has stops.
const MOST_STOPS: usize = 50;

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

#[test]
fn the_marketplace_leads_to_the_plugins_page_from_the_keyboard() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        plugins: Some(Arc::new(PluginCatalog::new(
            Arc::new(InMemoryPluginHost::default()),
            PluginVersion::new(0, 1, 0),
        ))),
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    shell.update(&mut cx, |shell, cx| shell.select_tab(Tab::Marketplace, cx));
    frame(&mut cx);
    assert!(cx.debug_bounds("marketplace-open-plugins").is_some());
    let bar = shell.read_with(&cx, |shell, _| shell.tabs_focus.clone());
    cx.update(|window, cx| window.focus(&bar, cx));
    frame(&mut cx);
    for _ in 0..MOST_STOPS {
        test_keys::press(&mut cx, "tab");
        frame(&mut cx);
        test_keys::press(&mut cx, "enter");
        frame(&mut cx);
        if shell.read_with(&cx, |shell, _| shell.tab) == Tab::Settings {
            break;
        }
    }
    shell.read_with(&cx, |shell, cx| {
        assert_eq!(shell.tab, Tab::Settings);
        assert_eq!(
            shell.settings_view.read(cx).category(),
            SettingsCategory::Plugins
        );
    });
    assert!(cx.debug_bounds("plugin-install").is_some());
}
