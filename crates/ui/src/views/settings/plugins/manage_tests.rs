//! Installing, updating, going back and uninstalling from the Plugins
//! page in a headless window, over the plugin host stand-in and a file
//! dialog that answers at once: nothing changes before the user allows
//! it, and each refusal is said with its reason. No plugin runs and no
//! file is read.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Entity, VisualTestContext};
use openrecord_application::ports::plugin_host::{
    InstalledPlugin, PluginHostError, PluginStatus, PluginTrust, SignatureState,
};
use openrecord_application::stand_ins::InMemoryPluginHost;
use openrecord_domain::plugin::{Capability, PluginId, PluginKind, PluginManifest, PluginVersion};

use super::manage::{package_why_text, Outcome, Question};
use super::manage_panels::{review_lines, UPDATE_FOCUS};
use super::tests::{click, page_with, plugin};
use super::*;
use crate::native::file_dialog::{FakeFileDialogs, OpenRequest, Picked};

const NOTES: &str = "org.example.notes";
const PACKAGE: &str = "openrecord-plugin.json";

/// The manifest of version 1.`minor` of the plugin.
fn manifest(minor: u32, asked: &[Capability]) -> PluginManifest {
    PluginManifest {
        version: PluginVersion::new(1, minor, 0),
        ..plugin(NOTES, PluginStatus::Disabled, asked, None).manifest
    }
}

struct Rig {
    host: Arc<InMemoryPluginHost>,
    dialogs: Rc<FakeFileDialogs>,
    view: Entity<SettingsView>,
    cx: VisualTestContext,
}

impl Rig {
    fn new(installed: &[InstalledPlugin]) -> Self {
        let (host, view, mut cx) = page_with(installed);
        let dialogs = cx.update(|_, cx| FakeFileDialogs::install(cx));
        Self {
            host,
            dialogs,
            view,
            cx,
        }
    }

    /// Have the next dialog pick a package holding `manifest`.
    fn offer(&self, manifest: PluginManifest) {
        self.host
            .add_package(PACKAGE, manifest, SignatureState::TrustedKey);
        self.pick();
    }

    fn pick(&self) {
        self.dialogs
            .answer_open(Picked::Chosen(vec![PathBuf::from(PACKAGE)]));
    }

    fn click(&mut self, selector: &'static str) {
        click(&mut self.cx, selector);
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.update(gpui::Window::simulate_next_frame);
        self.cx.debug_bounds(selector).is_some()
    }

    fn question(&self) -> Option<Question> {
        self.view
            .read_with(&self.cx, |view, _| view.plugins.manage.question.clone())
    }

    fn outcome(&self) -> Option<Outcome> {
        self.view.read_with(&self.cx, |view, _| {
            assert_eq!(view.plugins.manage.task, None, "nothing under way");
            view.plugins
                .manage
                .outcome
                .as_ref()
                .map(|(_, outcome)| outcome.clone())
        })
    }

    fn listed(&self) -> Vec<InstalledPlugin> {
        self.view
            .read_with(&self.cx, |view, _| match &view.plugins.listing {
                Listing::Read(plugins) => plugins.clone(),
                other => panic!("not read: {other:?}"),
            })
    }

    fn untouched(&self) {
        assert_eq!(self.host.calls().installs, 0);
        assert_eq!(self.host.calls().reviews, 0, "nothing was staged");
    }
}

#[test]
fn a_plugin_is_installed_only_after_it_is_shown_and_allowed() {
    let mut rig = Rig::new(&[]);
    rig.offer(manifest(0, &[Capability::Notify, Capability::SwitchScenes]));
    rig.click("plugin-install");
    // One file, through the system's dialog.
    let request = rig.dialogs.opened();
    assert_eq!(request, [OpenRequest::file("Check")]);
    let Some(Question::Install { plan, ticked, .. }) = rig.question() else {
        panic!("the package is not shown: {:?}", rig.outcome());
    };
    assert!(!ticked);
    let (facts, permissions) = review_lines(&plan, Language::English);
    assert_eq!(
        facts,
        [
            "By Example, version 1.0.0",
            "Identifier: org.example.notes",
            "Signed with a key you trust, listed as Example.",
            "It is installed turned off. You turn it on in the list below.",
        ]
    );
    // Elevated first.
    assert_eq!(permissions, ["Switch the live scene", "Show notifications"]);
    // It runs as a program: installing waits for the box.
    rig.click("plugin-question-confirm");
    rig.untouched();
    rig.click("plugin-question-check");
    rig.untouched();
    rig.click("plugin-question-confirm");
    assert_eq!(
        rig.outcome(),
        Some(Outcome::Installed {
            name: plan.shown.manifest.name.clone(),
            version: PluginVersion::new(1, 0, 0),
            on: false,
        })
    );
    assert!(rig.drawn("plugins-outcome"));
    let listed = rig.listed();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, PluginStatus::Disabled);
    assert_eq!(rig.host.calls().enables, 0, "installing turns nothing on");
}

