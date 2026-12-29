//! The line of the stage's header that says what a drag does to what is
//! selected, and on which of the two canvases (ADR-0419). A stage with the
//! PC canvas alone has none, and neither has a header with something to
//! report or without the room. A sentence that does not fit is not cut: a
//! few words say what is selected instead.

use gpui::{App, SharedString, TextRun, Window};
use openrecord_domain::scene::{find, SceneCollection};
use openrecord_domain::studio::StudioCanvas;

use super::super::scenes::{canvas_name, item_name, on_canvas};
use super::PreviewStage;
use crate::locale::{say, say_with, Key};
use crate::tokens::{design, font_size, px};

/// What the title and the controls of the header take when each has its
/// label, in design pixels, in the longest language.
const CONTROLS_ROOM: f32 = 520.0;
/// The same in studio mode, where the Mobile canvas's switch and the
/// transition stand elsewhere.
const STUDIO_CONTROLS_ROOM: f32 = 300.0;

/// What the header says, in a sentence and in a few words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hint {
    pub(super) sentence: SharedString,
    short: SharedString,
}

impl Hint {
    fn new(sentence: impl Into<SharedString>, short: impl Into<SharedString>) -> Self {
        Self {
            sentence: sentence.into(),
            short: short.into(),
        }
    }

    /// What fits in a header `width` design pixels wide, in studio mode or
    /// not.
    pub(super) fn fitting(self, width: f32, studio: bool, window: &Window) -> SharedString {
        let controls = if studio {
            STUDIO_CONTROLS_ROOM
        } else {
            CONTROLS_ROOM
        };
        let style = window.text_style();
        let run = TextRun {
            len: self.sentence.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            self.sentence.clone(),
            px(font_size::CAPTION),
            &[run],
            None,
        );
        if design(line.width()) <= width - controls {
            self.sentence
        } else {
            self.short
        }
    }
}

impl PreviewStage {
    /// What the pointer can do on the canvases now, in words.
    pub(super) fn hint(&self, collection: &SceneCollection, cx: &App) -> Option<Hint> {
        let rail = self.rail.read(cx);
        if !rail.lists(StudioCanvas::Mobile) {
            return None;
        }
        let on = rail.selected_canvas();
        let canvas = ("canvas", canvas_name(on));
        let item = match rail.selected_on(on) {
            [] => {
                return Some(Hint::new(
                    say(Key::PanelHintPick),
                    say(Key::PanelHintPickShort),
                ))
            }
            &[item] => item,
            several => {
                let count = several.len().to_string();
                return Some(Hint::new(
                    say_with(Key::PanelHintSeveral, &[("count", &count), canvas]),
                    say_with(Key::PanelHintSeveralShort, &[("count", &count), canvas]),
                ));
            }
        };
        let scene = rail
            .scene_id_on(on)
            .and_then(|scene| collection.scene(scene))?;
        let item = find(scene.items_on(on), item)?;
        let name = item_name(collection, item);
        if item.locked {
            let locked = say_with(Key::PanelHintLocked, &[("name", &name), canvas]);
            return Some(Hint::new(locked.clone(), locked));
        }
        let words = if item.is_group() {
            Key::PanelHintGroup
        } else {
            Key::PanelHintOne
        };
        Some(Hint::new(
            say_with(words, &[("name", &name), canvas]),
            on_canvas(&name, on),
        ))
    }
}
