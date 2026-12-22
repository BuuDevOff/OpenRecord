//! The Plugins page in a headless window, over the plugin host stand-in:
//! what it lists, and its words in each language. No plugin runs.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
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

fn plugin(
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
fn page(services: UiServices) -> (Entity<SettingsView>, VisualTestContext) {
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
fn a_build_without_plugins_lists_nothing_and_reads_nothing() {
    let (view, mut cx) = page(UiServices::in_memory());
    view.read_with(&cx, |view, _| {
        assert_eq!(view.plugins.listing, Listing::NotRead);
    });
    cx.update(Window::simulate_next_frame);
    assert!(cx.debug_bounds("plugin-org.example.off").is_none());
}

#[test]
fn states_are_said_in_each_language() {
    let statuses = [
        PluginStatus::Disabled,
        PluginStatus::Starting,
        PluginStatus::Running,
        PluginStatus::Faulted { faults: 2 },
        PluginStatus::Quarantined,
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
