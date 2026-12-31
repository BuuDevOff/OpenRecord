//! What the tests of building scenes share: the whole tab in GPUI's test
//! window (ADR-0040) over an empty collection kept in memory and scene
//! files kept in a map, its menus run by their words.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scene_import::SceneImport;
use openrecord_application::ports::scene_report::{ImportLine, ImportState, ImportedThing};
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneDocument};
use openrecord_application::services::scene::SceneService;

use super::menus::{entry_at, MenuAnchor, MenuEntry, MenuKind};
use super::ScenesRail;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

/// Scene files by path. A file a source names is there when its path
/// starts with `C:/here`.
#[derive(Default)]
struct Files(Mutex<HashMap<PathBuf, SceneDocument>>);

impl SceneCollectionFiles for Files {
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError> {
        let files = self.0.lock().unwrap();
        files
            .get(path)
            .cloned()
            .ok_or_else(|| ApplicationError::Adapter("the file is not a scene collection".into()))
    }

    /// A file under `C:/obs` is one of another program, with one line.
    fn read_import(&self, path: &Path) -> Result<SceneImport, ApplicationError> {
        let mut read = SceneImport::from(self.read(path)?);
        if path.starts_with("C:/obs") {
            read.lines.push(ImportLine {
                name: "Odd".to_owned(),
                id: "some_plugin".to_owned(),
                thing: ImportedThing::Source,
                of: None,
                state: ImportState::NotSupported,
                reasons: Vec::new(),
                settings: Vec::new(),
                plugin: None,
            });
        }
        Ok(read)
    }

    fn write(&self, path: &Path, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.0.lock().unwrap().insert(path.into(), document.clone());
        Ok(())
    }

    fn is_there(&self, path: &Path) -> bool {
        path.starts_with("C:/here")
    }

    fn suggested_directory(&self) -> Option<PathBuf> {
        None
    }
}

pub(super) struct Rig {
    pub(super) cx: VisualTestContext,
    pub(super) rail: Entity<ScenesRail>,
    pub(super) service: Arc<SceneService>,
}

impl Rig {
    /// The tab over an empty collection.
    pub(super) fn open() -> Self {
        let mut services = UiServices::in_memory();
        services.scenes.files = Arc::new(Files::default());
        let service = Arc::clone(&services.scenes.service);
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
        let view = window.root(&mut app).expect("the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        let rail = view.read_with(&cx, |view, _| view.scenes.clone());
        let mut rig = Self { cx, rail, service };
        rig.frames(5);
        rig
    }

    pub(super) fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    /// The entries of the menu `kind`, as it would open now.
    pub(super) fn entries(&self, kind: MenuKind) -> Vec<MenuEntry> {
        self.rail.read_with(&self.cx, |rail, _| {
            let lines = rail.menu_lines(kind);
            (0..)
                .map_while(|index| entry_at(&lines, index).cloned())
                .collect()
        })
    }

    /// Open the menu `kind` and run its entry `label`.
    pub(super) fn run(&mut self, kind: MenuKind, label: &str) {
        self.rail.update(&mut self.cx, |rail, cx| {
            let opener = rail.focus.rail.clone();
            rail.open_menu(kind, MenuAnchor::Element, opener, cx);
        });
        self.frames(2);
        let entries = self.entries(kind);
        let entry = entries
            .iter()
            .find(|entry| entry.label == label && entry.disabled.is_none())
            .unwrap_or_else(|| panic!("{label} is offered: {entries:?}"));
        let command = entry.command;
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        self.frames(3);
    }

    /// What the last command said it did.
    pub(super) fn told(&self) -> Option<String> {
        self.rail.read_with(&self.cx, |rail, _| {
            rail.told.as_ref().map(|(_, said)| said.to_string())
        })
    }

    /// What the rail says is wrong.
    pub(super) fn notice(&self) -> Option<String> {
        self.rail.read_with(&self.cx, |rail, _| {
            rail.notice.as_ref().map(|(_, said)| said.to_string())
        })
    }
}
