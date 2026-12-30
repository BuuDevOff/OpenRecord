//! Adding and editing a destination that is a plugin (ADR-0452), with the
//! plugins of an in-memory host.

use std::sync::Arc;

use gpui::{size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::destinations::{CredentialKey, CredentialKind};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginStatus};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::stand_ins::InMemoryPluginHost;
use openrecord_domain::platform::{PlatformCategory, PLUGIN};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};
use openrecord_domain::stream::{Destination, Protocol};

use super::catalog::{find_in, offers_plugin};
use super::form::KeyNeed;
use super::plugin_choice::PluginChoice;
use super::Flow;
use crate::locale::{text, Key, Language};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::tokens::px;
use crate::views::settings::{SettingsCategory, SettingsView};
use crate::Appearance;

fn installed(id: &str, name: &str, capability: Capability) -> InstalledPlugin {
    InstalledPlugin {
        manifest: PluginManifest {
            id: PluginId::parse(id).unwrap(),
            name: name.into(),
            version: PluginVersion::new(1, 0, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(PluginVersion::new(0, 1, 1)),
            capabilities: vec![capability],
            limits: PluginLimits::DEFAULT,
        },
        granted: vec![capability],
        status: PluginStatus::Disabled,
        previous: None,
    }
}

/// The Destinations page with `plugins` installed.
fn open(plugins: Vec<InstalledPlugin>) -> (VisualTestContext, Entity<SettingsView>, UiServices) {
    let host = InMemoryPluginHost::default();
    for plugin in plugins {
        host.seed(plugin);
    }
    let catalog = PluginCatalog::new(Arc::new(host), PluginVersion::new(0, 1, 3));
    let services = UiServices {
        plugins: Some(Arc::new(catalog)),
        ..UiServices::in_memory()
    }
    .with_destination_service();
    let mut app = TestAppContext::single();
    app.set_global(services.clone());
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(800.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Destinations, cx);
        view
    });
    let view = window.root(&mut app).unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    frame(&mut cx);
    (cx, view, services)
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The open form's plugins, the address it holds, and the message about
/// it.
type Shown = (Vec<PluginChoice>, String, Option<String>);

fn form(cx: &VisualTestContext, view: &Entity<SettingsView>) -> Option<Shown> {
    view.read_with(cx, |view, cx| match &view.destinations.flow {
        Flow::Form(form) => {
            assert_eq!(form.model.key_need(), KeyNeed::NotUsed);
            Some((
                form.model.plugins.clone().unwrap_or_default(),
                form.url.read(cx).text().to_owned(),
                form.model.errors.url.clone(),
            ))
        }
        _ => None,
    })
}

/// Open the add form for a plugin, named `channel`.
fn add(cx: &mut VisualTestContext, view: &Entity<SettingsView>, channel: &str) {
    view.update(cx, |view, cx| view.open_add(&PLUGIN, cx));
    let input = view.read_with(cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.channel.clone(),
        _ => panic!("the form is open"),
    });
    input.update(cx, |input, cx| input.set_text(channel, cx));
    frame(cx);
}

fn save(cx: &mut VisualTestContext, view: &Entity<SettingsView>) {
    view.update(cx, SettingsView::save_form);
    frame(cx);
}

fn saved(services: &UiServices) -> Vec<Destination> {
    services.destination_service.list().unwrap()
}

const RELAY: &str = "plugin://org.example.relay";

fn three() -> Vec<InstalledPlugin> {
    vec![
        installed("org.example.relay", "Relay", Capability::StreamOutput),
        installed("org.example.voice", "Voice", Capability::AudioEffect),
        installed("org.example.wall", "Wall", Capability::StreamOutput),
    ]
}

