//! A plugin source's menu over the plugin catalog of the services, with a
//! stand-in host in GPUI's test window (nothing on screen, no process).

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::plugin_host::{PluginHostPort, PluginStatus};
use openrecord_application::ports::plugin_pictures::{PluginPicture, PluginPictures, PluginView};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::services::scene::SceneService;
use openrecord_application::stand_ins::InMemoryPluginHost;
use openrecord_domain::plugin::{
    PluginId, PluginKind, PluginLimits, PluginManifest, PluginVersion, VersionRange,
};

use super::*;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::demo;
use crate::views::production::scenes::menus::MenuKind;
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::plugin::settings::{LocalText, SettingOption};
use openrecord_domain::source::SourceKindTag;

/// Any source, for the lines alone.
const SOURCE: SourceId = SourceId::from_raw(2);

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

fn target(key: &str, label: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.into(),
        label: label.into(),
    }
}

/// The lines as text: entries with their hint, captions in brackets.
fn labels(lines: &[MenuLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            MenuLine::Entry(entry) => match entry.hint {
                Some(hint) => format!("{} [{hint}]", entry.label),
                None => entry.label.clone(),
            },
            MenuLine::Section(title) => format!("# {title}"),
            MenuLine::Caption(text) => format!("({text})"),
            MenuLine::Separator => "---".to_owned(),
        })
        .collect()
}

#[test]
fn only_plugins_that_provide_a_picture_are_listed_by_name() {
    let listed = shown_by_sources(vec![
        installed("org.example.wave", "Wave", Capability::VideoSource),
        installed("org.example.gain", "Gain", Capability::AudioEffect),
        installed("org.example.clock", "Clock", Capability::VideoSource),
    ]);
    assert_eq!(
        listed,
        [
            target("org.example.clock", "Clock"),
            target("org.example.wave", "Wave")
        ]
    );
}

#[test]
fn the_menu_marks_the_plugin_shown_and_says_what_is_missing() {
    let list = Targets::Listed(vec![target("org.example.clock", "Clock")]);
    let clock = target("org.example.clock", "Clock");
    let lines = plugin_lines(SOURCE, Some(&clock), &list);
    assert_eq!(labels(&lines), ["Clock [In use]"]);
    let gone = target("org.example.gone", "Gone");
    let lines = plugin_lines(SOURCE, Some(&gone), &list);
    assert_eq!(
        labels(&lines),
        ["Clock", "(The chosen plugin is not installed.)"]
    );
    let lines = plugin_lines(SOURCE, None, &Targets::Listed(Vec::new()));
    assert_eq!(
        labels(&lines),
        ["(No installed plugin provides a picture. Install one in Settings > Plugins.)"]
    );
}

#[test]
fn every_problem_has_its_sentence() {
    for problem in PluginSourceProblem::ALL {
        assert!(plugin_reason(problem.reason()).is_some(), "{problem:?}");
    }
    assert_eq!(plugin_reason("No font."), None);
}

fn text(english: &str, french: &str) -> LocalText {
    let texts = [("en".into(), english.into()), ("fr".into(), french.into())];
    LocalText::new(texts.into()).unwrap()
}

/// A platform to choose, whether its name is shown, and a logo.
fn offered() -> Vec<SourceSetting> {
    let platform = |value: &str, name: &str| SettingOption {
        value: value.into(),
        label: text(name, name),
    };
    vec![
        SourceSetting {
            key: "platform".into(),
            label: text("Platform", "Plateforme"),
            kind: SettingKind::Choice {
                options: vec![platform("all", "All"), platform("twitch", "Twitch")],
                default: "all".into(),
            },
            only_when: None,
        },
        SourceSetting {
            key: "name".into(),
            label: text("Show the name", "Afficher le nom"),
            kind: SettingKind::Toggle { default: true },
            only_when: None,
        },
        SourceSetting {
            key: "logo".into(),
            label: text("Logo", "Logo"),
            kind: SettingKind::Picture,
            only_when: None,
        },
    ]
}

