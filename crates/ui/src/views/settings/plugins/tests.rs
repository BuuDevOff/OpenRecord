//! The Plugins page in a headless window, over the plugin host stand-in:
//! what it lists, the permission prompt before a plugin is turned on,
//! turning plugins off, and its words in each language. No plugin runs.

use std::sync::Arc;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginStatus};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::stand_ins::InMemoryPluginHost;
use openrecord_domain::plugin::{
    consent, Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion,
    VersionRange,
};

use super::*;
use crate::theme::{Appearance, ThemeSettings};

const HOST_API: PluginVersion = PluginVersion::new(0, 1, 0);

pub(super) fn plugin(
    id: &str,
    status: PluginStatus,
    granted: &[Capability],
    previous: Option<PluginVersion>,
) -> InstalledPlugin {
    InstalledPlugin {
        manifest: PluginManifest {
            id: PluginId::parse(id).unwrap(),
            name: format!("Plugin {id}"),
            version: PluginVersion::new(1, 2, 0),
            publisher: "Example".into(),
            license: "MIT".into(),
            kind: PluginKind::MediaProcess,
            host_api: VersionRange::compatible_with(HOST_API),
            capabilities: granted.to_vec(),
            limits: PluginLimits::DEFAULT,
        },
        granted: granted.to_vec(),
        previous,
        status,
    }
}

/// The Plugins page with `services`, drawn once its first read is done.
pub(super) fn page(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(900.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Plugins, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
    (view, cx)
}

#[test]
fn the_page_lists_each_installed_plugin() {
    let host = Arc::new(InMemoryPluginHost::default());
    let installed = vec![
        plugin(
            "org.example.running",
            PluginStatus::Running,
            &[
                Capability::Notify,
                Capability::Storage {
                    quota_bytes: 65_536,
                },
            ],
            Some(PluginVersion::new(1, 1, 0)),
        ),
        plugin("org.example.off", PluginStatus::Disabled, &[], None),
        plugin(
            "org.example.stopped",
            PluginStatus::Quarantined,
            &[Capability::AudioEffect],
            None,
        ),
    ];
    for entry in &installed {
        host.seed(entry.clone());
    }
    let services = UiServices {
        plugins: Some(Arc::new(PluginCatalog::new(host.clone(), HOST_API))),
        ..UiServices::in_memory()
    };
    let (view, mut cx) = page(services);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.plugins.listing, Listing::Read(installed.clone()));
    });
    for selector in [
        "plugin-org.example.running",
        "plugin-org.example.off",
        "plugin-org.example.stopped",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} drawn");
    }
    // Opening the page again reads the list again.
    let added = plugin("org.example.added", PluginStatus::Starting, &[], None);
    host.seed(added.clone());
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::General, cx);
        view.select(SettingsCategory::Plugins, cx);
    });
    cx.run_until_parked();
    let mut expected = installed;
    expected.push(added);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.plugins.listing, Listing::Read(expected));
    });
}

#[test]
fn a_plugins_folder_that_did_not_open_is_not_said_to_hold_no_plugin() {
    let (view, mut cx) = page(UiServices::in_memory());
    view.read_with(&cx, |view, _| {
        assert_eq!(view.plugins.listing, Listing::NotRead);
    });
    cx.update(Window::simulate_next_frame);
    assert!(cx.debug_bounds("plugin-org.example.off").is_none());
    assert!(cx.debug_bounds("plugins-not-read").is_some());
    // The line under the title says what is wrong, not that this version
    // of Open Record has no plugins.
    assert!(text(Key::PluginsUnavailable, Language::English).contains("could not be opened"));
    assert!(text(Key::PluginsUnavailable, Language::French).contains("n’a pas pu être ouvert"));
}

#[test]
fn states_are_said_in_each_language() {
    let statuses = [
        PluginStatus::Disabled,
        PluginStatus::Starting,
        PluginStatus::Running,
        PluginStatus::Faulted { faults: 2 },
        PluginStatus::Quarantined,
        PluginStatus::NotStarted,
    ];
    for language in Language::ALL {
        let said: Vec<String> = statuses
            .iter()
            .map(|status| state_text(*status, language))
            .collect();
        for (at, text) in said.iter().enumerate() {
            assert_ne!(text, "");
            assert!(!said[..at].contains(text), "{text} said twice");
        }
        assert!(said[3].contains('2'), "{}", said[3]);
    }
    assert_eq!(
        state_text(PluginStatus::Running, Language::English),
        "Running"
    );
    assert_eq!(
        state_text(PluginStatus::Running, Language::French),
        "En marche"
    );
}

