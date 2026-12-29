//! The line of the stage's header that says what a drag does to what is
//! selected, and on which of the two canvases (ADR-0419). A stage with the
//! PC canvas alone has none, and neither has a header with something to
//! report or without the room.

use gpui::{App, SharedString};
use openrecord_domain::scene::{find, SceneCollection};
use openrecord_domain::studio::StudioCanvas;

use super::super::scenes::{canvas_name, item_name};
use super::PreviewStage;
use crate::locale::{say, say_with, Key};

impl PreviewStage {
    /// What the pointer can do on the canvases now, in words.
    pub(super) fn hint(&self, collection: &SceneCollection, cx: &App) -> Option<SharedString> {
        let rail = self.rail.read(cx);
        if !rail.lists(StudioCanvas::Mobile) {
            return None;
        }
        let on = rail.selected_canvas();
        let canvas = ("canvas", canvas_name(on));
        let item = match rail.selected_on(on) {
            [] => return Some(say(Key::PanelHintPick).into()),
            &[item] => item,
            several => {
                let count = several.len().to_string();
                return Some(say_with(Key::PanelHintSeveral, &[("count", &count), canvas]).into());
            }
        };
        let scene = rail
            .scene_id_on(on)
            .and_then(|scene| collection.scene(scene))?;
        let item = find(scene.items_on(on), item)?;
        let name = item_name(collection, item);
        let words = if item.locked {
            Key::PanelHintLocked
        } else if item.is_group() {
            Key::PanelHintGroup
        } else {
            Key::PanelHintOne
        };
        Some(say_with(words, &[("name", &name), canvas]).into())
    }
}
