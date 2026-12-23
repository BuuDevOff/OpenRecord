//! Tests of the General, Advanced and Privacy pages: what each says for
//! every wiring, and the pages drawn in a headless GPUI window.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;

use super::*;
use crate::locale::Language;
use crate::theme::{Appearance, ThemeSettings};

/// Every service that sends or keeps something of its own, or none.
fn also(wired: bool) -> Also {
    Also {
        chat: wired,
        sign_in: wired,
        plugins: wired,
        registry: wired,
        delay: wired,
    }
}

/// Every wiring the composition root can hand over.
fn wirings() -> Vec<Wiring> {
    let mut all = Vec::new();
    for destinations in [Persistence::Memory, Persistence::Saved] {
        for preferences in [Persistence::Memory, Persistence::Saved] {
            for scenes in [ScenePersistence::Memory, ScenePersistence::Saved] {
                for (updates, installs_updates) in [
                    (UpdateChecks::Never, false),
                    (UpdateChecks::OnRequest, false),
                    (UpdateChecks::AtStartup, false),
                    (UpdateChecks::AtStartup, true),
                ] {
                    for (recovery, records) in [
                        (RecoveryLook::Never, false),
                        (RecoveryLook::AtStartup, true),
                        (RecoveryLook::OnRequest, false),
                    ] {
                        for audio_routing in [Persistence::Memory, Persistence::Saved] {
                            for crash_logs in [CrashLogs::NotWritten, CrashLogs::Written] {
                                all.push(Wiring {
                                    destinations,
                                    preferences,
                                    scenes,
                                    layout: preferences,
                                    audio_routing,
                                    records,
                                    updates,
                                    installs_updates,
                                    recovery,
                                    // Every one of them, or none.
                                    also: also(records),
                                    crash_logs,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    all
}

fn sentence(fact: &str) {
    assert!(fact.ends_with('.'), "{fact}");
    assert!(fact.starts_with(char::is_uppercase), "{fact}");
}

#[test]
fn every_fact_of_every_page_is_a_sentence() {
    for wiring in wirings() {
        for fact in said(&startup_facts(wiring), Language::English)
            .into_iter()
            .chain(said(&network_facts(wiring), Language::English))
            .chain(said(&storage_facts(wiring), Language::English))
        {
            sentence(fact);
        }
    }
    for language in Language::ALL {
        for fact in [ADVANCED_FACTS, ADVANCED_LATER, PRIVACY_LATER]
            .into_iter()
            .flat_map(|facts| said(facts, language))
        {
            sentence(fact);
        }
    }
}

#[test]
fn the_privacy_page_says_no_telemetry_whatever_the_wiring() {
    for wiring in wirings() {
        let network = said(&network_facts(wiring), Language::English);
        assert!(network[0].contains("no telemetry"));
        assert!(network.iter().any(|fact| fact.contains("Go Live")));
        let storage = said(&storage_facts(wiring), Language::English);
        assert!(storage.iter().any(|fact| fact.contains("never copied")));
        assert_eq!(
            storage.iter().any(|fact| fact.contains("no log file")),
            wiring.crash_logs == CrashLogs::NotWritten
        );
        assert_eq!(
            storage
                .iter()
                .any(|fact| fact.contains("crash-logs") && fact.contains("none is ever sent")),
            wiring.crash_logs == CrashLogs::Written
        );
    }
}

#[test]
fn the_privacy_page_names_the_update_check_only_when_this_build_makes_it() {
    for wiring in wirings() {
        let network = said(&network_facts(wiring), Language::English).join(" ");
        if wiring.updates == UpdateChecks::Never {
            assert!(!network.contains("GitHub"), "{network}");
            assert!(network.contains("never looks for updates"));
        } else {
            assert!(network.contains("GitHub"), "{network}");
            assert!(network.contains("no account, token or identifier"));
            assert_eq!(
                network.contains("When it starts"),
                wiring.updates == UpdateChecks::AtStartup,
                "{network}"
            );
        }
        assert_eq!(
            network.contains("press Update"),
            wiring.installs_updates,
            "{network}"
        );
    }
}

#[test]
fn the_privacy_page_promises_no_silence_the_sources_the_chat_and_the_plugins_break() {
    for wiring in wirings() {
        let network = said(&network_facts(wiring), Language::English).join(" ");
        // A saved browser source, network stream or network sound connects
        // with no click.
        assert!(!network.contains("no connection on its own"), "{network}");
        for source in ["Browser sources", "network streams", "network sounds"] {
            assert!(network.contains(source), "{source}: {network}");
        }
        // The chat signs in with the account connected to its channel.
        assert!(!network.contains("without your account"), "{network}");
        assert_eq!(
            network.contains("with the account connected to the channel"),
            wiring.also.chat,
            "{network}"
        );
        assert_eq!(
            network.contains("the title and category saved"),
            wiring.also.sign_in,
            "{network}"
        );
        assert_eq!(
            network.contains("sandbox cannot use the network"),
            wiring.also.plugins,
            "{network}"
        );
    }
}

#[test]
fn the_privacy_page_says_where_each_store_keeps_its_data() {
    for wiring in wirings() {
        let storage = said(&storage_facts(wiring), Language::English).join(" ");
        assert_eq!(
            storage.contains("destinations.json"),
            wiring.destinations == Persistence::Saved
        );
        assert_eq!(
            storage.contains("credential store"),
            wiring.destinations == Persistence::Saved
        );
        assert_eq!(
            storage.contains("Destinations and stream keys are lost"),
            wiring.destinations == Persistence::Memory
        );
        assert_eq!(
            storage.contains("preferences.json"),
            wiring.preferences == Persistence::Saved
        );
        assert_eq!(
            storage.contains("scene-collections"),
            wiring.scenes == ScenePersistence::Saved
        );
        assert_eq!(
            storage.contains("Scenes are lost"),
            wiring.scenes == ScenePersistence::Memory
        );
        assert_eq!(
            storage.contains("workspace.json"),
            wiring.layout == Persistence::Saved
        );
        assert_eq!(
            storage.contains("audio-routing.json"),
            wiring.audio_routing == Persistence::Saved
        );
        assert_eq!(storage.contains("recovery journal"), wiring.records);
        assert_eq!(
            storage.contains("library.json"),
            wiring.records && wiring.preferences == Persistence::Saved
        );
    }
}

#[test]
fn the_general_page_says_when_it_looks_for_recordings_cut_short() {
    for wiring in wirings() {
        let facts = said(&startup_facts(wiring), Language::English).join(" ");
        assert_eq!(
            facts.contains("looks for recordings"),
            wiring.recovery == RecoveryLook::AtStartup,
            "{facts}"
        );
        assert_eq!(
            facts.contains("turned off on the Recovery page"),
            wiring.recovery == RecoveryLook::OnRequest,
            "{facts}"
        );
        assert_eq!(
            facts.contains("settings folder"),
            wiring.preferences == Persistence::Saved
        );
    }
}

#[test]
fn the_advanced_page_names_this_system_s_settings_folder() {
    let expected = if cfg!(windows) {
        "%LOCALAPPDATA%\\OpenRecord"
    } else if cfg!(target_os = "macos") {
        "Application Support/OpenRecord"
    } else {
        ".config/openrecord"
    };
    for language in Language::ALL {
        let folder = text(SETTINGS_FOLDER, language);
        assert!(folder.contains(expected), "{folder}");
        assert!(folder.contains("OPENRECORD_CONFIG_DIR"));
        assert!(said(ADVANCED_FACTS, language)
            .iter()
            .any(|fact| fact.contains("RUST_LOG")));
    }
    assert!(ADVANCED_FACTS.contains(&SETTINGS_FOLDER));
}

#[test]
fn the_in_memory_services_are_described_as_such() {
    let mut app = TestAppContext::single();
    app.set_global(UiServices::in_memory());
    let wiring = app.update(|cx| Wiring::of(cx));
    assert_eq!(
        wiring,
        Wiring {
            destinations: Persistence::Memory,
            preferences: Persistence::Memory,
            scenes: ScenePersistence::Memory,
            layout: Persistence::Memory,
            audio_routing: Persistence::Memory,
            records: false,
            updates: UpdateChecks::Never,
            installs_updates: false,
            recovery: RecoveryLook::Never,
            also: Also::default(),
            crash_logs: CrashLogs::NotWritten,
        }
    );
    let without = TestAppContext::single().update(|cx| Wiring::of(cx));
    assert_eq!(without, wiring);
}

#[test]
fn the_privacy_page_names_each_service_that_sends_or_keeps_something() {
    for wiring in wirings() {
        let also = wiring.also;
        let network = network_facts(wiring);
        for (wired, fact) in [
            (true, Key::PrivacyStreams),
            (true, Key::PrivacySources),
            (also.chat && !also.sign_in, Key::PrivacyChat),
            (also.chat && also.sign_in, Key::PrivacyChatSignedIn),
            (also.sign_in, Key::PrivacyStreamTitles),
            (also.sign_in, Key::PrivacySignIn),
            (also.plugins, Key::PrivacyPlugins),
            (also.registry, Key::PrivacyRegistry),
        ] {
            assert_eq!(network.contains(&fact), wired, "{fact:?}");
        }
        let storage = storage_facts(wiring);
        let saved = wiring.destinations == Persistence::Saved;
        for (kept, fact) in [
            (saved, Key::PrivacyUploadSaved),
            (also.sign_in && saved, Key::PrivacySignInsSaved),
            (also.delay, Key::PrivacyDelayFile),
        ] {
            assert_eq!(storage.contains(&fact), kept, "{fact:?}");
        }
    }
}

#[test]
fn the_privacy_page_says_what_is_sent_with_a_connected_account() {
    let said_with = |sign_in, language| {
        let wiring = Wiring {
            also: Also {
                chat: true,
                sign_in,
                ..Also::default()
            },
            ..wirings()[0]
        };
        said(&network_facts(wiring), language).join(" ")
    };
    // The chat sends the account's token as soon as it opens, and Go Live
    // sends the titles.
    let english = said_with(true, Language::English);
    assert!(!english.contains("without your account"), "{english}");
    assert!(english.contains("signed in with the account"), "{english}");
    assert!(english.contains("title and category"), "{english}");
    assert!(english.contains("renews it when the chat"), "{english}");
    let french = said_with(true, Language::French);
    assert!(!french.contains("sans votre compte"), "{french}");
    assert!(french.contains("le titre et la catégorie"), "{french}");
    // With no sign-in set up, no account is ever used.
    let english = said_with(false, Language::English);
    assert!(english.contains("without your account"), "{english}");
    assert!(!english.contains("title and category"), "{english}");
    let french = said_with(false, Language::French);
    assert!(french.contains("sans votre compte"), "{french}");
}

#[test]
fn a_look_at_startup_turned_off_is_said_on_the_general_page() {
    use openrecord_application::ports::preferences::RecoveryPreferences;
    use openrecord_application::ports::startup_recovery::{
        ConfirmedRemoval, RecordingKey, RecoveryActionError, StartupRecovery,
    };

    /// A recovery report nothing made yet.
    struct Wired;

    impl StartupRecovery for Wired {
        fn status(&self) -> RecoveryStatus {
            RecoveryStatus::NotScanned
        }

        fn scan(&self) -> Result<(), RecoveryActionError> {
            Ok(())
        }

        fn repair(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
            Ok(())
        }

        fn remove_original(&self, _: &ConfirmedRemoval) -> Result<(), RecoveryActionError> {
            Ok(())
        }

        fn keep_as_is(&self, _: RecordingKey) -> Result<(), RecoveryActionError> {
            Ok(())
        }
    }

    let services = UiServices {
        recovery: Arc::new(Wired),
        ..UiServices::in_memory()
    };
    let preferences = Arc::clone(&services.preferences);
    let app = TestAppContext::single();
    app.update(|cx| cx.set_global(services));
    let look = || app.update(|cx| Wiring::of(cx).recovery);
    assert_eq!(look(), RecoveryLook::AtStartup);
    preferences
        .save_recovery_preferences(RecoveryPreferences {
            scan_at_start: false,
        })
        .expect("kept in memory");
    assert_eq!(look(), RecoveryLook::OnRequest);
}

#[test]
fn a_safe_start_does_not_say_the_layout_is_saved() {
    use openrecord_application::ports::start_history::StartRecord;
    use openrecord_application::services::safe_mode::StartupMode;

    let mut services = UiServices {
        preferences_persistence: Persistence::Saved,
        ..UiServices::in_memory()
    };
    let app = TestAppContext::single();
    app.update(|cx| {
        cx.set_global(services.clone());
        assert_eq!(Wiring::of(cx).layout, Persistence::Saved);
    });
    services.startup.mode = StartupMode::decide(true, StartRecord::default());
    let wiring = app.update(|cx| {
        cx.set_global(services);
        Wiring::of(cx)
    });
    assert_eq!(wiring.layout, Persistence::Memory);
    let storage = said(&storage_facts(wiring), Language::English).join(" ");
    assert!(!storage.contains("workspace.json"), "{storage}");
}

/// A Settings view on `category` in a headless window, with `services`.
fn settings(
    services: UiServices,
    category: SettingsCategory,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(600.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(category, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx)
}

#[test]
fn the_three_pages_draw_with_the_in_memory_services() {
    for category in [
        SettingsCategory::General,
        SettingsCategory::Advanced,
        SettingsCategory::Privacy,
    ] {
        let (view, cx) = settings(UiServices::in_memory(), category);
        view.read_with(&cx, |view, _| assert_eq!(view.category(), category));
    }
}

/// A release feed that lists nothing; the test never checks.
struct NoReleases;

impl openrecord_application::ports::updates::ReleaseFeed for NoReleases {
    fn published(
        &self,
    ) -> Result<
        Vec<openrecord_application::ports::updates::PublishedRelease>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(Vec::new())
    }
}

#[test]
fn the_general_page_switch_saves_the_update_check_at_startup() {
    use openrecord_application::services::updates::{UpdateCheck, UpdatePlatform};
    use openrecord_domain::version::Version;

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    services.updates.check = Some(Arc::new(UpdateCheck::new(
        Arc::new(NoReleases),
        Version::new(1, 0, 0),
        UpdatePlatform::DownloadPage,
    )));
    let (view, mut cx) = settings(services, SettingsCategory::General);
    assert!(preferences.checks_for_updates().expect("readable"));
    let switch = view.update(&mut cx, |view, cx| view.focus.get("updates-switch", 0, cx));
    cx.update(|window, cx| window.focus(&switch, cx));
    cx.run_until_parked();
    // A key down and up on a focused element is a click.
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(!preferences.checks_for_updates().expect("readable"));
    view.read_with(&cx, |view, _| {
        assert_eq!(view.updates.error, None);
        assert_eq!(view.category(), SettingsCategory::General);
    });
}

#[test]
fn the_general_page_switch_turns_system_notifications_off_and_saves_it() {
    use crate::native::notifications::Notifications;

    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let services = UiServices {
        preferences: Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        ..UiServices::in_memory()
    };
    let (view, mut cx) = settings(services, SettingsCategory::General);
    // The window's notifications, as the shell makes them.
    let notifications = cx.update(|_, cx| cx.new(Notifications::from_services));
    cx.update(Window::simulate_next_frame);
    assert!(preferences.system_notifications().expect("readable"));
    let switch = view.update(&mut cx, |view, cx| {
        view.focus.get("system-notices-switch", 0, cx)
    });
    cx.update(|window, cx| window.focus(&switch, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("space").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    assert!(!preferences.system_notifications().expect("readable"));
    // The in-memory services have no notifier: off, and not available.
    assert_eq!(
        notifications.read_with(&cx, |n, _| n.system_notices()),
        (false, false)
    );
    let unseen = notifications.read_with(&cx, |n, _| n.centre().unseen());
    assert_eq!(unseen, 0, "saved: nothing to say");
}