#[test]
fn permissions_are_the_prompts_lines_with_their_size() {
    let every = [
        Capability::ReadScenes,
        Capability::SwitchScenes,
        Capability::ReadOutputState,
        Capability::ControlOutputs,
        Capability::ReadChat,
        Capability::SendChat,
        Capability::Notify,
        Capability::Storage { quota_bytes: 1 },
        Capability::VideoSource,
        Capability::AudioSource,
        Capability::AudioEffect,
        Capability::VideoFilter,
        Capability::StreamOutput,
        Capability::ReadViewers,
        Capability::GpuFilter,
        Capability::AudioAnalysis,
        Capability::MediaSession,
        Capability::Hotkeys,
        Capability::InputEvents,
    ];
    for capability in every {
        // The identifiers the domain's permission prompt names.
        assert_eq!(consent_key(capability).id(), consent::text_id(capability));
        for language in Language::ALL {
            assert_ne!(permission_text(capability, language), "");
        }
    }
    let storage = Capability::Storage {
        quota_bytes: 65_536,
    };
    assert_eq!(
        permission_text(storage, Language::English),
        "Keep up to 64 KiB of its own data"
    );
    assert_eq!(
        permission_text(storage, Language::French),
        "Garder jusqu’à 64 Kio de ses propres données"
    );
}

#[test]
fn sizes_use_the_largest_whole_binary_unit() {
    for (bytes, english, french) in [
        (0, "0 bytes", "0 octets"),
        (512, "512 bytes", "512 octets"),
        (1024, "1 KiB", "1 Kio"),
        (1536, "2 KiB", "2 Kio"),
        (1_048_576, "1 MiB", "1 Mio"),
        (1_572_864, "1536 KiB", "1536 Kio"),
        (1_073_741_824, "1 GiB", "1 Gio"),
    ] {
        assert_eq!(size_text(bytes, Language::English), english);
        assert_eq!(size_text(bytes, Language::French), french);
    }
}

/// Click the element drawn under `selector`.
pub(super) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    cx.update(Window::simulate_next_frame);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

/// The page over a stand-in holding `installed`.
pub(super) fn page_with(
    installed: &[InstalledPlugin],
) -> (
    Arc<InMemoryPluginHost>,
    Entity<SettingsView>,
    VisualTestContext,
) {
    let host = Arc::new(InMemoryPluginHost::default());
    for plugin in installed {
        host.seed(plugin.clone());
    }
    let services = UiServices {
        plugins: Some(Arc::new(PluginCatalog::new(host.clone(), HOST_API))),
        ..UiServices::in_memory()
    };
    let (view, cx) = page(services);
    (host, view, cx)
}

fn status_of(view: &Entity<SettingsView>, cx: &VisualTestContext) -> PluginStatus {
    view.read_with(cx, |view, _| match &view.plugins.listing {
        Listing::Read(plugins) => plugins[0].status,
        other => panic!("not read: {other:?}"),
    })
}

#[test]
fn a_plugin_is_turned_on_only_after_its_permissions_are_allowed() {
    let asked = [Capability::Notify, Capability::SendChat];
    let (host, view, mut cx) = page_with(&[plugin(
        "org.example.chat",
        PluginStatus::Disabled,
        &asked,
        None,
    )]);
    click(&mut cx, "plugin-turn-org.example.chat");
    view.read_with(&cx, |view, _| {
        let asking = view.plugins.asking.as_ref().expect("the prompt is shown");
        assert!(!asking.ticked);
        assert!(!super::consent::may_allow(asking));
    });
    // The prompt lists each permission, elevated first, and says the
    // plugin runs as a program.
    let prompt = view.read_with(&cx, |view, _| {
        super::consent::prompt_of(&view.plugins.asking.as_ref().unwrap().plugin)
    });
    let lines: Vec<Capability> = prompt.lines.iter().map(|line| line.capability).collect();
    assert_eq!(lines, [Capability::SendChat, Capability::Notify]);
    assert!(prompt.runs_as_program && prompt.needs_check_box);
    // Allow waits for the box.
    click(&mut cx, "plugin-consent-allow");
    assert_eq!(host.calls().enables, 0);
    click(&mut cx, "plugin-consent-check");
    view.read_with(&cx, |view, _| {
        assert!(view.plugins.asking.as_ref().unwrap().ticked);
    });
    click(&mut cx, "plugin-consent-allow");
    assert_eq!(host.calls().enables, 1);
    view.read_with(&cx, |view, _| {
        assert_eq!(view.plugins.asking, None);
        assert_eq!(view.plugins.busy, None);
        assert_eq!(view.plugins.refused, None);
    });
    assert_eq!(status_of(&view, &cx), PluginStatus::Running);
}