#[test]
fn the_settings_of_a_plugin_follow_it_with_the_ones_in_use_marked() {
    let lines = setting_lines(
        SOURCE,
        &offered(),
        &SettingValues::new(),
        &PictureProblems::new(),
    );
    let first = [
        "---",
        "(Platform)",
        "All [In use]",
        "Twitch",
        "---",
        "Show the name [In use]",
        "---",
        "(Logo)",
        "Choose image…",
    ];
    assert_eq!(labels(&lines), first);
    let set = SettingValues::from([
        ("platform".into(), "twitch".into()),
        ("name".into(), "false".into()),
        ("logo".into(), "C:/Me/mine.png".into()),
    ]);
    let lines = labels(&setting_lines(
        SOURCE,
        &offered(),
        &set,
        &PictureProblems::new(),
    ));
    assert_eq!(
        lines[2..6],
        ["All", "Twitch [In use]", "---", "Show the name"]
    );
    assert_eq!(
        lines[8..],
        ["(mine.png)", "Remove this picture", "Choose image…"]
    );
    let problems = [("C:/Me/mine.png".to_owned(), PictureProblem::TooLarge)].into();
    let lines = labels(&setting_lines(SOURCE, &offered(), &set, &problems));
    assert_eq!(
        lines[8..10],
        ["(mine.png)", "(This picture is too large: 16 MB at most.)"]
    );
}

/// The clock runs and offers [`offered`]; a picture named `gone` is not
/// there.
#[derive(Debug)]
struct Pictures;

impl PluginPictures for Pictures {
    fn shown(&self, _: &PluginView) -> (u64, PluginPicture) {
        (0, PluginPicture::Nothing)
    }

    fn want(&self, _: &PluginView, _: Duration) {}

    fn settings(&self, _: &PluginId) -> Vec<SourceSetting> {
        offered()
    }

    fn picture_problem(&self, file: &Path) -> Option<PictureProblem> {
        let gone = file.to_str().is_some_and(|file| file.contains("gone"));
        gone.then_some(PictureProblem::NotFound)
    }
}

#[test]
fn a_picture_that_cannot_be_used_is_refused_when_chosen_and_said_in_the_menu() {
    let clock = installed("org.example.clock", "Clock", Capability::VideoSource);
    let mut opened = open(Some(vec![clock]));
    opened.cx.update(|_, cx| {
        cx.global_mut::<UiServices>().plugin_pictures = Some(Arc::new(Pictures));
    });
    opened.refresh();
    let source = opened.source;
    let choose = |opened: &mut Opened, file: &str| {
        opened.rail.update(&mut opened.cx, |rail, cx| {
            let plugin = "org.example.clock".to_owned();
            rail.keep_plugin_picture(source, plugin, "logo".into(), file.into(), cx);
        });
        opened.cx.run_until_parked();
    };
    let said = "This picture was not found or cannot be read.";
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.choose_target(source, 0, cx);
    });
    choose(&mut opened, "C:/gone.png");
    let notice = |rail: &ScenesRail| rail.notice.as_ref().map(|(_, text)| text.to_string());
    let shown = opened.rail.read_with(&opened.cx, |rail, _| notice(rail));
    assert_eq!(shown.as_deref(), Some(said));
    assert!(!opened.lines().contains(&"(gone.png)".to_owned()));
    choose(&mut opened, "C:/mine.png");
    assert!(opened.lines().contains(&"(mine.png)".to_owned()));

    // One kept from before that went meanwhile.
    opened.rail.update(&mut opened.cx, |rail, cx| {
        let (plugin, key) = ("org.example.clock", "logo".to_owned());
        rail.keep_plugin_setting(source, plugin, key, "C:/gone.png".into(), cx);
    });
    opened.refresh();
    let lines = opened.lines();
    let at = lines.iter().position(|line| line == "(gone.png)").unwrap();
    assert_eq!(lines[at + 1], format!("({said})"));
}

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
    source: SourceId,
    item: SceneItemId,
}