#[test]
fn a_plugin_that_may_take_the_stream_is_added_without_a_key() {
    let (mut cx, view, services) = open(three());
    add(&mut cx, &view, "My relay");
    let (plugins, chosen, _) = form(&cx, &view).unwrap();
    let names: Vec<&str> = plugins.iter().map(|plugin| plugin.name.as_str()).collect();
    assert_eq!(names, ["Relay", "Wall"], "the others hold no permission");
    assert_eq!(chosen, "", "the user chooses between two");

    // None is saved before one is chosen.
    save(&mut cx, &view);
    let (_, _, error) = form(&cx, &view).unwrap();
    let none = text(Key::DestPluginNone, Language::English);
    assert_eq!(error.as_deref(), Some(none));
    assert_eq!(saved(&services), []);

    view.update(&mut cx, |view, cx| view.set_form_plugin(RELAY, cx));
    assert_eq!(form(&cx, &view).unwrap().2, None);
    save(&mut cx, &view);
    assert_eq!(form(&cx, &view), None, "saved and closed");
    let [added] = &saved(&services)[..] else {
        panic!("one destination");
    };
    assert_eq!(added.platform, PLUGIN.platform_id());
    assert_eq!(added.protocol, Protocol::Plugin);
    assert_eq!(added.ingest_url.as_deref(), Some(RELAY));
    assert!(added.enabled);
    let key = CredentialKey {
        destination: added.id,
        kind: CredentialKind::StreamKey,
    };
    assert_eq!(services.credentials.load(key).unwrap(), None);

    // The same plugin again is refused by the name of the first.
    add(&mut cx, &view, "Again");
    view.update(&mut cx, |view, cx| view.set_form_plugin(RELAY, cx));
    save(&mut cx, &view);
    let (_, _, error) = form(&cx, &view).unwrap();
    assert!(error.unwrap().starts_with("My relay "));
    assert_eq!(saved(&services).len(), 1);
}

#[test]
fn the_only_plugin_is_chosen_and_one_that_is_gone_is_still_shown() {
    let relay = installed("org.example.relay", "Relay", Capability::StreamOutput);
    let (mut cx, view, services) = open(vec![relay]);
    add(&mut cx, &view, "My relay");
    assert_eq!(form(&cx, &view).unwrap().1, RELAY);
    save(&mut cx, &view);
    let destination = saved(&services).remove(0);

    // An edit opens on it, and may keep it.
    let (mut cx, view, services) = open(Vec::new());
    services.destinations.upsert(destination.clone()).unwrap();
    view.update(&mut cx, |view, cx| {
        view.destinations.close(cx);
        cx.notify();
    });
    frame(&mut cx);
    view.update(&mut cx, |view, cx| view.open_edit(destination.id, cx));
    frame(&mut cx);
    let (plugins, chosen, _) = form(&cx, &view).unwrap();
    assert_eq!((plugins, chosen.as_str()), (Vec::new(), RELAY));
    save(&mut cx, &view);
    assert_eq!(form(&cx, &view), None);
    assert_eq!(saved(&services), [destination]);
}

#[test]
fn the_picker_offers_a_plugin_by_its_name_in_each_language() {
    let (english, french) = (Language::English, Language::French);
    for (query, language) in [
        ("", english),
        (" Plug ", english),
        ("plug", french),
        ("extension", french),
    ] {
        assert!(offers_plugin(query, None, language), "{query}");
    }
    assert!(!offers_plugin("twitch", None, french));
    let own = Some(PlatformCategory::SelfHosted);
    assert!(offers_plugin("", own, english));
    let gaming = Some(PlatformCategory::Gaming);
    assert!(!offers_plugin("", gaming, english));
    let found = find_in(&[], &PLUGIN.platform_id()).unwrap();
    assert!(found.is_plugin());
}

/// Searching a plugin and pressing Enter opens its form.
#[test]
fn enter_opens_the_plugin_that_was_searched() {
    let (mut cx, view, _) = open(three());
    view.update(&mut cx, |view, cx| view.open_picker(cx));
    frame(&mut cx);
    let search = view.read_with(&cx, |view, _| match &view.destinations.flow {
        Flow::Picker(picker) => picker.search.clone(),
        _ => panic!("the picker is open"),
    });
    search.update(&mut cx, |input, cx| input.set_text("plugin", cx));
    view.update(&mut cx, |view, cx| {
        view.on_search_event(crate::components::TextInputEvent::Submitted, cx);
    });
    frame(&mut cx);
    assert_eq!(form(&cx, &view).unwrap().0.len(), 2);
}
