//! The General, Advanced and Privacy pages (TASK.md 11.7).
//!
//! General holds the one startup setting a port saves, the look for a
//! newer version (the same preference as the Updates page), says what
//! else happens at startup, and holds the switch of system notifications
//! (ADR-0247). Advanced holds the capability report, the settings backup
//! the graphics card and the threads (`processing.rs`, ADR-0345) and the
//! adaptive resource policy (`adaptive.rs`, ADR-0266); no port saves a log
//! level or a retention period. Privacy holds the
//! three telemetry consents (`telemetry_consent.rs`, ADR-0265) and what
//! the statistics measure (`statistics_choices.rs`, ADR-0369). Each says what is true
//! of this build, following the adapters the composition root wired
//! ([`Wiring`]); every statement was checked against the code, so keep
//! them true when the features land. The statements are catalog keys
//! (ADR-0118), said in the language of the frame that draws them.

use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, App, Context, Div, FontWeight, Role, Toggled};
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::startup_recovery::RecoveryStatus;
use openrecord_application::services::startup_recovery::scans_at_start;
use openrecord_domain::platform::PLATFORMS;

use super::super::shell::Shell;
use super::account_links::offers;
use super::accounts::sign_in_platforms;
use super::page::{column, fact_list, page_header, said};
use super::telemetry_consent::Question;
use super::{SettingsCategory, SettingsView};
use crate::components::{button, glass_panel, mark, section_header, toggle, ButtonKind};
use crate::locale::{self, fill, text, Key};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::{Persistence, ScenePersistence, UiServices};
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Corner radius of a switch, for its focus ring.
const SWITCH_RADIUS: f32 = 11.0;

/// What the pages are told about the adapters the composition root
/// wired, so that they say only what is true of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wiring {
    /// Where destinations and stream keys are kept.
    pub destinations: Persistence,
    /// Where preferences are kept.
    pub preferences: Persistence,
    /// Where the scene collection is kept.
    pub scenes: ScenePersistence,
    /// Where the layout is kept: saved beside saved preferences, in
    /// memory on a safe start (ADR-0265).
    pub layout: Persistence,
    /// Where the audio routing is kept: saved only when the composition
    /// root opened its file, which it does beside a saved destination
    /// list.
    pub audio_routing: Persistence,
    /// Record can run: a recorder is wired.
    pub records: bool,
    /// When this build looks for a newer version.
    pub updates: UpdateChecks,
    /// It installs updates from the app, where it can.
    pub installs_updates: bool,
    /// The recovery report of interrupted recordings is wired, and
    /// whether it is made at startup.
    pub recovery: RecoveryLook,
    /// Services that send or keep something of their own.
    pub also: Also,
    /// Whether a redacted crash log is written for each panic
    /// (ADR-0265).
    pub crash_logs: CrashLogs,
}

/// When Open Record looks for recordings cut short (ADR-0249).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecoveryLook {
    /// Never: nothing can be checked.
    Never,
    /// Only when the user presses Scan now.
    OnRequest,
    /// At startup too.
    AtStartup,
}

/// The wired services that contact a server or keep a file of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(super) struct Also {
    /// The chat has a platform to join (ADR-0255).
    pub chat: bool,
    /// A platform is set up for sign-in (ADR-0253).
    pub sign_in: bool,
    /// Plugins can be turned on (ADR-0256).
    pub plugins: bool,
    /// The trust file names a plugin registry (ADR-0320).
    pub registry: bool,
    /// Instant Delay runs (ADR-0258).
    pub delay: bool,
}

impl Also {
    /// What `services` hold of these.
    fn of(services: &UiServices) -> Self {
        Self {
            chat: !services.chat_providers.is_empty(),
            sign_in: sign_in_platforms(PLATFORMS)
                .iter()
                .any(|platform| offers(services.accounts.as_ref(), platform)),
            plugins: services.plugins.is_some(),
            registry: services.plugin_registry.is_some(),
            delay: services.instant_delay.is_some(),
        }
    }
}

/// Whether a build writes crash logs (ADR-0265).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CrashLogs {
    /// A redacted log for each panic, in the settings folder.
    Written,
    /// None: no settings folder, or the hook is not installed.
    NotWritten,
}

/// When a build looks for a newer version (ADR-0036).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UpdateChecks {
    /// Never: a development build, or one with no release version.
    Never,
    /// Only when the user presses Check now.
    OnRequest,
    /// At startup too.
    AtStartup,
}

