//! The registry's news on the Plugins page in a headless window, over the
//! registry and plugin host stand-ins: nothing is asked of the registry
//! before the user presses, and an update goes through the question of
//! every install. No network, no file.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{Entity, VisualTestContext};
use openrecord_application::ports::plugin_host::{PluginHostError, PluginStatus, SignatureState};
use openrecord_application::ports::plugin_registry::{
    PluginRegistryError, RegistryListing, RegistryShelf,
};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::services::plugin_news::PluginNews;
use openrecord_application::stand_ins::{InMemoryPluginHost, InMemoryPluginRegistry};
use openrecord_domain::plugin::{Capability, PluginId, PluginManifest, PluginVersion};

use super::manage::{Outcome, Question};
use super::news::news_text;
use super::tests::{click, page, plugin};
use super::*;

const NOTES: &str = "org.example.notes";
const CLOCK: &str = "org.example.clock";
const PACKAGE: &str = "downloaded-package";
/// The version offered; `plugin` gives 1.2.0.
const NEWER: PluginVersion = PluginVersion::new(1, 3, 0);

fn id(id: &str) -> PluginId {
    PluginId::parse(id).unwrap()
}

fn shelf(expired: bool) -> RegistryShelf {
    RegistryShelf {
        listings: vec![RegistryListing {
            id: id(NOTES),
            name: "Notes".into(),
            publisher: "Example".into(),
            summary: String::new(),
            category: None,
            version: NEWER,
            local_summary: std::collections::BTreeMap::new(),
            asks: Vec::new(),
        }],
        expired,
    }
}

struct Rig {
    registry: Arc<InMemoryPluginRegistry>,
    host: Arc<InMemoryPluginHost>,
    view: Entity<SettingsView>,
    cx: VisualTestContext,
}

