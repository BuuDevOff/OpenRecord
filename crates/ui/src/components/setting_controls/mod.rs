//! The controls of what plugins let the user set (ADR-0468): numbers,
//! colors, texts, choices, switches and files, one under the other.
//!
//! [`SettingControls`] is one column of them, for the settings of a source or
//! of one filter. The view that owns it gives it the rows to show, those
//! whose condition holds, and keeps the values: it hears of each change in a
//! [`SettingEvent`], stores it, and gives the rows again. Values are the text
//! the plugin is given, so the view stores them as they come.
//!
//! What a drag, a held key or typing changes is `held`: the view puts it in
//! one step of its history until [`SettingEvent::Released`].
//!
//! A color opens four sliders under its field. A sound is a choice whose
//! options are the sounds of the mixer.

mod color;
mod draw;
mod number;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    prelude::*, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels,
    SharedString, Subscription, Window, WindowId,
};
use openrecord_domain::plugin::effect::{color_of, color_text};

use self::color::{ColorPart, Sliders};
pub use self::number::NumberRange;
use super::text_input::{FieldState, TextInput, TextInputEvent};
use crate::locale::{say, say_with, Key};

/// Most bytes a field takes for a number or a color.
const SHORT_FIELD: usize = 32;

/// One option of a choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChoice {
    /// The value it gives.
    pub value: String,
    /// What the user reads.
    pub label: SharedString,
}

/// What a row lets the user set, and its value.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingControl {
    /// A slider and a field.
    Number {
        /// The numbers it takes.
        range: NumberRange,
        /// The one a double click goes back to.
        default: f64,
        /// The one set.
        value: f64,
    },
    /// A color, given as `#rrggbbaa`.
    Color {
        /// Red, green, blue and alpha.
        value: [u8; 4],
    },
    /// A switch, given as `true` or `false`.
    Toggle {
        /// Whether it is on.
        on: bool,
    },
    /// One of several.
    Choice {
        /// The options, in order.
        options: Vec<SettingChoice>,
        /// The value of the one chosen.
        value: String,
    },
    /// A text on one line.
    Text {
        /// The text.
        value: String,
        /// The most characters it has.
        max_chars: usize,
    },
    /// A file of the user's: the view asks for it.
    File {
        /// The name shown, when there is one.
        name: Option<SharedString>,
        /// Why it cannot be used, in a sentence.
        problem: Option<SharedString>,
    },
}

/// One setting.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingRow {
    /// What its value is kept under. No two rows have the same.
    pub key: SharedString,
    /// What the user reads.
    pub label: SharedString,
    /// What it holds.
    pub control: SettingControl,
}

/// What the user did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingEvent {
    /// Give the setting this value; empty for no file.
    Set {
        /// The setting.
        key: SharedString,
        /// Its value, as the plugin is given it.
        value: String,
        /// More of the same change may follow, until [`Self::Released`].
        held: bool,
    },
    /// What was held is over.
    Released,
    /// Ask the user for the file of this setting.
    ChooseFile {
        /// The setting.
        key: SharedString,
    },
}

/// A part of a row that takes the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    /// The slider of a number.
    Slider,
    /// The button that opens the sliders of a color.
    Swatch,
    /// One of those sliders.
    Color(ColorPart),
    /// The whole control: a switch or a choice.
    Whole,
    ChooseFile,
    ClearFile,
}

/// One slider or button of one row.
type Place = (SharedString, Part);

/// Where a slider was laid out in the last frame.
type Track = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The field of a number, a color or a text.
struct Field {
    input: Entity<TextInput>,
    /// The value it was last in step with, as text.
    shown: String,
    _typed: Subscription,
    /// Ends what is typed when the focus leaves, in the window that draws it.
    left: Option<(WindowId, Subscription)>,
}

/// A column of settings.
#[derive(Default)]
pub struct SettingControls {
    rows: Vec<SettingRow>,
    focuses: HashMap<Place, FocusHandle>,
    fields: HashMap<SharedString, Field>,
    tracks: HashMap<Place, Track>,
    /// Where each row was laid out.
    places: HashMap<SharedString, Track>,
    /// The colors whose sliders show.
    open: HashSet<SharedString>,
    /// The sliders of a color, and the color they make.
    sliders: HashMap<SharedString, (Sliders, [u8; 4])>,
    /// The setting being dragged, held or typed.
    held: Option<SharedString>,
}

