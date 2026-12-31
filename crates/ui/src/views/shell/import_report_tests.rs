//! The report of an import over the shell (ADR-0457), in a headless window
//! over stand-ins: no file, no network. It is reached and left from the
//! keyboard, a state is shown alone, and a plugin is only shown in the
//! Marketplace, never downloaded nor installed.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::ports::plugin_registry::{RegistryListing, RegistryShelf};
use openrecord_application::ports::scene_report::{
    ImportLine, ImportReason, ImportState, ImportedThing,
};
use openrecord_application::services::plugin_catalog::PluginCatalog;
use openrecord_application::stand_ins::{InMemoryPluginHost, InMemoryPluginRegistry};
use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::{Shell, Tab};
use crate::services::UiServices;
use crate::theme::ThemeSettings;
use crate::views::a11y_audit::{frame, press, tree, walk_tab_stops};
use crate::views::import_report;

const BLUR: &str = "studio.openrecord.blur";

fn plugin(id: &str) -> PluginId {
    PluginId::parse(id).expect("an identifier")
}

fn line(name: &str, id: &str, state: ImportState) -> ImportLine {
    ImportLine {
        name: name.to_owned(),
        id: id.to_owned(),
        thing: ImportedThing::Source,
        of: None,
        state,
        reasons: Vec::new(),
        settings: Vec::new(),
        plugin: None,
    }
}

/// A line of each state, but the two that need a plugin.
fn lines() -> Vec<ImportLine> {
    let mut text = line("Title", "text_gdiplus_v2", ImportState::Compatible);
    text.lose(ImportReason::Font);
    text.lose(ImportReason::Settings);
    text.settings = vec!["bk_opacity".to_owned()];
    let needs = |name: &str, id: &str, stands: &str| ImportLine {
        thing: ImportedThing::Filter,
        of: Some("Camera".to_owned()),
        plugin: Some(plugin(stands)),
        ..line(name, id, ImportState::PluginNeeded)
    };
    vec![
        line("Screen", "monitor_capture", ImportState::Compatible),
        text,
        needs("Soft", "obs_composite_blur", BLUR),
        needs("Halo", "obs_glow_filter", "studio.openrecord.glow"),
        line("Odd", "some_plugin", ImportState::NotSupported),
    ]
}

struct Rig {
    shell: Entity<Shell>,
    registry: Arc<InMemoryPluginRegistry>,
    host: Arc<InMemoryPluginHost>,
    cx: VisualTestContext,
}

/// The shell, over a registry whose last list offers the blur alone.
fn open() -> Rig {
    let registry = Arc::new(InMemoryPluginRegistry::default());
    registry.set_shelf(RegistryShelf {
        listings: vec![RegistryListing {
            id: plugin(BLUR),
            name: "Soft Focus".to_owned(),
            publisher: "Example".to_owned(),
            summary: String::new(),
            local_summary: BTreeMap::new(),
            category: None,
            version: PluginVersion::new(1, 0, 0),
            asks: Vec::new(),
        }],
        expired: false,
    });
    let host = Arc::new(InMemoryPluginHost::default());
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        plugins: Some(Arc::new(PluginCatalog::new(
            Arc::clone(&host) as _,
            PluginVersion::new(0, 1, 0),
        ))),
        plugin_registry: Some(Arc::clone(&registry) as _),
        ..UiServices::in_memory()
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |window, cx| {
        Shell::new(ThemeSettings::default(), window, cx)
    });
    let shell = window.root(&mut app).expect("the root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    frame(&mut cx);
    Rig {
        shell,
        registry,
        host,
        cx,
    }
}

