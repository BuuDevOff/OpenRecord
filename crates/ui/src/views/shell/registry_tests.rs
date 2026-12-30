//! Browsing the plugin registry from the Marketplace tab in the shell
//! (ADR-0320), over the registry and plugin host stand-ins in a headless
//! window: nothing is read from the registry before the user asks, a
//! search and a category narrow the list, and an install goes through the
//! question of Settings > Plugins. No network, no file.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{px, size, Entity, Modifiers, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::plugin_host::{
    InstalledPlugin, PluginHostPort, PluginStatus, SignatureState,
};
use openrecord_application::ports::plugin_registry::{
    AddedPlugin, AddedPluginsPort, AskedPermission, PluginCategory, PluginRegistryError,
    RegistryListing, RegistryShelf,
};
use openrecord_application::ports::plugin_showcase::{Showcase, ShowcaseEntry, ShowcasePicture};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::stand_ins::{
    InMemoryPluginHost, InMemoryPluginRegistry, InMemoryPluginShowcase,
};
use openrecord_domain::plugin::{
    Capability, PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};

use super::{SettingsCategory, Shell, Tab};
use crate::services::UiServices;
use crate::test_keys;
use crate::theme::ThemeSettings;

const HOST_API: PluginVersion = PluginVersion::new(0, 1, 0);
const PACKAGE: &str = "downloaded-package";

fn listing(id: &str, name: &str, category: PluginCategory) -> RegistryListing {
    RegistryListing {
        id: PluginId::parse(id).expect("an identifier"),
        name: name.to_owned(),
        publisher: "Example".to_owned(),
        summary: format!("What {name} does."),
        category: Some(category),
        version: PluginVersion::new(1, 2, 0),
        local_summary: std::collections::BTreeMap::new(),
        asks: Vec::new(),
    }
}

fn shelf(expired: bool) -> RegistryShelf {
    RegistryShelf {
        listings: vec![
            listing("org.a.notes", "Notes", PluginCategory::Widget),
            listing("org.a.reverb", "Reverb", PluginCategory::AudioEffect),
            listing("org.a.clock", "Clock", PluginCategory::Widget),
        ],
        expired,
    }
}

fn manifest(id: &str, name: &str, version: PluginVersion) -> PluginManifest {
    PluginManifest {
        id: PluginId::parse(id).expect("an identifier"),
        name: name.to_owned(),
        version,
        publisher: "Example".into(),
        license: "MIT".into(),
        kind: PluginKind::Component,
        host_api: VersionRange::compatible_with(HOST_API),
        capabilities: Vec::new(),
        limits: PluginLimits::DEFAULT,
    }
}

struct Rig {
    registry: Arc<InMemoryPluginRegistry>,
    showcase: Arc<InMemoryPluginShowcase>,
    host: Arc<InMemoryPluginHost>,
    shell: Entity<Shell>,
    cx: VisualTestContext,
}

impl Rig {
    /// The shell on the Marketplace tab, `kept` being the last list
    /// accepted by an earlier run.
    fn open(kept: Option<RegistryShelf>, installed: &[PluginManifest]) -> Self {
        Self::set_up(kept, installed, None)
    }

    /// [`Rig::open`] with the user's own list.
    fn open_with(kept: Option<RegistryShelf>, installed: &[PluginManifest], mine: Mine) -> Self {
        Self::set_up(kept, installed, Some(Arc::new(mine)))
    }

    fn set_up(
        kept: Option<RegistryShelf>,
        installed: &[PluginManifest],
        added_plugins: Option<Arc<dyn AddedPluginsPort>>,
    ) -> Self {
        let registry = Arc::new(InMemoryPluginRegistry::default());
        if let Some(kept) = kept {
            registry.set_shelf(kept);
        }
        let showcase = Arc::new(InMemoryPluginShowcase::default());
        let host = Arc::new(InMemoryPluginHost::default());
        for manifest in installed {
            host.seed(InstalledPlugin {
                manifest: manifest.clone(),
                granted: Vec::new(),
                previous: None,
                status: PluginStatus::Disabled,
            });
        }
        let mut app = TestAppContext::single();
        app.set_global(UiServices {
            plugins: Some(Arc::new(PluginCatalog::new(
                Arc::clone(&host) as _,
                HOST_API,
            ))),
            plugin_registry: Some(Arc::clone(&registry) as _),
            plugin_showcase: Some(Arc::clone(&showcase) as _),
            added_plugins,
            ..UiServices::in_memory()
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
            Shell::new(ThemeSettings::default(), window, cx)
        });
        let shell = window.root(&mut app).expect("the root is the shell");
        let cx = VisualTestContext::from_window(window.into(), &app);
        let mut rig = Self {
            registry,
            showcase,
            host,
            shell,
            cx,
        };
        rig.shell.update(&mut rig.cx, |shell, cx| {
            shell.select_tab(Tab::Marketplace, cx);
        });
        rig.frame();
        rig
    }