#[test]
fn a_sandboxed_plugin_says_so_before_it_is_installed_and_needs_no_box() {
    let mut rig = Rig::new(&[]);
    // A program first, which does not say it.
    rig.offer(manifest(0, &[Capability::Notify]));
    rig.click("plugin-install");
    assert!(rig.drawn("plugin-question"));
    assert!(!rig.drawn("plugin-question-sandboxed"));
    rig.click("plugin-question-cancel");

    let sandboxed = PluginManifest {
        kind: PluginKind::Component,
        ..manifest(0, &[Capability::Notify])
    };
    rig.host.replace_package(PACKAGE, &sandboxed);
    rig.pick();
    rig.click("plugin-install");
    assert!(rig.drawn("plugin-question-sandboxed"));
    rig.click("plugin-question-confirm");
    assert_eq!(rig.host.calls().installs, 1);
    assert_eq!(rig.listed()[0].manifest.kind, PluginKind::Component);
}

#[test]
fn cancelling_the_dialog_or_the_question_installs_nothing() {
    let mut rig = Rig::new(&[]);
    // The dialog is cancelled.
    rig.click("plugin-install");
    assert_eq!((rig.question(), rig.outcome()), (None, None));
    // The question is, with its button, then with Escape.
    rig.offer(manifest(0, &[Capability::Notify]));
    rig.click("plugin-install");
    assert!(rig.drawn("plugin-question"));
    rig.click("plugin-question-cancel");
    assert!(!rig.drawn("plugin-question"));
    rig.pick();
    rig.click("plugin-install");
    assert!(rig.question().is_some());
    rig.cx.simulate_keystrokes("escape");
    rig.cx.run_until_parked();
    assert_eq!((rig.question(), rig.outcome()), (None, None));
    rig.untouched();
    // The dialog did not open: said, and the page goes on.
    rig.dialogs.answer_open(Picked::Failed);
    rig.click("plugin-install");
    assert_eq!(rig.outcome(), Some(Outcome::NoDialog));
    rig.pick();
    rig.click("plugin-install");
    assert!(rig.question().is_some());
}

#[test]
fn each_refused_package_is_said_with_its_reason_and_never_asked_about() {
    let mut rig = Rig::new(&[]);
    for (error, reason) in [
        (PluginHostError::Unsigned, "it is not signed"),
        (
            PluginHostError::Untrusted,
            "it is not signed with a key you trust",
        ),
        (
            PluginHostError::Revoked,
            "the registry withdrew this version",
        ),
        (PluginHostError::Damaged, "was changed after it was signed"),
        (PluginHostError::NewerFormat, "newer version of Open Record"),
        (
            PluginHostError::Invalid,
            "this is not an Open Record plugin",
        ),
    ] {
        rig.host.refuse_package(PACKAGE, error);
        rig.pick();
        rig.click("plugin-install");
        assert_eq!(rig.question(), None);
        let outcome = rig.outcome().expect("the refusal is said");
        assert_eq!(outcome, Outcome::NotInstalled(error));
        assert!(outcome.is_failure());
        let said = outcome.said(Language::English);
        assert!(said.starts_with("Nothing was installed: "), "{said}");
        assert!(said.contains(reason), "{said}");
        assert!(rig.drawn("plugins-outcome"));
        rig.untouched();
    }
}