impl Wiring {
    /// What the composition root wired, or the in-memory services when
    /// there are none.
    pub(super) fn of(cx: &App) -> Self {
        let Some(services) = cx.try_global::<UiServices>() else {
            return Self {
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
            };
        };
        let checks = services.updates.check.is_some();
        let updates = match (checks, services.preferences.checks_for_updates()) {
            (false, _) => UpdateChecks::Never,
            // The check at startup is on until the user turns it off.
            (true, Ok(true) | Err(_)) => UpdateChecks::AtStartup,
            (true, Ok(false)) => UpdateChecks::OnRequest,
        };
        Self {
            destinations: services.persistence,
            preferences: services.preferences_persistence,
            scenes: services.scenes.persistence,
            layout: if services.startup.mode.uses_saved_layout() {
                services.preferences_persistence
            } else {
                Persistence::Memory
            },
            audio_routing: if services.audio.routing.is_some() {
                services.persistence
            } else {
                Persistence::Memory
            },
            records: super::service_status::recorder(cx)
                .is_some_and(|status| !matches!(status, RecorderStatus::Unavailable { .. })),
            updates,
            installs_updates: checks && services.updates.installer.is_some(),
            recovery: match services.recovery.status() {
                RecoveryStatus::Unavailable { .. } => RecoveryLook::Never,
                _ if scans_at_start(services.preferences.as_ref()) => RecoveryLook::AtStartup,
                _ => RecoveryLook::OnRequest,
            },
            also: Also::of(services),
            crash_logs: if services.startup.crash_logs {
                CrashLogs::Written
            } else {
                CrashLogs::NotWritten
            },
        }
    }
}

/// What the General page says about startup, after its switch.
pub(super) fn startup_facts(wiring: Wiring) -> Vec<Key> {
    let mut facts = Vec::new();
    match wiring.recovery {
        RecoveryLook::Never => {}
        RecoveryLook::OnRequest => facts.push(Key::GeneralRecoveryOff),
        RecoveryLook::AtStartup => facts.push(Key::GeneralRecovery),
    }
    facts.push(match wiring.preferences {
        Persistence::Saved => Key::GeneralPrefsSaved,
        Persistence::Memory => Key::GeneralPrefsMemory,
    });
    facts
}

/// What Open Record sends from this computer, and when.
pub(super) fn network_facts(wiring: Wiring) -> Vec<Key> {
    let mut facts = vec![Key::PrivacyNoTelemetry];
    facts.push(match wiring.updates {
        UpdateChecks::Never => Key::PrivacyUpdatesNever,
        UpdateChecks::AtStartup => Key::PrivacyUpdatesAtStartup,
        UpdateChecks::OnRequest => Key::PrivacyUpdatesOnRequest,
    });
    if wiring.installs_updates {
        facts.push(Key::PrivacyInstaller);
    }
    facts.push(Key::PrivacyStreams);
    facts.push(Key::PrivacySources);
    // With a sign-in set up, the chat is joined and the titles are set
    // with the account connected to each channel.
    let chat = if wiring.also.sign_in {
        Key::PrivacyChatSignedIn
    } else {
        Key::PrivacyChat
    };
    for (wired, fact) in [
        (wiring.also.sign_in, Key::PrivacyStreamTitles),
        (wiring.also.chat, chat),
        (wiring.also.sign_in, Key::PrivacySignIn),
        (wiring.also.plugins, Key::PrivacyPlugins),
        (wiring.also.registry, Key::PrivacyRegistry),
    ] {
        if wired {
            facts.push(fact);
        }
    }
    facts
}