impl Rig {
    /// The page over Clock and Notes, `kept` being the last list accepted.
    fn open(kept: Option<RegistryShelf>) -> Self {
        let registry = Arc::new(InMemoryPluginRegistry::default());
        if let Some(kept) = kept {
            registry.set_shelf(kept);
        }
        let host = Arc::new(InMemoryPluginHost::default());
        for of in [CLOCK, NOTES] {
            host.seed(plugin(of, PluginStatus::Disabled, &[], None));
        }
        let (view, cx) = page(UiServices {
            plugins: Some(Arc::new(PluginCatalog::new(
                host.clone(),
                PluginVersion::new(0, 1, 0),
            ))),
            plugin_registry: Some(registry.clone()),
            ..UiServices::in_memory()
        });
        Self {
            registry,
            host,
            view,
            cx,
        }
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

    /// Have the registry give a package of `of` at the version offered.
    fn offer(&self, of: &str) {
        self.host.add_package(
            PACKAGE,
            PluginManifest {
                version: NEWER,
                ..plugin(of, PluginStatus::Disabled, &[Capability::Notify], None).manifest
            },
            SignatureState::Registry,
        );
        self.registry.answer_download(Ok(PathBuf::from(PACKAGE)));
    }
}

#[test]
fn the_list_is_read_at_the_press_and_what_it_says_is_shown() {
    let mut rig = Rig::open(None);
    assert_eq!(rig.registry.calls().refreshes, 0, "opening reads nothing");
    assert!(!rig.drawn("plugins-news-org.example.notes"));
    rig.click("plugins-news-check");
    assert!(rig.drawn("plugins-news-failed"), "offline is said");

    rig.registry
        .withdraw(&id(CLOCK), PluginVersion::new(1, 2, 0));
    rig.registry.answer_refresh(Ok(shelf(false)));
    rig.click("plugins-news-check");
    assert_eq!(rig.registry.calls().refreshes, 2);
    assert!(!rig.drawn("plugins-news-failed"));
    assert!(rig.drawn("plugins-news-org.example.clock"));
    assert!(!rig.drawn("plugins-news-update-org.example.clock"));
    assert!(rig.drawn("plugins-news-org.example.notes"));
    assert!(rig.drawn("plugins-news-update-org.example.notes"));
    let calls = rig.host.calls();
    assert_eq!((calls.installs, calls.reviews), (0, 0));
    assert_eq!(rig.registry.calls().downloads.len(), 0);
}

#[test]
fn an_update_is_downloaded_at_the_press_and_installed_once_allowed() {
    let mut rig = Rig::open(Some(shelf(false)));
    rig.offer(NOTES);
    rig.click("plugins-news-update-org.example.notes");
    assert_eq!(rig.registry.calls().downloads, [(id(NOTES), NEWER)]);
    let Some(Question::Install { plan, row, .. }) = rig.question() else {
        panic!("the update is not shown");
    };
    assert_eq!(plan.shown.manifest.version, NEWER);
    assert_eq!(plan.added, [Capability::Notify]);
    let row = row.expect("for this plugin only");
    assert_eq!((row.id, row.news), (id(NOTES), true), "asked in the news");
    assert_eq!(rig.host.calls().installs, 0);
    // Cancel changes nothing, and the button is there again.
    rig.click("plugin-question-cancel");
    assert_eq!(rig.question(), None);
    rig.click("plugins-news-update-org.example.notes");
    // It runs as a program: the box first.
    rig.click("plugin-question-check");
    rig.click("plugin-question-confirm");
    assert_eq!(rig.host.calls().installs, 1);
    assert!(!rig.drawn("plugins-news-org.example.notes"), "current now");
}

#[test]
fn an_update_that_fails_or_is_another_plugin_installs_nothing() {
    let mut rig = Rig::open(Some(shelf(false)));
    rig.registry
        .answer_download(Err(PluginRegistryError::NotOffered));
    rig.click("plugins-news-update-org.example.notes");
    assert!(rig.drawn("plugins-news-failed"));
    assert_eq!(rig.question(), None);

    // The registry serves the package of another plugin.
    rig.offer(CLOCK);
    rig.click("plugins-news-update-org.example.notes");
    assert!(
        !rig.drawn("plugins-news-failed"),
        "the last failure is over"
    );
    assert_eq!(rig.question(), None);
    let outcome = |rig: &Rig| {
        rig.view.read_with(&rig.cx, |view, _| {
            let (_, outcome) = view.plugins.manage.outcome.clone().expect("said");
            outcome
        })
    };
    assert!(matches!(outcome(&rig), Outcome::OtherPlugin { .. }));
    rig.host.refuse_package(PACKAGE, PluginHostError::Untrusted);
    rig.click("plugins-news-update-org.example.notes");
    assert_eq!(
        outcome(&rig),
        Outcome::NotInstalled(PluginHostError::Untrusted)
    );
    assert_eq!(rig.host.calls().installs, 0);
}

#[test]
fn nothing_is_downloaded_from_a_list_out_of_date() {
    let mut rig = Rig::open(Some(shelf(true)));
    assert!(rig.drawn("plugins-news-org.example.notes"));
    rig.click("plugins-news-update-org.example.notes");
    assert_eq!(rig.registry.calls().downloads.len(), 0);
}

#[test]
fn without_a_registry_there_is_no_panel() {
    let host = Arc::new(InMemoryPluginHost::default());
    let (_view, mut cx) = page(UiServices {
        plugins: Some(Arc::new(PluginCatalog::new(
            host,
            PluginVersion::new(0, 1, 0),
        ))),
        ..UiServices::in_memory()
    });
    assert!(cx.debug_bounds("plugin-install").is_some());
    assert!(cx.debug_bounds("plugins-news-check").is_none());
}

#[test]
fn the_news_reads_as_sentences_in_each_language() {
    let news = PluginNews {
        id: id(NOTES),
        name: "Notes".into(),
        installed: PluginVersion::new(1, 2, 0),
        withdrawn: true,
        update: Some(NEWER),
    };
    assert_eq!(
        news_text(&news, Language::English),
        "The registry withdrew Notes 1.2.0. Open Record turned it off, and this version cannot \
         be turned on again. Notes 1.3.0 is available. You have version 1.2.0."
    );
    assert_eq!(
        news_text(&news, Language::French),
        "Le registre a retiré Notes 1.2.0. Open Record l’a désactivée, et cette version ne peut \
         plus être activée. Notes 1.3.0 est disponible. Vous avez la version 1.2.0."
    );
}