#[test]
fn a_running_plugin_is_updated_from_its_row_with_its_new_permissions_marked() {
    let running = plugin(NOTES, PluginStatus::Running, &[Capability::Notify], None);
    let mut rig = Rig::new(std::slice::from_ref(&running));
    rig.offer(manifest(3, &[Capability::Notify, Capability::SwitchScenes]));
    rig.click("plugin-update-org.example.notes");
    let Some(Question::Install { plan, row, .. }) = rig.question() else {
        panic!("not shown: {:?}", rig.outcome());
    };
    assert_eq!(row.map(|row| row.id), Some(running.manifest.id.clone()));
    let (facts, permissions) = review_lines(&plan, Language::English);
    assert_eq!(
        facts[3..],
        [
            "Version 1.2.0 is kept to go back to.",
            "It is on: it is stopped first, then started again.",
        ]
    );
    assert_eq!(
        permissions,
        ["Switch the live scene (new)", "Show notifications"]
    );
    rig.click("plugin-question-check");
    rig.click("plugin-question-confirm");
    let listed = rig.listed();
    assert_eq!(listed[0].manifest.version, PluginVersion::new(1, 3, 0));
    assert_eq!(listed[0].previous, Some(running.manifest.version));
    assert!(matches!(
        rig.outcome(),
        Some(Outcome::Installed { on: true, .. })
    ));
}

#[test]
fn the_row_of_a_plugin_refuses_the_package_of_another() {
    let other = plugin("org.example.other", PluginStatus::Disabled, &[], None);
    let mut rig = Rig::new(std::slice::from_ref(&other));
    rig.offer(manifest(0, &[]));
    rig.click("plugin-update-org.example.other");
    assert_eq!(rig.question(), None);
    let outcome = rig.outcome().unwrap();
    assert_eq!(
        outcome.said(Language::English),
        "Nothing was installed: this file is for Plugin org.example.notes, not for Plugin \
         org.example.other."
    );
    rig.untouched();
}

#[test]
fn going_back_asks_first_and_says_when_the_plugin_stays_off() {
    let mut rig = Rig::new(&[]);
    // 1.0 asks for more than 1.1, which replaces it.
    for (minor, asked) in [
        (0, &[Capability::Notify, Capability::SwitchScenes][..]),
        (1, &[Capability::Notify]),
    ] {
        rig.host.replace_package(PACKAGE, &manifest(minor, asked));
        rig.offer(manifest(minor, asked));
        rig.click("plugin-install");
        rig.click("plugin-question-check");
        rig.click("plugin-question-confirm");
    }
    assert_eq!(
        rig.listed()[0].manifest.version,
        PluginVersion::new(1, 1, 0)
    );
    rig.click("plugin-roll-back-org.example.notes");
    assert!(matches!(rig.question(), Some(Question::RollBack { .. })));
    assert_eq!(
        rig.listed()[0].manifest.version,
        PluginVersion::new(1, 1, 0)
    );
    rig.click("plugin-question-confirm");
    let listed = rig.listed();
    assert_eq!(listed[0].manifest.version, PluginVersion::new(1, 0, 0));
    assert_eq!(listed[0].status, PluginStatus::Disabled);
    assert!(matches!(rig.outcome(), Some(Outcome::RolledBackOff { .. })));
    // Turning it on shows every permission and is still refused: the
    // reason says what allows them.
    rig.click("plugin-turn-org.example.notes");
    rig.click("plugin-consent-check");
    rig.click("plugin-consent-allow");
    let refused = rig
        .view
        .read_with(&rig.cx, |view, _| view.plugins.refused.clone())
        .expect("the refusal is said");
    assert_eq!(refused.error, PluginHostError::NotGranted);
    assert!(why_text(refused.error, Language::English).contains("Install it again from its file"));
    assert!(why_text(refused.error, Language::French).contains("Réinstallez-la depuis son fichier"));
    // No version is kept any more: nothing to go back to.
    assert!(!rig.drawn("plugin-roll-back-org.example.notes"));
    assert!(rig.drawn("plugin-uninstall-org.example.notes"));
}

#[test]
fn uninstalling_asks_first_and_keeps_the_data_unless_told() {
    for delete_data in [false, true] {
        let mut rig = Rig::new(&[plugin(NOTES, PluginStatus::Running, &[], None)]);
        rig.click("plugin-uninstall-org.example.notes");
        assert!(rig.drawn("plugin-question"));
        assert_eq!(rig.listed().len(), 1);
        if delete_data {
            rig.click("plugin-question-check");
        }
        rig.click("plugin-question-confirm");
        assert_eq!(rig.listed(), []);
        let outcome = rig.outcome().unwrap();
        assert!(
            matches!(outcome, Outcome::Uninstalled { data, .. } if data == delete_data),
            "{outcome:?}"
        );
        let id = PluginId::parse(NOTES).unwrap();
        let deleted = if delete_data { vec![id] } else { Vec::new() };
        assert_eq!(rig.host.deleted_data(), deleted);
    }
}

