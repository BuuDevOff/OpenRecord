//! The General, Advanced and Privacy pages (TASK.md 11.7).
//!
//! General holds the one startup setting a port saves, the look for a
//! newer version (the same preference as the Updates page), and says what
//! else happens at startup. Advanced and Privacy show no control: no port
//! saves a thread count, a GPU choice, a log level or a retention period,
//! and Open Record has no telemetry to turn off. Each says what is true
//! of this build, following the adapters the composition root wired
//! ([`Wiring`]); every statement was checked against the code, so keep
//! them true when the features land.

use gpui::{div, prelude::*, AnyElement, App, Context, FontWeight};
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_application::ports::startup_recovery::RecoveryStatus;

use super::page::{column, fact_list, note, page_header};
use super::updates::NEVER_CHECKS;
use super::{SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header};
use crate::services::{Persistence, ScenePersistence, UiServices};
use crate::theme::Palette;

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
    /// The recovery report of interrupted recordings is wired.
    pub recovery: bool,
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
                audio_routing: Persistence::Memory,
                records: false,
                updates: UpdateChecks::Never,
                installs_updates: false,
                recovery: false,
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
            audio_routing: if services.audio.routing.is_some() {
                services.persistence
            } else {
                Persistence::Memory
            },
            records: !matches!(
                services.recorder.status(),
                RecorderStatus::Unavailable { .. }
            ),
            updates,
            installs_updates: checks && services.updates.installer.is_some(),
            recovery: !matches!(
                services.recovery.status(),
                RecoveryStatus::Unavailable { .. }
            ),
        }
    }
}

/// What the General page says about startup, after its switch.
pub(super) fn startup_facts(wiring: Wiring) -> Vec<&'static str> {
    let mut facts = Vec::new();
    if wiring.recovery {
        facts.push(
            "Open Record looks for recordings cut short and offers to repair them; the \
             Recovery page says what it found.",
        );
    }
    facts.push(match wiring.preferences {
        Persistence::Saved => {
            "The appearance and the other preferences are read from your settings folder."
        }
        Persistence::Memory => {
            "Preferences are not saved in this session, so Open Record starts with the defaults."
        }
    });
    facts
}

/// What Open Record sends from this computer, and when.
pub(super) fn network_facts(wiring: Wiring) -> Vec<&'static str> {
    let mut facts = vec![
        "Open Record collects no telemetry: it sends no usage data, crash report or log anywhere.",
    ];
    facts.push(match wiring.updates {
        UpdateChecks::Never => {
            "This build never looks for updates, so it opens no connection on its own."
        }
        UpdateChecks::AtStartup => {
            "When it starts, Open Record asks GitHub for its list of releases, with no account, \
             token or identifier. The General and Updates pages turn this off."
        }
        UpdateChecks::OnRequest => {
            "Open Record does not look for updates when it starts; Check now on the Updates \
             page asks GitHub once, with no account, token or identifier."
        }
    });
    if wiring.installs_updates {
        facts.push("An installer is downloaded only when you press Update.");
    }
    facts.push(
        "Streams go only to the channels you turn on, and only once you press Go Live; a \
         stream key is sent only to its own server.",
    );
    facts
}

/// What Open Record keeps on this computer, and where.
pub(super) fn storage_facts(wiring: Wiring) -> Vec<&'static str> {
    let mut facts = vec![match wiring.destinations {
        Persistence::Saved => {
            "Destinations are saved in destinations.json in your settings folder, stream keys \
             in the system credential store."
        }
        Persistence::Memory => "Destinations and stream keys are lost when Open Record closes.",
    }];
    facts.push(match wiring.preferences {
        Persistence::Saved => {
            "Preferences, such as the appearance and the recordings folder, are saved in \
             preferences.json in your settings folder."
        }
        Persistence::Memory => "Preferences reset when Open Record closes.",
    });
    facts.push(match wiring.scenes {
        ScenePersistence::Saved => "Scenes are saved in scenes.json in your settings folder.",
        ScenePersistence::Memory => "Scenes are lost when Open Record closes.",
    });
    if wiring.preferences == Persistence::Saved {
        // The layout's file is opened beside the preferences, and only
        // then; it can still fail to open on its own.
        facts.push(
            "The layout of the Production tab is saved in workspace.json in your settings \
             folder, unless that file could not be opened.",
        );
    }
    if wiring.audio_routing == Persistence::Saved {
        facts.push("The audio routing is saved in audio-routing.json in your settings folder.");
    }
    if wiring.records {
        facts.push(
            "Recordings go to the folder shown on the Recording page; a recovery journal is \
             written beside each one so that a recording cut short can be repaired.",
        );
    }
    facts.extend([
        "Stream keys stay hidden until you press Show and are never copied.",
        "Logs go to standard output only: Open Record writes no log file.",
    ]);
    facts
}