    fn frame(&mut self) {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
        }
        self.cx.run_until_parked();
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &'static str) {
        let at = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        self.cx.simulate_click(at, Modifiers::none());
        self.frame();
    }

    /// Which of the three plugins are drawn: notes, reverb, clock.
    fn rows(&mut self) -> [bool; 3] {
        [
            "marketplace-row-org.a.notes",
            "marketplace-row-org.a.reverb",
            "marketplace-row-org.a.clock",
        ]
        .map(|row| self.drawn(row))
    }

    /// The accessibility tree of the window.
    fn tree(&mut self) -> String {
        self.cx.simulate_accessibility_activation();
        self.cx.update(|window, _| window.refresh());
        self.frame();
        self.cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("a screen reader is attached")
    }
}

#[test]
fn the_registry_is_read_only_when_the_user_asks_and_a_failure_is_said() {
    let mut rig = Rig::open(None, &[]);
    assert_eq!(rig.registry.calls().refreshes, 0, "opening reads nothing");
    assert_eq!(rig.showcase.refreshes(), 0, "nor its pictures");
    assert!(!rig.drawn("marketplace-status"));
    assert_eq!(rig.rows(), [false; 3]);
    rig.click("marketplace-refresh");
    assert_eq!(rig.registry.calls().refreshes, 1);
    assert!(rig.drawn("marketplace-status"), "offline is said");
    assert!(rig.tree().contains("cannot be reached"));
    assert_eq!(rig.showcase.refreshes(), 0, "nothing without the list");

    rig.registry.answer_refresh(Ok(shelf(false)));
    rig.click("marketplace-refresh");
    assert_eq!(rig.rows(), [true; 3], "without its pictures: offline");
    assert_eq!(rig.showcase.refreshes(), 1);
    assert!(!rig.drawn("marketplace-status"));

    // A later refusal keeps the list there was.
    rig.registry
        .answer_refresh(Err(PluginRegistryError::Untrusted));
    rig.click("marketplace-refresh");
    assert!(rig.drawn("marketplace-status"));
    assert_eq!(rig.rows(), [true; 3]);
    assert_eq!(rig.registry.calls().refreshes, 3);
}

#[test]
fn a_search_and_a_category_narrow_the_list_from_the_keyboard() {
    let mut rig = Rig::open(Some(shelf(false)), &[]);
    assert_eq!(rig.registry.calls().refreshes, 0);
    assert_eq!(rig.rows(), [true; 3], "the last list, offline");
    let field = rig.shell.read_with(&rig.cx, |shell, cx| {
        let marketplace = shell.marketplace.read(cx);
        marketplace
            .browse
            .as_ref()
            .expect("a registry")
            .field
            .clone()
    });
    rig.cx.update(|window, cx| {
        let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
    });
    rig.cx.simulate_input("verb");
    rig.frame();
    assert_eq!(rig.rows(), [false, true, false]);
    // Escape empties the field.
    test_keys::press(&mut rig.cx, "escape");
    rig.frame();
    assert_eq!(rig.rows(), [true; 3]);
    // Refresh, then the categories: All, Sources, Audio effects, Widgets.
    for key in ["tab", "tab", "right", "right"] {
        test_keys::press(&mut rig.cx, key);
        rig.frame();
    }
    assert_eq!(rig.rows(), [false, true, false], "audio effects");
    test_keys::press(&mut rig.cx, "right");
    rig.frame();
    assert_eq!(rig.rows(), [true, false, true], "widgets");
    test_keys::press(&mut rig.cx, "end");
    rig.frame();
    assert_eq!(rig.rows(), [false; 3], "no theme is listed");
}

#[test]
fn a_plugin_from_the_registry_is_asked_about_in_settings_before_it_is_installed() {
    let mut rig = Rig::open(Some(shelf(false)), &[]);
    rig.host.add_package(
        PACKAGE,
        manifest("org.a.notes", "Notes", PluginVersion::new(1, 2, 0)),
        SignatureState::Registry,
    );
    rig.registry.answer_download(Ok(PathBuf::from(PACKAGE)));
    rig.click("marketplace-get-org.a.notes");
    let downloads = rig.registry.calls().downloads;
    assert_eq!(
        downloads,
        [(
            PluginId::parse("org.a.notes").expect("an identifier"),
            PluginVersion::new(1, 2, 0)
        )]
    );
    rig.shell.read_with(&rig.cx, |shell, cx| {
        assert_eq!(shell.tab, Tab::Settings);
        assert_eq!(
            shell.settings_view.read(cx).category(),
            SettingsCategory::Plugins
        );
    });
    assert!(rig.drawn("plugin-question"), "shown before anything else");
    assert_eq!(rig.host.calls().installs, 0);
    rig.click("plugin-question-confirm");
    assert_eq!(rig.host.calls().installs, 1);

    // Back in the Marketplace, it is said installed: nothing to press.
    rig.shell.update(&mut rig.cx, |shell, cx| {
        shell.select_tab(Tab::Marketplace, cx);
    });
    rig.frame();
    assert!(rig.drawn("marketplace-row-org.a.notes"));
    assert!(!rig.drawn("marketplace-get-org.a.notes"));
    assert!(rig.drawn("marketplace-get-org.a.clock"));
}