/// What Open Record keeps on this computer, and where.
pub(super) fn storage_facts(wiring: Wiring) -> Vec<Key> {
    let mut facts = vec![match wiring.destinations {
        Persistence::Saved => Key::PrivacyDestinationsSaved,
        Persistence::Memory => Key::PrivacyDestinationsMemory,
    }];
    // The sign-ins, the upload and the relay are kept beside them.
    if wiring.destinations == Persistence::Saved {
        if wiring.also.sign_in {
            facts.push(Key::PrivacySignInsSaved);
        }
        facts.push(Key::PrivacyUploadSaved);
    }
    facts.push(match wiring.preferences {
        Persistence::Saved => Key::PrivacyPrefsSaved,
        Persistence::Memory => Key::PrivacyPrefsMemory,
    });
    facts.push(match wiring.scenes {
        ScenePersistence::Saved => Key::PrivacyScenesSaved,
        ScenePersistence::Memory => Key::PrivacyScenesMemory,
    });
    if wiring.layout == Persistence::Saved {
        // The layout's file is opened beside the preferences, and only
        // then, never on a safe start; it can still fail to open on its
        // own.
        facts.push(Key::PrivacyLayoutSaved);
    }
    if wiring.audio_routing == Persistence::Saved {
        facts.push(Key::PrivacyRoutingSaved);
    }
    if wiring.records {
        facts.push(Key::PrivacyRecordings);
        if wiring.preferences == Persistence::Saved {
            facts.push(Key::PrivacyLibraryIndex);
        }
    }
    if wiring.also.delay {
        facts.push(Key::PrivacyDelayFile);
    }
    facts.push(Key::PrivacyKeysHidden);
    facts.push(match wiring.crash_logs {
        CrashLogs::Written => Key::PrivacyCrashLogs,
        CrashLogs::NotWritten => Key::PrivacyNoLogFile,
    });
    facts
}

/// Where the settings folder is on this system.
pub(super) const SETTINGS_FOLDER: Key = if cfg!(windows) {
    Key::AdvancedFolderWindows
} else if cfg!(target_os = "macos") {
    Key::AdvancedFolderMacos
} else {
    Key::AdvancedFolderXdg
};

/// What the Advanced page says.
pub(super) const ADVANCED_FACTS: &[Key] = &[
    Key::AdvancedLogs,
    Key::AdvancedNoConsole,
    SETTINGS_FOLDER,
    Key::AdvancedChosen,
];

/// What the Privacy page will hold.
pub(super) const PRIVACY_LATER: &[Key] = &[Key::PrivacyLater];