impl Rig {
    fn show(&mut self, lines: Vec<ImportLine>) {
        self.cx.update(|_, cx| import_report::show(lines, cx));
        for _ in 0..3 {
            frame(&mut self.cx);
        }
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    /// The names of the lines drawn, as a screen reader says them.
    fn said(&mut self) -> Vec<String> {
        tree(&mut self.cx)
            .nodes
            .iter()
            .filter(|node| node.element.contains("import-report-row"))
            .filter_map(|node| node.name().map(str::to_owned))
            .collect()
    }

    /// Press Tab until the focus is on `element`.
    fn tab_to(&mut self, element: &str) {
        for _ in 0..20 {
            press(&mut self.cx, "tab");
            if tree(&mut self.cx)
                .focused()
                .is_some_and(|node| node.element.contains(element))
            {
                return;
            }
        }
        panic!("Tab never reaches {element}");
    }
}

#[test]
fn every_line_is_said_with_its_state_and_its_reasons() {
    let mut rig = open();
    assert!(!rig.drawn("import-report"));
    rig.show(Vec::new());
    assert!(!rig.drawn("import-report"), "a file of ours has no report");
    rig.show(lines());
    assert!(rig.drawn("import-report"));
    let said = rig.said();
    assert_eq!(said.len(), 5, "{said:?}");
    assert_eq!(said[0], "Screen. Source · monitor_capture. Compatible.");
    assert!(said[1].contains("Partly brought"), "{}", said[1]);
    assert!(said[1].contains("Its font"), "{}", said[1]);
    assert!(said[1].contains("bk_opacity"), "{}", said[1]);
    assert!(said[2].contains("Filter of Camera"), "{}", said[2]);
    assert!(said[2].contains("Soft Focus"), "{}", said[2]);
    // Not offered: neither its state nor its plugin is claimed.
    assert!(said[3].contains("Not supported"), "{}", said[3]);
    assert!(said[3].contains("no equivalent yet"), "{}", said[3]);
    assert!(!said[3].contains("openrecord."), "{}", said[3]);
    assert!(said[4].contains("some_plugin"), "{}", said[4]);
}

#[test]
fn a_state_is_shown_alone_and_escape_closes_from_the_keyboard() {
    let mut rig = open();
    let bar = rig
        .shell
        .read_with(&rig.cx, |shell, _| shell.tabs_focus.clone());
    rig.cx.update(|window, cx| window.focus(&bar, cx));
    rig.show(lines());
    rig.tab_to("import-report-states");
    let options: Vec<String> = tree(&mut rig.cx)
        .nodes
        .iter()
        .filter(|node| node.role == "RadioButton" && node.element.contains("import-report"))
        .filter_map(|node| node.name().map(str::to_owned))
        .collect();
    assert_eq!(
        options,
        [
            "All (5)",
            "Compatible (1)",
            "Converted (0)",
            "Partly brought (1)",
            "Plugin needed (1)",
            "Not supported (2)"
        ]
    );
    press(&mut rig.cx, "end");
    let said = rig.said();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("Halo") && said[1].starts_with("Odd"));
    press(&mut rig.cx, "home");
    press(&mut rig.cx, "right");
    press(&mut rig.cx, "right");
    assert_eq!(rig.said(), [""; 0], "nothing was converted");

    press(&mut rig.cx, "escape");
    assert!(!rig.drawn("import-report"));
    let focused = rig.cx.update(|window, cx| window.focused(cx));
    assert_eq!(focused, Some(bar), "the focus goes back");

    // It can be read again, from the start.
    rig.cx.update(|_, cx| {
        assert!(import_report::has_last(cx));
        import_report::show_last(cx);
    });
    frame(&mut rig.cx);
    assert_eq!(rig.said().len(), 5);
}

#[test]
fn a_plugin_is_only_shown_in_the_marketplace() {
    let mut rig = open();
    rig.show(lines());
    assert!(rig.drawn("import-report-open-2"));
    assert!(
        !rig.drawn("import-report-open-3"),
        "the glow is not offered"
    );
    rig.tab_to("import-report-open");
    press(&mut rig.cx, "enter");
    for _ in 0..3 {
        frame(&mut rig.cx);
    }
    assert!(!rig.drawn("import-report"));
    rig.shell.read_with(&rig.cx, |shell, cx| {
        assert_eq!(shell.tab, Tab::Marketplace);
        let marketplace = shell.marketplace.read(cx);
        assert!(marketplace.shows(&plugin(BLUR)));
    });
    let calls = rig.registry.calls();
    assert_eq!((calls.refreshes, calls.downloads.len()), (0, 0));
    assert_eq!(rig.host.calls().installs, 0);
}

#[test]
fn tab_stays_in_the_dialog_and_every_stop_has_a_name() {
    let mut rig = open();
    let many = (0..250)
        .map(|index| line(&format!("S{index}"), "x", ImportState::NotSupported))
        .chain(lines())
        .collect();
    rig.show(many);
    assert_eq!(rig.said().len(), 100);
    rig.tab_to("import-report-list-stop");
    press(&mut rig.cx, "end");
    rig.tab_to("import-report-more");
    press(&mut rig.cx, "enter");
    assert_eq!(rig.said().len(), 200);
    let walk = walk_tab_stops(&mut rig.cx, "Import report");
    assert!(walk.problems.is_empty(), "{:?}", walk.problems);
    assert_eq!(
        walk.stops,
        [
            "Show 55 more",
            "Close the import report",
            "Show by state",
            "Import report"
        ]
    );
}