/// The rail of the sample scenes with a plugin source added to the active
/// one, no plugin chosen.
fn open(plugins: Option<Vec<InstalledPlugin>>) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let scene = service.active().expect("the sample has an active scene");
    let (source, item) = service
        .add_source(scene, SourceKindTag::Plugin.default_kind(), None)
        .unwrap();
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.plugins = plugins.map(|installed| {
        let host = Arc::new(InMemoryPluginHost::default());
        for plugin in installed {
            host.seed(plugin);
        }
        let host = host as Arc<dyn PluginHostPort>;
        Arc::new(PluginCatalog::new(host, PluginVersion::new(0, 1, 1)))
    });
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    Opened {
        cx,
        rail,
        service,
        source,
        item,
    }
}

impl Opened {
    fn refresh(&mut self) {
        let item = MenuKind::Item(ItemOn::pc(self.item));
        self.rail.update(&mut self.cx, |rail, cx| {
            rail.refresh_targets_for(item, cx);
        });
        self.cx.run_until_parked();
    }

    fn lines(&mut self) -> Vec<String> {
        let item = MenuKind::Item(ItemOn::pc(self.item));
        self.rail
            .read_with(&self.cx, |rail, _| labels(&rail.menu_lines(item)))
    }
}

#[test]
fn the_rail_lists_the_installed_plugins_and_shows_the_one_chosen() {
    let mut opened = open(Some(vec![
        installed("org.example.gain", "Gain", Capability::AudioEffect),
        installed("org.example.clock", "Clock", Capability::VideoSource),
    ]));
    assert!(opened
        .lines()
        .contains(&"(Looking for plugins…)".to_owned()));
    opened.refresh();
    assert!(opened.lines().contains(&"Clock".to_owned()));
    assert!(!opened.lines().contains(&"Gain".to_owned()));

    let source = opened.source;
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.choose_target(source, 0, cx);
    });
    let kind = opened
        .service
        .snapshot()
        .source(source)
        .unwrap()
        .kind
        .clone();
    let plugin = Some(target("org.example.clock", "Clock"));
    assert_eq!(
        kind,
        SourceKind::Plugin {
            plugin,
            settings: SettingValues::new()
        }
    );
    assert!(opened.lines().contains(&"Clock [In use]".to_owned()));
}

#[test]
fn a_setting_is_kept_with_the_source_and_goes_with_its_plugin() {
    let clock = installed("org.example.clock", "Clock", Capability::VideoSource);
    let wave = installed("org.example.wave", "Wave", Capability::VideoSource);
    let mut opened = open(Some(vec![clock, wave]));
    opened.refresh();
    let source = opened.source;
    let kept = |opened: &Opened| match opened
        .service
        .snapshot()
        .source(source)
        .unwrap()
        .kind
        .clone()
    {
        SourceKind::Plugin { settings, .. } => settings,
        other => panic!("{other:?}"),
    };
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.choose_target(source, 0, cx);
        let settings = [("org.example.clock".to_owned(), offered())];
        rail.captures.plugin_settings = settings.into();
        rail.set_plugin_setting(source, (0, 1), cx);
        rail.set_plugin_setting(source, (1, 0), cx);
        // No such setting, no such option.
        rail.set_plugin_setting(source, (9, 0), cx);
        rail.set_plugin_setting(source, (0, 9), cx);
    });
    let both = SettingValues::from([
        ("platform".into(), "twitch".into()),
        ("name".into(), "false".into()),
    ]);
    assert_eq!(kept(&opened), both);
    assert!(opened.lines().contains(&"Twitch [In use]".to_owned()));
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.choose_target(source, 1, cx);
    });
    assert_eq!(kept(&opened), SettingValues::new());
}

#[test]
fn a_build_without_plugins_says_so_in_the_menu() {
    let mut opened = open(None);
    opened.refresh();
    let said = "(Plugins are not available in this build.)".to_owned();
    assert!(opened.lines().contains(&said));
}

#[test]
fn a_plugin_with_more_than_a_menu_holds_has_one_entry() {
    let mut offered = offered();
    offered.push(SourceSetting {
        key: "tint".into(),
        label: text("Tint", "Teinte"),
        kind: SettingKind::Color { default: [255; 4] },
        only_when: None,
    });
    let lines = setting_lines(
        SOURCE,
        &offered,
        &SettingValues::new(),
        &PictureProblems::new(),
    );
    assert_eq!(labels(&lines), ["---", "Plugin settings…"]);
}
