//! Debug-only demo switch for visual checks of the scenes rail.
//!
//! `OPENRECORD_UI_DEMO` is the comma-separated list of tokens read by the
//! Production demo switch (`views/production/demo.rs`). The rail reads:
//!
//! - `scenes`: seed four sample scenes and six sources, only when the
//!   collection is empty and kept in memory, so nothing is saved and the
//!   undo history starts empty;
//! - `scene-rename`, `scene-remove`, `scene-menu`, `scene-more`,
//!   `source-add`, `source-menu`, `source-remove`, `source-rename`: open
//!   that state with the first render (the last one listed wins).
//!
//! Unknown tokens are ignored. Release builds compile none of this. The
//! samples name no real capture target and no file.

use std::sync::Arc;

use gpui::Context;
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem};
use openrecord_domain::source::{Source, SourceKind, SourceKindTag, TextAlign};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::{MenuAnchor, MenuKind};
use super::{Pane, RenameTarget, ScenesRail};
use crate::services::{ScenePersistence, UiServices};
use crate::views::production::selection::ItemOn;

/// The environment variable read at start.
const ENV: &str = "OPENRECORD_UI_DEMO";

/// A state to open with the first render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    SceneRename,
    SceneRemove,
    SceneMenu,
    SceneMore,
    SourceAdd,
    SourceMenu,
    SourceRemove,
    SourceRename,
}

/// What the switch asks of the rail.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DemoFlags {
    /// Seed the sample scenes.
    pub seed: bool,
    /// The state to open.
    pub start: Option<Start>,
}

/// The flags in `value`.
pub fn parse(value: &str) -> DemoFlags {
    let mut flags = DemoFlags::default();
    for token in value.split(',').map(str::trim) {
        let start = match token {
            "scenes" => {
                flags.seed = true;
                continue;
            }
            "scene-rename" => Start::SceneRename,
            "scene-remove" => Start::SceneRemove,
            "scene-menu" => Start::SceneMenu,
            "scene-more" => Start::SceneMore,
            "source-add" => Start::SourceAdd,
            "source-menu" => Start::SourceMenu,
            "source-remove" => Start::SourceRemove,
            "source-rename" => Start::SourceRename,
            _ => continue,
        };
        flags.start = Some(start);
    }
    flags
}

/// The flags in the environment; none when the variable is unset.
pub fn from_env() -> DemoFlags {
    std::env::var(ENV).map_or_else(|_| DemoFlags::default(), |value| parse(&value))
}

/// The sample collection: four scenes, one nested in two others, a
/// group, a hidden item and a locked one. The third scene's name is long
/// to exercise truncation.
pub fn sample() -> SceneDocument {
    let source = |id, name: &str, kind| Source::new(SourceId::from_raw(id), name, kind);
    let sources = vec![
        source(1, "Display", SourceKindTag::Display.default_kind()),
        source(2, "Camera", SourceKindTag::VideoDevice.default_kind()),
        source(3, "Logo", SourceKindTag::Image.default_kind()),
        source(
            4,
            "Backdrop",
            SourceKind::Color {
                rgba: 0x1b16_2cff,
                size: Size::new(1920, 1080),
            },
        ),
        source(
            5,
            "Lower third",
            SourceKind::Text {
                text: "Live from the studio".to_owned(),
                size_px: 48,
                rgba: 0xffff_ffff,
                align: TextAlign::Left,
                outline: None,
            },
        ),
        source(6, "Browser window", SourceKindTag::Window.default_kind()),
    ];
    let item = |id, content| SceneItem::new(SceneItemId::from_raw(id), content);
    let placed = |id, source| item(id, ItemContent::Source(SourceId::from_raw(source)));
    let nested = |id, scene| item(id, ItemContent::Scene(SceneId::from_raw(scene)));
    let hidden = |mut item: SceneItem| {
        item.visible = false;
        item
    };
    let locked = |mut item: SceneItem| {
        item.locked = true;
        item
    };
    let scene = |id, name: &str, items: Vec<SceneItem>| {
        let mut scene = Scene::new(SceneId::from_raw(id), name);
        scene.items = items;
        scene
    };
    let mut brand = item(
        23,
        ItemContent::Group(vec![locked(placed(24, 3)), placed(25, 5)]),
    );
    brand.name = Some("Brand".to_owned());
    let scenes = vec![
        scene(
            10,
            "Starting soon",
            vec![placed(11, 4), hidden(placed(12, 5))],
        ),
        scene(
            20,
            "Main camera",
            vec![placed(21, 2), nested(22, 40), brand],
        ),
        scene(
            30,
            "Interview with two guests and a remote caller",
            vec![placed(31, 1), placed(32, 2), nested(33, 40)],
        ),
        scene(40, "Overlay", vec![placed(41, 3), hidden(placed(42, 6))]),
    ];
    SceneDocument {
        collection: SceneCollection::from_parts("Demo".to_owned(), sources, scenes)
            .expect("the sample collection is valid"),
        active: Some(SceneId::from_raw(20)),
        next_id: 100,
    }
}