impl std::fmt::Debug for SettingControls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Values are the user's: how many there are only.
        f.debug_struct("SettingControls")
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

impl EventEmitter<SettingEvent> for SettingControls {}

impl SettingControls {
    /// None yet: [`Self::set_rows`] gives them.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Show `rows`. Given again after each event, it also puts back what was
    /// refused.
    pub fn set_rows(&mut self, rows: Vec<SettingRow>, cx: &mut Context<'_, Self>) {
        if self.rows == rows {
            return;
        }
        let kept = |key: &SharedString| rows.iter().any(|row| row.key == *key);
        self.focuses.retain(|(key, _), _| kept(key));
        self.tracks.retain(|(key, _), _| kept(key));
        self.places.retain(|key, _| kept(key));
        self.fields.retain(|key, _| kept(key));
        self.sliders.retain(|key, _| kept(key));
        self.open.retain(kept);
        self.rows = rows;
        for at in 0..self.rows.len() {
            self.follow(at, cx);
        }
        cx.notify();
    }

    /// Whether there is nothing to set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// What takes the focus, in the order it is drawn: for a view that moves
    /// the focus itself.
    pub fn focus_order(&mut self, cx: &mut Context<'_, Self>) -> Vec<FocusHandle> {
        let mut order = Vec::new();
        for row in self.rows.clone() {
            let mut parts =
                |parts: &[Part], order: &mut Vec<FocusHandle>, cx: &mut Context<'_, Self>| {
                    order.extend(parts.iter().map(|part| self.focus(&row.key, *part, cx)));
                };
            match &row.control {
                SettingControl::Number { .. } => parts(&[Part::Slider], &mut order, cx),
                SettingControl::Color { .. } => parts(&[Part::Swatch], &mut order, cx),
                SettingControl::Toggle { .. } | SettingControl::Choice { .. } => {
                    parts(&[Part::Whole], &mut order, cx);
                }
                SettingControl::Text { .. } => {}
                SettingControl::File { name, .. } => {
                    parts(&[Part::ChooseFile], &mut order, cx);
                    if name.is_some() {
                        parts(&[Part::ClearFile], &mut order, cx);
                    }
                }
            }
            if let Some(field) = self.fields.get(&row.key) {
                order.push(field.input.read(cx).focus_handle(cx));
            }
            if matches!(row.control, SettingControl::Color { .. }) && self.open.contains(&row.key) {
                for part in ColorPart::ALL {
                    order.push(self.focus(&row.key, Part::Color(part), cx));
                }
            }
        }
        order
    }

    /// Where the row of `focus` was drawn, to scroll to it.
    pub fn bounds_of(&self, focus: &FocusHandle, cx: &gpui::App) -> Option<Bounds<Pixels>> {
        let part = self.focuses.iter().find(|(_, of)| *of == focus);
        let field = |field: &Field| field.input.read(cx).focus_handle(cx) == *focus;
        let key = part.map(|((key, _), _)| key).or_else(|| {
            let mut fields = self.fields.iter();
            fields.find(|(_, of)| field(of)).map(|(key, _)| key)
        })?;
        self.places.get(key)?.get()
    }

    fn focus(&mut self, key: &SharedString, part: Part, cx: &mut Context<'_, Self>) -> FocusHandle {
        self.focuses
            .entry((key.clone(), part))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    fn track(&mut self, key: &SharedString, part: Part) -> Track {
        Rc::clone(self.tracks.entry((key.clone(), part)).or_default())
    }

    fn row(&self, key: &SharedString) -> Option<&SettingRow> {
        self.rows.iter().find(|row| row.key == *key)
    }

    /// Bring the field and the sliders of row `at` to its value, and make
    /// the field the first time.
    fn follow(&mut self, at: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self.rows.get(at) else {
            return;
        };
        if let SettingControl::Color { value } = row.control {
            let sliders = self.sliders.entry(row.key.clone());
            let kept = sliders.or_insert_with(|| (Sliders::of(value), value));
            if kept.1 != value {
                *kept = (Sliders::of(value), value);
            }
        }
        let Some((text, most)) = field_text(&row.control) else {
            self.fields.remove(&row.key);
            return;
        };
        let (key, label) = (row.key.clone(), row.label.clone());
        let label = match row.control {
            SettingControl::Text { .. } => label,
            _ => say_with(Key::SettingValueOf, &[("label", &label)]).into(),
        };
        if let Some(field) = self.fields.get_mut(&key) {
            field.input.update(cx, |input, cx| {
                input.set_labels("", label, cx);
                if field.shown != text {
                    input.set_text(&text, cx);
                    input.set_state(FieldState::Normal, cx);
                }
            });
            field.shown = text;
            return;
        }
        let input = cx.new(|cx| TextInput::plain("", label, most, cx).with_text(&text));
        let of = key.clone();
        let typed = cx.subscribe(&input, move |controls, _, event: &TextInputEvent, cx| {
            controls.typed(&of, *event, cx);
        });
        let field = Field {
            input,
            shown: text,
            _typed: typed,
            left: None,
        };
        self.fields.insert(key, field);
    }

    /// Hear of the focus leaving each field in `window`.
    fn watch_fields(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let drawn_in = window.window_handle().window_id();
        for (key, field) in &mut self.fields {
            if field.left.as_ref().is_some_and(|(id, _)| *id == drawn_in) {
                continue;
            }
            let key = key.clone();
            let focus = field.input.read(cx).focus_handle(cx);
            let left = cx.on_focus_out(&focus, window, move |controls, _, _, cx| {
                controls.finish_typing(&key, cx);
            });
            field.left = Some((drawn_in, left));
        }
    }

    fn typed(&mut self, key: &SharedString, event: TextInputEvent, cx: &mut Context<'_, Self>) {
        match event {
            TextInputEvent::Submitted => self.finish_typing(key, cx),
            TextInputEvent::Cancelled => self.put_back(key, cx),
            TextInputEvent::Changed => {
                let Some((value, text)) = self.read_field(key, cx) else {
                    return;
                };
                let state = if value.is_some() {
                    FieldState::Normal
                } else {
                    FieldState::Invalid
                };
                if let Some(field) = self.fields.get_mut(key) {
                    field
                        .input
                        .update(cx, |input, cx| input.set_state(state, cx));
                    // A number or a color is taken once typed whole.
                    let live = self.rows.iter().any(|row| {
                        row.key == *key && matches!(row.control, SettingControl::Text { .. })
                    });
                    if let Some(value) = value.filter(|value| live && *value != field.shown) {
                        field.shown = text;
                        self.set(key, value, true, cx);
                    }
                }
            }
        }
    }

    /// Take what is written in the field of `key`, or put back its value when
    /// that is none.
    fn finish_typing(&mut self, key: &SharedString, cx: &mut Context<'_, Self>) {
        if let Some((Some(value), text)) = self.read_field(key, cx) {
            let new = self
                .fields
                .get(key)
                .is_some_and(|field| field.shown != text);
            if new {
                self.set(key, value, false, cx);
            }
        }
        self.put_back(key, cx);
        if self.held.as_ref() == Some(key) {
            self.release(cx);
        }
    }

    /// Write the value of `key` in its field.
    fn put_back(&mut self, key: &SharedString, cx: &mut Context<'_, Self>) {
        let text = self.row(key).and_then(|row| field_text(&row.control));
        let (Some((text, _)), Some(field)) = (text, self.fields.get_mut(key)) else {
            return;
        };
        field.input.update(cx, |input, cx| {
            input.set_text(&text, cx);
            input.set_state(FieldState::Normal, cx);
        });
        field.shown = text;
    }

    /// The value the field of `key` holds, if it is one, and its text.
    fn read_field(
        &self,
        key: &SharedString,
        cx: &Context<'_, Self>,
    ) -> Option<(Option<String>, String)> {
        let text = self.fields.get(key)?.input.read(cx).text().to_owned();
        let value = match &self.row(key)?.control {
            SettingControl::Number { range, .. } => {
                range.typed(&text).map(|number| range.text(number))
            }
            SettingControl::Color { .. } => {
                let digits = text.trim().trim_start_matches('#');
                color_of(&format!("#{digits}")).map(color_text)
            }
            SettingControl::Text { max_chars, .. } => {
                (text.chars().count() <= *max_chars).then(|| text.clone())
            }
            _ => None,
        };
        Some((value, text))
    }

    /// Tell the view that `key` has `value`, and show it at once.
    fn set(&mut self, key: &SharedString, value: String, held: bool, cx: &mut Context<'_, Self>) {
        if self.held.as_ref().is_some_and(|other| other != key) {
            self.release(cx);
        }
        let Some(at) = self.rows.iter().position(|row| row.key == *key) else {
            return;
        };
        match &mut self.rows[at].control {
            SettingControl::Number { value: now, .. } => {
                if let Ok(number) = value.parse() {
                    *now = number;
                }
            }
            SettingControl::Color { value: now } => {
                if let Some(color) = color_of(&value) {
                    *now = color;
                }
            }
            SettingControl::Toggle { on } => *on = value == "true",
            SettingControl::Choice { value: now, .. } | SettingControl::Text { value: now, .. } => {
                now.clone_from(&value);
            }
            SettingControl::File { name, problem } => {
                (*name, *problem) = (None, None);
            }
        }
        self.follow(at, cx);
        self.held = held.then(|| key.clone());
        let key = key.clone();
        cx.emit(SettingEvent::Set { key, value, held });
        cx.notify();
    }

    /// What was held is over.
    fn release(&mut self, cx: &mut Context<'_, Self>) {
        if self.held.take().is_some() {
            cx.emit(SettingEvent::Released);
            cx.notify();
        }
    }

    /// The numbers of the slider `part` of `key`, and where it stands.
    fn slider(&self, key: &SharedString, part: Part) -> Option<(NumberRange, f64)> {
        match (&self.row(key)?.control, part) {
            (SettingControl::Number { range, value, .. }, Part::Slider) => Some((*range, *value)),
            (SettingControl::Color { .. }, Part::Color(part)) => {
                Some((part.range(), self.sliders.get(key)?.0.get(part)))
            }
            _ => None,
        }
    }

    /// Move the slider `part` of `key` to `value`.
    fn slide(
        &mut self,
        key: &SharedString,
        part: Part,
        value: f64,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((range, now)) = self.slider(key, part) else {
            return;
        };
        if let Part::Color(part) = part {
            let Some((sliders, color)) = self.sliders.get_mut(key) else {
                return;
            };
            *sliders = sliders.with(part, value);
            let new = sliders.color();
            if new == *color {
                // A slider of a grey or of black moves alone.
                cx.notify();
                return;
            }
            *color = new;
            self.set(key, color_text(new), held, cx);
        } else if range.text(value) != range.text(now) {
            self.set(key, range.text(value), held, cx);
        }
    }

    /// Move the slider `part` of `key` as the keyboard's `pressed` does;
    /// whether it is such a key.
    fn slide_by_key(
        &mut self,
        key: &SharedString,
        part: Part,
        pressed: &str,
        repeated: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let moved = self
            .slider(key, part)
            .and_then(|(range, now)| range.for_key(now, pressed));
        let Some(value) = moved else {
            return false;
        };
        if !repeated {
            self.release(cx);
        }
        self.slide(key, part, value, true, cx);
        true
    }

    /// Show the sliders of the color `key`, or hide them.
    fn open_color(&mut self, key: &SharedString, cx: &mut Context<'_, Self>) {
        if !self.open.remove(key) {
            self.open.insert(key.clone());
        }
        cx.notify();
    }
}