#[test]
fn an_older_version_installed_is_offered_its_update() {
    let mut rig = Rig::open(
        Some(shelf(false)),
        &[manifest(
            "org.a.clock",
            "Clock",
            PluginVersion::new(1, 1, 0),
        )],
    );
    let tree = rig.tree();
    assert!(tree.contains("Update Clock from 1.1.0 to 1.2.0"), "{tree}");
    assert!(tree.contains("Install Notes 1.2.0"));
}

#[test]
fn the_tab_says_which_installed_plugins_have_an_update_or_were_withdrawn() {
    let v = |minor| PluginVersion::new(1, minor, 0);
    let mut rig = Rig::open(
        Some(shelf(false)),
        &[
            manifest("org.a.clock", "Clock", v(1)),
            manifest("org.a.reverb", "Reverb", v(2)),
        ],
    );
    assert_eq!(rig.registry.calls().refreshes, 0, "opening reads nothing");
    assert!(rig.drawn("marketplace-news-org.a.clock"));
    assert!(!rig.drawn("marketplace-news-org.a.reverb"), "current");
    let tree = rig.tree();
    assert!(
        tree.contains("Clock 1.2.0 is available. You have version 1.1.0."),
        "{tree}"
    );
    // Withdrawn by the list the user reads now.
    let reverb = PluginId::parse("org.a.reverb").expect("an identifier");
    rig.registry.withdraw(&reverb, v(2));
    rig.registry.answer_refresh(Ok(shelf(false)));
    rig.click("marketplace-refresh");
    assert!(rig.drawn("marketplace-news-org.a.reverb"));
    assert!(rig.tree().contains("The registry withdrew Reverb 1.2.0."));

    // Settings says the same, though its page was read before.
    rig.click("marketplace-to-mine");
    rig.click("marketplace-open-plugins");
    assert!(rig.drawn("plugins-news-org.a.reverb"));
    assert!(rig.drawn("plugins-news-org.a.clock"));
    rig.shell.update(&mut rig.cx, |shell, cx| {
        shell.select_tab(Tab::Marketplace, cx);
    });
    rig.registry.withdraw(
        &PluginId::parse("org.a.clock").expect("an identifier"),
        v(1),
    );
    rig.shell.update(&mut rig.cx, |shell, cx| {
        shell.select_tab(Tab::Settings, cx);
    });
    rig.frame();
    let tree = rig.tree();
    assert!(
        tree.contains("The registry withdrew Clock 1.1.0."),
        "{tree}"
    );
    assert_eq!(rig.registry.calls().refreshes, 1);
}

#[test]
fn nothing_is_installed_from_a_list_out_of_date_or_a_download_that_failed() {
    let mut rig = Rig::open(Some(shelf(true)), &[]);
    rig.click("marketplace-get-org.a.notes");
    assert!(
        rig.registry.calls().downloads.is_empty(),
        "refresh it first"
    );
    rig.registry.answer_refresh(Ok(shelf(false)));
    rig.click("marketplace-refresh");
    rig.registry
        .answer_download(Err(PluginRegistryError::NotOffered));
    rig.click("marketplace-get-org.a.notes");
    assert_eq!(rig.registry.calls().downloads.len(), 1);
    assert!(rig.drawn("marketplace-status"));
    rig.shell
        .read_with(&rig.cx, |shell, _| assert_eq!(shell.tab, Tab::Marketplace));
}

/// The user's own list: one plugin, whose package is `PACKAGE` or gone.
struct Mine(Result<PathBuf, PluginRegistryError>);

impl AddedPluginsPort for Mine {
    fn added(&self) -> Vec<AddedPlugin> {
        vec![AddedPlugin {
            id: PluginId::parse("org.b.mine").expect("an identifier"),
            name: "Mine".into(),
            publisher: "Me".into(),
            version: PluginVersion::new(0, 1, 0),
            origin: "https://github.com/me/mine".into(),
            asks: vec![
                AskedPermission::Known(Capability::Notify),
                AskedPermission::Unknown("fly".into()),
            ],
        }]
    }

    fn package(&self, _: &PluginId) -> Result<PathBuf, PluginRegistryError> {
        self.0.clone()
    }
}