#[test]
fn a_sandboxed_plugin_says_so_and_needs_no_box_for_low_permissions() {
    let mut sandboxed = plugin(
        "org.example.counter",
        PluginStatus::Disabled,
        &[Capability::Notify],
        None,
    );
    sandboxed.manifest.kind = PluginKind::Component;
    let (host, view, mut cx) = page_with(&[sandboxed]);
    click(&mut cx, "plugin-turn-org.example.counter");
    cx.update(Window::simulate_next_frame);
    assert!(cx.debug_bounds("plugin-consent-sandboxed").is_some());
    click(&mut cx, "plugin-consent-allow");
    assert_eq!(host.calls().enables, 1);
    assert_eq!(status_of(&view, &cx), PluginStatus::Running);
}

#[test]
fn closing_the_prompt_turns_nothing_on() {
    let (host, view, mut cx) = page_with(&[plugin(
        "org.example.notes",
        PluginStatus::Quarantined,
        &[Capability::Notify],
        None,
    )]);
    click(&mut cx, "plugin-turn-org.example.notes");
    assert!(view.read_with(&cx, |view, _| view.plugins.asking.is_some()));
    view.update(&mut cx, |view, cx| view.cancel_consent(0, cx));
    cx.run_until_parked();
    assert!(view.read_with(&cx, |view, _| view.plugins.asking.is_none()));
    assert_eq!(host.calls().enables, 0);
    assert_eq!(status_of(&view, &cx), PluginStatus::Quarantined);
}

#[test]
fn a_running_plugin_is_turned_off_without_a_prompt() {
    let (host, view, mut cx) = page_with(&[plugin(
        "org.example.notes",
        PluginStatus::Running,
        &[Capability::Notify],
        None,
    )]);
    click(&mut cx, "plugin-turn-org.example.notes");
    assert_eq!(host.calls().disables, 1);
    assert!(view.read_with(&cx, |view, _| view.plugins.asking.is_none()));
    assert_eq!(status_of(&view, &cx), PluginStatus::Disabled);
}

#[test]
fn a_refused_turn_on_is_said_in_the_page() {
    // Granted less than it asks for: the catalog refuses before the host.
    let mut refused = plugin(
        "org.example.notes",
        PluginStatus::Disabled,
        &[Capability::Notify, Capability::ReadScenes],
        None,
    );
    refused.granted = vec![Capability::Notify];
    let (host, view, mut cx) = page_with(&[refused]);
    click(&mut cx, "plugin-turn-org.example.notes");
    click(&mut cx, "plugin-consent-check");
    click(&mut cx, "plugin-consent-allow");
    assert_eq!(host.calls().enables, 0);
    view.read_with(&cx, |view, _| {
        let refused = view.plugins.refused.as_ref().expect("the refusal is kept");
        assert_eq!(refused.error, PluginHostError::NotGranted);
        assert!(refused.turning_on);
    });
    assert!(cx.debug_bounds("plugins-refused").is_some());
    assert_eq!(status_of(&view, &cx), PluginStatus::Disabled);
}

#[test]
fn the_page_reads_the_list_again_when_a_plugin_changes() {
    let (host, view, mut cx) = page_with(&[plugin(
        "org.example.notes",
        PluginStatus::Running,
        &[Capability::Notify],
        None,
    )]);
    let catalog = cx.update(|_, cx| cx.global::<UiServices>().plugins.clone().unwrap());
    host.fault(&PluginId::parse("org.example.notes").unwrap())
        .unwrap();
    // Nothing changed as far as the page knows: it reads nothing.
    cx.executor().advance_clock(REFRESH_PERIOD * 2);
    cx.run_until_parked();
    assert_eq!(status_of(&view, &cx), PluginStatus::Running);
    catalog.events().changed();
    cx.executor().advance_clock(REFRESH_PERIOD * 2);
    cx.run_until_parked();
    assert_eq!(status_of(&view, &cx), PluginStatus::Faulted { faults: 1 });
}

#[test]
fn the_prompts_warning_and_box_are_in_the_catalog() {
    assert_eq!(
        Key::PluginsConsentRunsAsProgram.id(),
        consent::RUNS_AS_PROGRAM_TEXT_ID
    );
    assert_eq!(Key::PluginsConsentCheckBox.id(), consent::CHECK_BOX_TEXT_ID);
    for language in Language::ALL {
        assert_ne!(text(Key::PluginsConsentRunsAsProgram, language), "");
        assert_ne!(text(Key::PluginsConsentCheckBox, language), "");
    }
}