/// What the field of `control` shows, and the most bytes it takes; `None`
/// for one without a field. A longer text is said to be wrong, not cut.
fn field_text(control: &SettingControl) -> Option<(String, usize)> {
    match control {
        SettingControl::Number { range, value, .. } => Some((range.text(*value), SHORT_FIELD)),
        SettingControl::Color { value } => Some((color_text(*value), SHORT_FIELD)),
        SettingControl::Text { value, max_chars } => {
            Some((value.clone(), (max_chars * 4).max(value.len()) + 256))
        }
        _ => None,
    }
}

/// The name a screen reader gives `part` of the setting `label`.
fn part_name(label: &str, part: Part) -> SharedString {
    let part = match part {
        Part::Slider | Part::Whole => return label.to_owned().into(),
        Part::Swatch => Key::SettingColorSliders,
        Part::Color(ColorPart::Hue) => Key::SettingHue,
        Part::Color(ColorPart::Saturation) => Key::InspectorSaturation,
        Part::Color(ColorPart::Brightness) => Key::InspectorBrightness,
        Part::Color(ColorPart::Opacity) => Key::InspectorOpacity,
        Part::ChooseFile => Key::SettingFileChoose,
        Part::ClearFile => Key::SettingFileClear,
    };
    say_with(Key::SettingPartOf, &[("label", label), ("part", say(part))]).into()
}