/// Replace an empty in-memory collection with the samples, through a
/// fresh service so the undo history starts empty.
pub fn seed(cx: &mut Context<'_, ScenesRail>) {
    let scenes = &cx.global::<UiServices>().scenes;
    if scenes.persistence != ScenePersistence::Memory
        || !scenes.service.snapshot().scenes().is_empty()
    {
        return;
    }
    let repository = Arc::new(InMemorySceneRepository::with(sample()));
    let Ok(service) = SceneService::new(repository) else {
        return;
    };
    cx.global_mut::<UiServices>().scenes.service = Arc::new(service);
}

impl ScenesRail {
    /// Open the demo's start state, once.
    pub(super) fn apply_demo_start(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(start) = self.demo_start.take() else {
            return;
        };
        let Some(scene) = self.active else {
            return;
        };
        let first_item = self
            .scene_on(StudioCanvas::Pc)
            .and_then(|scene| scene.items.last())
            .map(|item| ItemOn::new(StudioCanvas::Pc, item.id));
        match start {
            Start::SceneRename => {
                self.start_rename(RenameTarget::Scene(scene), window, cx);
            }
            Start::SceneRemove => self.ask_remove_scene(scene, cx),
            Start::SceneMenu => {
                let opener = self.focus.scenes.clone();
                self.open_menu(MenuKind::Scene(scene), MenuAnchor::Element, opener, cx);
            }
            Start::SceneMore => {
                let opener = self.focus.more.clone();
                self.open_menu(MenuKind::SceneMore, MenuAnchor::Element, opener, cx);
            }
            Start::SourceAdd => {
                let opener = self.focus.add_source.clone();
                self.open_menu(
                    MenuKind::AddSource(CanvasTarget::Both),
                    MenuAnchor::Element,
                    opener,
                    cx,
                );
            }
            Start::SourceMenu | Start::SourceRemove | Start::SourceRename => {
                let Some(item) = first_item else {
                    return;
                };
                self.pane = Pane::Sources;
                self.selection.select_only(item);
                match start {
                    Start::SourceMenu => {
                        let opener = self.focus.sources.clone();
                        self.open_menu(MenuKind::Item(item), MenuAnchor::Element, opener, cx);
                    }
                    Start::SourceRemove => self.ask_remove_items(cx),
                    _ => self.start_rename(RenameTarget::Item(scene, item), window, cx),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_seed_and_pick_a_start_state() {
        assert_eq!(parse(""), DemoFlags::default());
        let flags = parse("channels, scenes,scene-menu ,nonsense");
        assert!(flags.seed);
        assert_eq!(flags.start, Some(Start::SceneMenu));
        assert_eq!(
            parse("source-add,source-remove").start,
            Some(Start::SourceRemove)
        );
    }

    #[test]
    fn the_sample_is_a_valid_document() {
        let document = sample();
        assert_eq!(document.collection.scenes().len(), 4);
        assert_eq!(document.clone().repaired(), document);
        let service =
            SceneService::new(Arc::new(InMemorySceneRepository::with(document))).expect("loads");
        assert_eq!(service.undo_depth(), 0);
        assert_eq!(service.active(), Some(SceneId::from_raw(20)));
    }
}