#[test]
fn a_user_who_trusts_no_publisher_is_told_before_picking() {
    let mut rig = Rig::new(&[]);
    assert!(rig.drawn("plugins-no-trust"));
    rig.host.set_trust(PluginTrust {
        publishers: 1,
        ..PluginTrust::default()
    });
    rig.view.update(&mut rig.cx, |_, cx| cx.notify());
    rig.cx.run_until_parked();
    assert!(!rig.drawn("plugins-no-trust"));
}

#[test]
fn a_trust_file_that_cannot_be_read_is_said_as_such() {
    let mut rig = Rig::new(&[]);
    assert!(!rig.drawn("plugins-trust-unreadable"));
    rig.host.set_trust(PluginTrust {
        unreadable: true,
        ..PluginTrust::default()
    });
    rig.view.update(&mut rig.cx, |_, cx| cx.notify());
    rig.cx.run_until_parked();
    assert!(rig.drawn("plugins-trust-unreadable"));
    // Not "you trust no publisher yet": the user listed some.
    assert!(!rig.drawn("plugins-no-trust"));
}

#[test]
fn a_plugin_whose_files_are_lost_is_shown_and_can_be_uninstalled() {
    let mut rig = Rig::new(&[]);
    rig.host.lose_files(PluginId::parse(NOTES).unwrap());
    rig.view
        .update(&mut rig.cx, |view, cx| view.read_plugins(cx));
    rig.cx.run_until_parked();
    assert_eq!(rig.listed(), []);
    assert!(rig.drawn("plugin-org.example.notes"));
    rig.click("plugin-uninstall-org.example.notes");
    assert!(rig.drawn("plugin-question"));
    // Escape closes it, as in any row.
    rig.cx.simulate_keystrokes("escape");
    rig.cx.run_until_parked();
    assert_eq!(rig.question(), None);
    rig.click("plugin-uninstall-org.example.notes");
    rig.click("plugin-question-check");
    rig.click("plugin-question-confirm");
    assert_eq!(
        rig.outcome(),
        Some(Outcome::Uninstalled {
            name: NOTES.into(),
            data: true,
        })
    );
    assert!(!rig.drawn("plugin-org.example.notes"));
}

#[test]
fn a_question_gives_the_focus_back_to_the_button_that_asked_it() {
    let mut rig = Rig::new(&[plugin(NOTES, PluginStatus::Disabled, &[], None)]);
    rig.offer(manifest(3, &[]));
    rig.click("plugin-update-org.example.notes");
    rig.click("plugin-question-cancel");
    rig.cx.update(gpui::Window::simulate_next_frame);
    rig.cx.run_until_parked();
    let update = rig
        .view
        .read_with(&rig.cx, |view, _| view.focus.existing(UPDATE_FOCUS, 0));
    let focused = rig.cx.update(|window, cx| window.focused(cx));
    assert!(focused.is_some());
    assert_eq!(focused, update);
}

#[test]
fn every_outcome_is_said_in_each_language() {
    let name = || "Notes".to_owned();
    let version = PluginVersion::new(1, 2, 0);
    let error = PluginHostError::Storage;
    let every = [
        Outcome::Installed {
            name: name(),
            version,
            on: false,
        },
        Outcome::Installed {
            name: name(),
            version,
            on: true,
        },
        Outcome::RolledBack {
            name: name(),
            version,
        },
        Outcome::RolledBackOff { name: name() },
        Outcome::Uninstalled {
            name: name(),
            data: false,
        },
        Outcome::Uninstalled {
            name: name(),
            data: true,
        },
        Outcome::NotInstalled(error),
        Outcome::OtherPlugin {
            name: name(),
            other: "Other".into(),
        },
        Outcome::NoDialog,
        Outcome::NotRolledBack {
            name: name(),
            error,
        },
        Outcome::NotUninstalled {
            name: name(),
            error,
        },
    ];
    for language in Language::ALL {
        let said: Vec<String> = every.iter().map(|outcome| outcome.said(language)).collect();
        for (at, line) in said.iter().enumerate() {
            assert!(line.ends_with('.'), "{line}");
            assert!(!line.contains('{'), "a slot left empty: {line}");
            assert!(!said[..at].contains(line), "{line} said twice");
        }
    }
    assert_ne!(
        package_why_text(PluginHostError::Damaged, Language::French),
        why_text(PluginHostError::Damaged, Language::French)
    );
}
