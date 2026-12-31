//! The animation of the item inspected (ADR-0463): its keys on a line of
//! time, the numbers of the one chosen, how long it lasts, its speed, when
//! it plays, and a button that plays it now.
//!
//! Each change goes to the scene service as one entry of the history. The
//! numbers of a key are told from the item's own place, which is where the
//! animation ends: moving the item on the stage moves all of it.

mod draw;

use std::sync::Arc;

use gpui::{prelude::*, App, Context, Entity, FocusHandle, Focusable, Subscription, Window};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{ItemContent, Keyframe, SceneError, SceneItem, Timeline};
use openrecord_domain::studio::{Easing, StudioCanvas};

use super::super::scenes::words::refusal_key;
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{self, text, Key, Locale, Reason, Sentence};
use crate::services::UiServices;

/// The speeds offered.
const EASINGS: [Easing; 4] = [Easing::Linear, Easing::In, Easing::Out, Easing::InOut];
/// Most bytes a number takes.
const NUMBER_BYTES: usize = 12;

/// A number of the animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Number {
    /// How long the animation lasts, in milliseconds.
    Length,
    /// When the chosen key is, in milliseconds.
    Time,
    /// How far to the right of its place the item is there, in pixels.
    Right,
    /// How far under it, in pixels.
    Down,
    /// How much it is turned, in degrees.
    Turn,
    /// Its size, in percent of its own.
    Size,
    /// Its opacity, in percent of its own.
    Opacity,
}

impl Number {
    const ALL: [Self; 7] = [
        Self::Length,
        Self::Time,
        Self::Right,
        Self::Down,
        Self::Turn,
        Self::Size,
        Self::Opacity,
    ];

    const fn index(self) -> usize {
        self as usize
    }

    const fn label(self) -> Key {
        match self {
            Self::Length => Key::AnimationLength,
            Self::Time => Key::AnimationTime,
            Self::Right => Key::AnimationRight,
            Self::Down => Key::AnimationDown,
            Self::Turn => Key::AnimationTurn,
            Self::Size => Key::AnimationSize,
            Self::Opacity => Key::AnimationOpacity,
        }
    }

    /// Its value in `line`, whose chosen key is `key`.
    fn of(self, line: &Timeline, key: Option<&Keyframe>) -> Option<f64> {
        if self == Self::Length {
            return Some(line.length_ms.into());
        }
        let key = key?;
        Some(match self {
            Self::Length | Self::Time => key.at_ms.into(),
            Self::Right => key.offset.x.into(),
            Self::Down => key.offset.y.into(),
            Self::Turn => key.turn_deg.into(),
            Self::Size => f64::from(key.size) * 100.0,
            Self::Opacity => f64::from(key.opacity) * 100.0,
        })
    }

    /// Put `value` in `line`, whose chosen key is `key`. Returns the place of
    /// that key, which its time may change. The line may then be refused.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked after
    fn put(self, line: &mut Timeline, key: usize, value: f64) -> usize {
        // Far past what is taken, and still a whole number.
        let ms = value.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        if self == Self::Length {
            line.length_ms = ms;
            return key;
        }
        let Some(chosen) = line.keys.get_mut(key) else {
            return key;
        };
        let small = value as f32;
        match self {
            Self::Length => {}
            Self::Time => {
                let moved = Keyframe {
                    at_ms: ms,
                    ..*chosen
                };
                line.keys.remove(key);
                return line.insert(moved);
            }
            Self::Right => chosen.offset.x = small,
            Self::Down => chosen.offset.y = small,
            Self::Turn => chosen.turn_deg = small,
            Self::Size => chosen.size = small / 100.0,
            Self::Opacity => chosen.opacity = small / 100.0,
        }
        key
    }
}

/// `value` as its field shows it: whole, or with two decimals at most.
fn shown(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    // Never "-0".
    (rounded + 0.0).to_string()
}