/// Where the settings folder is on this system.
pub(super) const SETTINGS_FOLDER: &str = if cfg!(windows) {
    "Your settings folder is %LOCALAPPDATA%\\OpenRecord; the OPENRECORD_CONFIG_DIR variable \
     replaces it."
} else if cfg!(target_os = "macos") {
    "Your settings folder is ~/Library/Application Support/OpenRecord; the \
     OPENRECORD_CONFIG_DIR variable replaces it."
} else {
    "Your settings folder is $XDG_CONFIG_HOME/openrecord, or ~/.config/openrecord; the \
     OPENRECORD_CONFIG_DIR variable replaces it."
};

/// What the Advanced page says.
pub(super) const ADVANCED_FACTS: &[&str] = &[
    "Logs go to standard output. RUST_LOG sets their level: info, and debug for Open Record, \
     when it is not set.",
    "A Windows release build has no console, so its logs are not shown.",
    SETTINGS_FOLDER,
    "The capture, the encoder and the frame size are chosen for this computer; the Output and \
     Video pages say which.",
];

/// What the Advanced page will hold.
pub(super) const ADVANCED_LATER: &[&str] = &["Threads, a choice of GPU and diagnostics."];

/// What the Privacy page will hold.
pub(super) const PRIVACY_LATER: &[&str] = &["Opt-in crash reports and data retention."];

impl SettingsView {
    /// The General, Advanced or Privacy page; empty for the others.
    pub(super) fn render_info_page(
        &mut self,
        category: SettingsCategory,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let wiring = Wiring::of(cx);
        let header = page_header(category.label(), category.summary(), palette);
        let page = match category {
            SettingsCategory::General => return self.render_general(wiring, palette, cx),
            SettingsCategory::Advanced => column()
                .child(header)
                .child(fact_list("In this build", ADVANCED_FACTS, palette))
                .child(fact_list("Coming later", ADVANCED_LATER, palette)),
            SettingsCategory::Privacy => column()
                .child(header)
                .child(fact_list(
                    "Sent from this computer",
                    &network_facts(wiring),
                    palette,
                ))
                .child(fact_list(
                    "Kept on this computer",
                    &storage_facts(wiring),
                    palette,
                ))
                .child(fact_list("Coming later", PRIVACY_LATER, palette)),
            _ => div(),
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
        let services = cx.try_global::<UiServices>().cloned();
        let mut startup = glass_panel(palette).child(section_header("At startup", None, palette));
        match &services {
            Some(services) if wiring.updates != UpdateChecks::Never => {
                startup = startup.child(self.startup_switch(services, palette, cx));
            }
            _ => startup = startup.child(note(NEVER_CHECKS, palette)),
        }
        if let Some(error) = &self.updates.error {
            startup = startup.child(super::page::error_note(
                "general-updates-error",
                error.clone(),
                palette,
            ));
        }
        for fact in startup_facts(wiring) {
            startup = startup.child(div().child(fact));
        }
        let version = services
            .as_ref()
            .map(|services| format!("Open Record {}", services.updates.version));
        let mut page = column()
            .child(page_header(category.label(), category.summary(), palette))
            .child(self.language_section(palette, cx))
            .child(startup);
        if let Some(version) = version {
            page = page.child(
                glass_panel(palette)
                    .child(section_header("This build", None, palette))
                    .child(div().font_weight(FontWeight::MEDIUM).child(version)),
            );
        }
        page.into_any_element()
    }
}

#[cfg(test)]
#[path = "info_pages_tests.rs"]
mod tests;