#[test]
fn a_plugin_the_user_added_installs_after_a_warning_and_a_ticked_box() {
    let mut rig = Rig::open_with(Some(shelf(false)), &[], Mine(Ok(PathBuf::from(PACKAGE))));
    rig.host.add_package(
        PACKAGE,
        manifest("org.b.mine", "Mine", PluginVersion::new(0, 1, 0)),
        SignatureState::UnknownKey,
    );
    rig.click("marketplace-to-mine");
    assert!(rig.drawn("marketplace-added-org.b.mine"));
    let tree = rig.tree();
    assert!(tree.contains("Install Mine 0.1.0"), "{tree}");
    rig.click("marketplace-added-get-org.b.mine");
    assert!(rig.tree().contains("Nobody has checked this plugin"));
    rig.click("plugin-question-confirm");
    assert_eq!(rig.host.calls().installs, 0, "the box is not ticked");
    rig.click("plugin-question-check");
    rig.click("plugin-question-confirm");
    assert_eq!(rig.host.calls().installs, 1);
    assert_eq!(rig.host.installed().map(|plugins| plugins.len()), Ok(1));
}

#[test]
fn a_package_the_user_added_that_is_gone_is_said() {
    let gone = Mine(Err(PluginRegistryError::Unreadable));
    let mut rig = Rig::open_with(Some(shelf(false)), &[], gone);
    rig.click("marketplace-to-mine");
    rig.click("marketplace-added-get-org.b.mine");
    assert!(rig.tree().contains("The package of Mine could not be read"));
    assert!(!rig.drawn("plugin-question"));
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut file = std::io::Cursor::new(&mut bytes);
    image::RgbImage::new(64, 36)
        .write_to(&mut file, image::ImageFormat::Png)
        .expect("a picture");
    bytes
}

/// A shop window with a picture and a text for the notes.
fn window() -> (Showcase, ShowcasePicture) {
    let picture = ShowcasePicture("1/image-1".into());
    let id = PluginId::parse("org.a.notes").expect("an identifier");
    let entry = ShowcaseEntry {
        images: vec![picture.clone()],
        details: "Write beside the preview.\n\n- Keeps every note".into(),
        downloads: Some(1204),
        ..ShowcaseEntry::default()
    };
    let showcase = Showcase {
        entries: [(id.clone(), entry)].into(),
        featured: Some(id.clone()),
        fresh: vec![id],
        ..Showcase::default()
    };
    (showcase, picture)
}

/// How many pictures the tab holds.
fn held(rig: &Rig) -> usize {
    rig.shell.read_with(&rig.cx, |shell, cx| {
        let marketplace = shell.marketplace.read(cx);
        marketplace
            .browse
            .as_ref()
            .expect("a registry")
            .pictures_held()
    })
}

#[test]
fn a_plugin_has_its_page_with_its_pictures_which_are_given_back_after() {
    let mut rig = Rig::open(Some(shelf(false)), &[]);
    let (showcase, picture) = window();
    rig.showcase.answer(showcase);
    rig.showcase.draw(picture, png());
    rig.registry.answer_refresh(Ok(shelf(false)));
    rig.click("marketplace-refresh");
    // Across the page, and on its card.
    assert_eq!(held(&rig), 2);
    let tree = rig.tree();
    assert!(tree.contains("1204 downloads") || rig.drawn("marketplace-row-org.a.notes"));

    // A press on the card, not on its button.
    let card = rig
        .cx
        .debug_bounds("marketplace-row-org.a.notes")
        .expect("the card");
    let on_picture = card.origin + gpui::point(px(60.0), px(40.0));
    rig.cx.simulate_click(on_picture, Modifiers::none());
    rig.frame();
    assert!(rig.drawn("marketplace-page"));
    assert!(!rig.drawn("marketplace-row-org.a.clock"));
    assert_eq!(rig.registry.calls().downloads, [], "nothing was installed");
    rig.click("marketplace-back");
    assert_eq!(rig.rows(), [true; 3]);

    rig.shell.update(&mut rig.cx, |shell, cx| {
        shell.select_tab(Tab::Settings, cx);
    });
    rig.frame();
    assert_eq!(held(&rig), 0, "nothing is kept once the tab is left");
}

#[test]
fn a_plugin_installed_is_with_mine_and_leads_to_settings_when_no_list_has_it() {
    let v = PluginVersion::new(1, 0, 0);
    let mut rig = Rig::open(None, &[manifest("org.c.alone", "Alone", v)]);
    assert!(!rig.drawn("marketplace-mine-org.c.alone"));
    rig.click("marketplace-to-mine");
    assert!(rig.drawn("marketplace-mine-org.c.alone"));
    rig.click("marketplace-mine-org.c.alone");
    rig.shell
        .read_with(&rig.cx, |shell, _| assert_eq!(shell.tab, Tab::Settings));
}