/// Why an edit was refused, for the user.
fn refused(error: SceneError) -> Sentence {
    let key = refusal_key(&error);
    Sentence::new(Key::InspectNotApplied).with_clause("error", Reason::new(error, key))
}

/// A number typed, with a comma or a point.
fn parse(typed: &str) -> Option<f64> {
    let typed = typed.trim().trim_end_matches(['%', '°']).trim_end();
    let value = typed.replace(',', ".").parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

/// The item whose animation is edited.
#[derive(Debug, Clone, PartialEq)]
struct Edited {
    scene: SceneId,
    canvas: StudioCanvas,
    item: SceneItemId,
    /// Whether it shows a source, which alone has an opacity.
    source: bool,
    line: Option<Timeline>,
}

/// A number's field.
struct NumberField {
    input: Entity<TextInput>,
    /// What it was last filled with, to tell typing apart; `None` to fill
    /// it whatever it holds.
    written: Option<String>,
}

/// The Tab stops beside the fields.
struct Stops {
    add: FocusHandle,
    play: FocusHandle,
    keys: FocusHandle,
    remove: FocusHandle,
    easing: FocusHandle,
    on_start: FocusHandle,
    repeats: FocusHandle,
    clear: FocusHandle,
}

/// The animation of the item inspected. See the module documentation.
pub(super) struct AnimationEditor {
    service: Arc<SceneService>,
    edited: Option<Edited>,
    /// The place of the key chosen.
    chosen: usize,
    fields: Vec<NumberField>,
    refused: Option<Number>,
    notice: Option<Sentence>,
    focus: Stops,
    /// The focus leaving the fields, watched from the first render on.
    leaving: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl AnimationEditor {
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        let service = Arc::clone(&cx.global::<UiServices>().scenes.service);
        let language = locale::language(cx);
        let mut subscriptions = vec![cx.observe_global::<Locale>(Self::relabel)];
        let fields = Number::ALL.map(|number| {
            let name = text(number.label(), language);
            let input = cx.new(|cx| TextInput::plain("", name, NUMBER_BYTES, cx));
            subscriptions.push(cx.subscribe(
                &input,
                move |editor, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => editor.commit(number, cx),
                    TextInputEvent::Changed => editor.accept(number, cx),
                    TextInputEvent::Cancelled => editor.put_back(number, cx),
                },
            ));
            NumberField {
                input,
                written: None,
            }
        });
        let stop = || cx.focus_handle().tab_stop(true);
        Self {
            service,
            edited: None,
            chosen: 0,
            fields: fields.into(),
            refused: None,
            notice: None,
            focus: Stops {
                add: stop(),
                play: stop(),
                keys: stop(),
                remove: stop(),
                easing: stop(),
                on_start: stop(),
                repeats: stop(),
                clear: stop(),
            },
            leaving: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Edit `item` of `scene`, as `canvas` shows it.
    pub(super) fn show(
        &mut self,
        scene: SceneId,
        canvas: StudioCanvas,
        item: &SceneItem,
        cx: &mut Context<'_, Self>,
    ) {
        let edited = Edited {
            scene,
            canvas,
            item: item.id,
            source: matches!(item.content, ItemContent::Source(_)),
            line: item.timeline.clone(),
        };
        if self.edited.as_ref() == Some(&edited) {
            return;
        }
        let other = self
            .edited
            .as_ref()
            .is_none_or(|before| (before.scene, before.item) != (scene, item.id));
        if other {
            self.chosen = 0;
            self.start_over();
        }
        self.edited = Some(edited);
        self.sync(cx);
    }

    fn start_over(&mut self) {
        self.refused = None;
        self.notice = None;
        for field in &mut self.fields {
            field.written = None;
        }
    }

    fn line(&self) -> Option<&Timeline> {
        self.edited.as_ref()?.line.as_ref()
    }

    fn key(&self) -> Option<&Keyframe> {
        self.line()?.keys.get(self.chosen)
    }

    /// The numbers shown: none without an animation, and no opacity for what
    /// has none.
    fn numbers(&self) -> Vec<Number> {
        let source = self.edited.as_ref().is_some_and(|edited| edited.source);
        let key = self.key().is_some();
        let shown = |number: &Number| match number {
            Number::Length => true,
            Number::Opacity => key && source,
            _ => key,
        };
        if self.line().is_none() {
            return Vec::new();
        }
        Number::ALL.into_iter().filter(shown).collect()
    }

    fn input(&self, number: Number) -> &Entity<TextInput> {
        &self.fields[number.index()].input
    }

    /// The Tab stops drawn, in their order.
    pub(super) fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops = Vec::new();
        let Some(line) = self.line() else {
            stops.extend(self.edited.is_some().then(|| self.focus.add.clone()));
            return stops;
        };
        stops.push(self.focus.play.clone());
        stops.push(self.focus.add.clone());
        if !line.keys.is_empty() {
            stops.push(self.focus.keys.clone());
        }
        let numbers = self.numbers();
        let field = |number: &Number| self.input(*number).focus_handle(cx);
        stops.extend(numbers.iter().skip(1).map(field));
        if self.key().is_some() {
            stops.push(self.focus.remove.clone());
        }
        stops.extend(numbers.iter().take(1).map(field));
        stops.push(self.focus.easing.clone());
        stops.push(self.focus.on_start.clone());
        stops.push(self.focus.repeats.clone());
        stops.push(self.focus.clear.clone());
        stops
    }

    /// Fill the fields nobody is typing in.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        let keys = self.line().map_or(0, |line| line.keys.len());
        self.chosen = self.chosen.min(keys.saturating_sub(1));
        for number in Number::ALL {
            let value = self.line().and_then(|line| number.of(line, self.key()));
            let fresh = value.map_or_default(shown);
            let state = if self.refused == Some(number) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            let typing = self.is_typed(number, cx);
            let field = &mut self.fields[number.index()];
            field.input.update(cx, |input, cx| {
                if !typing {
                    input.set_text(&fresh, cx);
                }
                input.set_state(state, cx);
            });
            if !typing {
                field.written = Some(fresh);
            }
        }
        cx.notify();
    }

    fn relabel(&mut self, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        for number in Number::ALL {
            let name = text(number.label(), language);
            self.input(number)
                .update(cx, |input, cx| input.set_labels("", name, cx));
        }
        cx.notify();
    }

    /// Whether `number`'s field holds something typed and not taken.
    fn is_typed(&self, number: Number, cx: &Context<'_, Self>) -> bool {
        let field = &self.fields[number.index()];
        field
            .written
            .as_ref()
            .is_some_and(|written| field.input.read(cx).text() != written)
    }

    fn accept(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        if self.refused == Some(number) {
            self.refused = None;
            self.sync(cx);
        }
    }

    fn put_back(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        self.refused = None;
        self.notice = None;
        self.fields[number.index()].written = None;
        self.sync(cx);
    }

    /// Take the number typed in the field of `number`.
    fn commit(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        let typed = parse(self.input(number).read(cx).text());
        let (Some(value), Some(mut line)) = (typed, self.line().cloned()) else {
            self.refused = Some(number);
            self.notice = Some(Sentence::new(Key::AnimationNumber));
            self.sync(cx);
            return;
        };
        let before = line.clone();
        let chosen = number.put(&mut line, self.chosen, value);
        if line == before {
            self.put_back(number, cx);
            return;
        }
        if number == Number::Time && line.keys.len() < before.keys.len() {
            // Two keys at one time: neither goes without being removed.
            self.refused = Some(number);
            self.notice = Some(Sentence::new(Key::AnimationTaken));
            self.sync(cx);
            return;
        }
        self.fields[number.index()].written = None;
        if self.set(Some(line), cx) {
            self.chosen = chosen;
            self.put_back(number, cx);
        } else {
            self.refused = Some(number);
            // What was typed stays, to be corrected.
            self.fields[number.index()].written = Some(String::new());
            self.sync(cx);
        }
    }

    /// The focus left the field of `number`: take what was typed there, or
    /// put its number back.
    fn leave(&mut self, number: Number, cx: &mut Context<'_, Self>) {
        if self.line().is_none() || !self.is_typed(number, cx) {
            return;
        }
        self.commit(number, cx);
        if self.refused == Some(number) {
            self.put_back(number, cx);
        }
    }

    /// Give the item the animation `line`. Returns whether it was taken;
    /// otherwise says why.
    fn set(&mut self, line: Option<Timeline>, cx: &mut Context<'_, Self>) -> bool {
        let Some(edited) = &self.edited else {
            return false;
        };
        let (scene, canvas, item) = (edited.scene, edited.canvas, edited.item);
        let result = self
            .service
            .set_item_timeline_on(scene, canvas, item, line.clone());
        match result {
            Ok(item) => {
                if let Some(edited) = &mut self.edited {
                    // A Mobile canvas that followed has a list of its own now.
                    edited.item = item;
                    edited.line = line;
                }
                self.notice = None;
                self.sync(cx);
                true
            }
            Err(error) => {
                self.notice = Some(refused(error));
                self.sync(cx);
                false
            }
        }
    }

    /// Change the animation as `change` says.
    fn change(&mut self, change: impl FnOnce(&mut Timeline), cx: &mut Context<'_, Self>) {
        if let Some(mut line) = self.line().cloned() {
            change(&mut line);
            self.start_over();
            self.set(Some(line), cx);
        }
    }

    /// Add a key: the first one of an item with no animation makes it appear;
    /// another goes half way between the one chosen and what follows, where
    /// the item is then.
    fn add_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(edited) = &self.edited else {
            return;
        };
        let mut line = edited.line.clone().unwrap_or_default();
        let key = match line.keys.get(self.chosen) {
            Some(chosen) => {
                let next = line.keys.get(self.chosen + 1);
                let next = next.map_or(line.length_ms, |next| next.at_ms);
                let at_ms = u32::midpoint(chosen.at_ms, next);
                let there = line.at(at_ms.into()).unwrap_or(Keyframe::at_rest(at_ms));
                Keyframe { at_ms, ..there }
            }
            None if edited.source => Keyframe {
                opacity: 0.0,
                ..Keyframe::at_rest(0)
            },
            None => Keyframe {
                size: 0.0,
                ..Keyframe::at_rest(0)
            },
        };
        let count = line.keys.len();
        let index = line.insert(key);
        if line.keys.len() == count {
            // No room between two keys a millisecond apart.
            self.notice = Some(Sentence::new(Key::AnimationNoRoom));
            self.sync(cx);
            return;
        }
        self.start_over();
        if self.set(Some(line), cx) {
            self.choose(index, cx);
        }
    }

    /// Remove the key chosen, and the animation with its last one.
    fn remove_key(&mut self, cx: &mut Context<'_, Self>) {
        let Some(mut line) = self.line().cloned() else {
            return;
        };
        if self.chosen < line.keys.len() {
            line.keys.remove(self.chosen);
        }
        self.start_over();
        self.set((!line.keys.is_empty()).then_some(line), cx);
    }

    fn choose(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.chosen = index;
        self.start_over();
        self.sync(cx);
    }

    /// Play the animation from its start.
    fn play(&mut self, plays: bool, cx: &mut Context<'_, Self>) {
        if let Some(edited) = &self.edited {
            let played = self.service.play_item(edited.scene, edited.item, plays);
            self.notice = played.err().map(refused);
            cx.notify();
        }
    }

    /// Watch the focus leaving the fields.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.leaving.is_empty() {
            return;
        }
        for number in Number::ALL {
            let focus = self.input(number).focus_handle(cx);
            let left = cx.on_focus_out(&focus, window, move |editor, _, _, cx| {
                editor.leave(number, cx);
            });
            self.leaving.push(left);
        }
    }
}

#[cfg(test)]
mod tests;