impl SettingsView {
    /// The General, Advanced or Privacy page; empty for the others.
    pub(super) fn render_info_page(
        &mut self,
        category: SettingsCategory,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let wiring = Wiring::of(cx);
        let language = locale::language(cx);
        // Made where it is drawn: the first header of a page build takes
        // the line about a missing service (`page::with_notice`).
        let header = || {
            page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            )
        };
        let in_this_build = text(Key::PageInThisBuild, language);
        let coming_later = text(Key::PageComingLater, language);
        let page = match category {
            SettingsCategory::General => return self.render_general(wiring, palette, cx),
            SettingsCategory::Advanced => column()
                .child(header())
                .child(fact_list(
                    in_this_build,
                    &said(ADVANCED_FACTS, language),
                    palette,
                ))
                .child(self.system_panel(palette, cx))
                .child(self.backup_panel(palette, cx))
                .child(self.processing_panel(palette, cx))
                .child(self.adaptive_panel(palette, cx)),
            SettingsCategory::Privacy => column()
                .child(header())
                .child(fact_list(
                    text(Key::PrivacySent, language),
                    &said(&network_facts(wiring), language),
                    palette,
                ))
                .child(fact_list(
                    text(Key::PrivacyKept, language),
                    &said(&storage_facts(wiring), language),
                    palette,
                ))
                .child(self.telemetry_section(Question::Reports, palette, cx))
                .child(self.telemetry_section(Question::Statistics, palette, cx))
                .child(self.telemetry_section(Question::Usage, palette, cx))
                .child(fact_list(
                    coming_later,
                    &said(PRIVACY_LATER, language),
                    palette,
                )),
            _ => column(),
        };
        page.into_any_element()
    }

    /// The General page: the update check at startup, what else happens
    /// at startup, and the running version.
    fn render_general(
        &mut self,
        wiring: Wiring,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let category = SettingsCategory::General;
        let language = locale::language(cx);
        let services = cx.try_global::<UiServices>().cloned();
        let mut startup = glass_panel(palette).child(section_header(
            text(Key::GeneralAtStartup, language),
            None,
            palette,
        ));
        // A build that never checks says so under the page title
        // (`service_notice.rs`).
        if let Some(services) = services
            .as_ref()
            .filter(|_| wiring.updates != UpdateChecks::Never)
        {
            startup = startup.child(self.startup_switch(services, palette, cx));
        }
        if let Some(error) = &self.updates.error {
            let error = fill(Key::UpdatesNotSaved, language, &[("reason", error)]);
            startup = startup.child(super::page::error_note(
                "general-updates-error",
                error,
                palette,
            ));
        }
        for fact in startup_facts(wiring) {
            startup = startup.child(div().child(text(fact, language)));
        }
        let version = services.as_ref().map(|services| {
            fill(
                Key::PageVersion,
                language,
                &[("version", &services.updates.version)],
            )
        });
        let mut page = column()
            .child(page_header(
                category.label_in(language),
                category.summary_in(language),
                palette,
            ))
            .child(self.language_section(palette, cx))
            .child(startup);
        if let Some(services) = &services {
            page = page.child(self.notifications_section(services, palette, cx));
        }
        page = page.child(self.welcome_section(palette, cx));
        if let Some(version) = version {
            page = page.child(
                glass_panel(palette)
                    .child(section_header(
                        text(Key::PageThisBuild, language),
                        None,
                        palette,
                    ))
                    .child(div().font_weight(FontWeight::MEDIUM).child(version)),
            );
        }
        page.into_any_element()
    }

    /// The first steps, to see again (ADR-0373).
    fn welcome_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let language = locale::language(cx);
        let focus = self.focus.get("welcome-again", 0, cx);
        let again = self
            .focusable(
                button(
                    "welcome-again",
                    text(Key::WelcomeAgain, language),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &focus,
                radius::MD,
                palette,
            )
            .debug_selector(|| "welcome-again".to_owned())
            .on_click(cx.listener(|view, _, _, cx| {
                let _ = view.shell.update(cx, Shell::show_welcome);
            }));
        glass_panel(palette)
            .child(section_header(
                text(Key::WelcomeName, language),
                None,
                palette,
            ))
            .child(div().child(text(Key::WelcomeAgainHelp, language)))
            .child(div().flex().child(again))
    }

    /// Turn the system notifications on or off at once, and save the
    /// switch on the background executor.
    pub(super) fn set_system_notices(&mut self, next: bool, cx: &mut Context<'_, Self>) {
        notifications::set_system_notices(next, cx);
        cx.notify();
        let Some(services) = cx.try_global::<UiServices>() else {
            return;
        };
        let store = Arc::clone(&services.preferences);
        let save = self.notice_saves.begin();
        cx.spawn(async move |this, cx| {
            let ordered = save.clone();
            let saved = cx
                .background_executor()
                .spawn(async move { ordered.run(|| store.save_system_notifications(next)) })
                .await;
            let _ = this.update(cx, |_, cx| {
                if !save.is_newest() {
                    return;
                }
                if let Some(Err(error)) = saved {
                    let reason = error.to_string();
                    let said = fill(
                        Key::GeneralSystemNoticesNotSaved,
                        locale::language(cx),
                        &[("reason", &reason)],
                    );
                    notifications::post(
                        Notification::new(NotificationTone::Failure, said).with_details(reason),
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The Notifications section of the General page (ADR-0247): the
    /// switch that lets background events reach the system while the
    /// window is not in front. It acts at once on the window's
    /// notifications and is saved on the background executor; a save
    /// that fails is said in a notification.
    fn notifications_section(
        &mut self,
        services: &UiServices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let (available, on) = notifications::system_notices(cx).unwrap_or_else(|| {
            (
                services.system_notifier.is_some(),
                services.preferences.system_notifications().unwrap_or(true),
            )
        });
        let focus = self.focus.get("system-notices-switch", 0, cx);
        let switch = self
            .focusable(
                toggle("system-notices", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::GeneralSystemNoticesName, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.set_system_notices(!on, cx)));
        let help = if available {
            Key::GeneralSystemNoticesHelp
        } else {
            Key::GeneralSystemNoticesUnavailable
        };
        let refused = self.notice_permission_line(palette, cx);
        glass_panel(palette)
            .child(section_header(
                text(Key::GeneralNotifications, language),
                None,
                palette,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(spacing::L))
                    .py(px(spacing::XS))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child({
                                let label = text(Key::GeneralSystemNotices, language);
                                // Settings search marks it (ADR-0208).
                                mark(label, div().font_weight(FontWeight::MEDIUM).child(label))
                            })
                            .child(
                                div()
                                    .id("system-notices-help")
                                    .text_size(px(font_size::CAPTION))
                                    .text_color(palette.text_faint)
                                    .child(text(help, language)),
                            ),
                    )
                    .child(switch),
            )
            .children(refused)
    }
}

#[cfg(test)]
#[path = "info_pages_tests.rs"]
mod tests;
