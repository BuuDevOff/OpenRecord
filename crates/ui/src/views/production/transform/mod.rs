//! The transform editor (TASK.md 5.4, ADR-0272): the numbers of the
//! items selected in the scenes rail, typed rather than dragged.
//!
//! For one item it shows its position, size, rotation and crop as fields,
//! its alignment and its bounds (none, or a fit, their size and the
//! content's alignment in them) as choices, buttons that align it on the
//! canvas, and Reset. For several items it shows where their extent lies
//! and how large it is, and buttons that align them with each other;
//! locked items stay where they are. The scale filter of the items that
//! show a source is chosen here too (ADR-0293). It follows the selection
//! while it is open, on the canvas it is on (ADR-0419): the numbers are in
//! the pixels of the PC canvas or of the Mobile one, and the title says
//! which when there are two. The values follow the scene, whoever changes it.
//!
//! Every change goes through `SceneService::set_item_transforms_on`, so it
//! is one undo step: a typed value (Enter), a press, and an arrow key held
//! on a field (1 a press, 10 with Shift; 15 degrees for the rotation),
//! whose values share one gesture. Numbers are written and read in the
//! chosen language. Ctrl+E (Cmd+E on macOS) opens and closes it from
//! Production; Escape closes it; Tab and Shift+Tab go round its controls;
//! the undo keys step the scene's history from anywhere in it.

mod draw;
mod model;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use gpui::{
    actions, div, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement,
    KeyBinding, Keystroke, ParentElement as _, ScrollHandle, SharedString, Styled as _,
    Subscription, Task, Window,
};
use openrecord_application::services::scene::{renamed_ids, GestureId, SceneService};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    Alignment, Bounds, BoundsFit, ItemContent, RectF, ScaleFilter, SceneCollection, SceneError,
    Transform,
};
use openrecord_domain::studio::StudioCanvas;

use self::draw::scale::{scaled, Scaled};
use self::model::{item_name, parse, several_title, Field, One, Target};
use super::arrange::{self, align_target, aligned, bounded, chosen, realigned, Align, Placed};
use super::hotkeys::{follow_part_shortcuts, is_part_shortcut};
use super::measures::Measures;
use super::scenes::keys::{REDO_KEYS, UNDO_KEYS};
use super::scenes::{on_canvas, ScenesRail};
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{self, text, Key, Language, Locale};
use crate::services::UiServices;
use crate::tokens::px;

/// The keys that open and close the editor: Cmd+E on macOS.
#[cfg(target_os = "macos")]
pub(super) const EDIT_KEYS: &[&str] = &["cmd-e"];
/// The keys that open and close the editor: Ctrl+E.
#[cfg(not(target_os = "macos"))]
pub(super) const EDIT_KEYS: &[&str] = &["ctrl-e"];

/// Most bytes a number field takes.
const NUMBER_BYTES: usize = 24;

/// How far the editor floats from the window's top edge.
const OVERLAY_TOP: f32 = 72.0;
/// How far it floats from the window's right edge.
const OVERLAY_RIGHT: f32 = 24.0;

actions!(
    transform_editor,
    [
        /// Open the transform editor on the selection, from a menu.
        EditTransform,
        /// Close the transform editor.
        CloseTransform,
        /// Undo the last scene edit.
        UndoTransform,
        /// Redo the last undone scene edit.
        RedoTransform,
    ]
);

/// Key context set by the editor's panel; deeper than Production's, so
/// Escape closes the editor first.
pub(super) const KEY_CONTEXT: &str = "TransformEditor";

/// Bind Escape and the scene's undo and redo keys, as the user has them,
/// in the editor.
fn bind_keys(cx: &mut App) {
    let mut bindings = vec![KeyBinding::new("escape", CloseTransform, Some(KEY_CONTEXT))];
    bindings.extend(
        UNDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, UndoTransform, Some(KEY_CONTEXT))),
    );
    bindings.extend(
        REDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, RedoTransform, Some(KEY_CONTEXT))),
    );
    cx.bind_keys(bindings);
    follow_part_shortcuts(cx);
}

/// Whether `keystroke` opens or closes the editor.
pub(super) fn is_edit_key(keystroke: &Keystroke, cx: &App) -> bool {
    is_part_shortcut(gpui::Action::name(&EditTransform), keystroke, cx)
}

/// The editor floating over the tab near the window's top right corner,
/// when it is open, as the source inspector floats.
pub(super) fn overlay(editor: &Entity<TransformEditor>, cx: &App) -> Option<impl IntoElement> {
    editor.read(cx).is_open().then(|| {
        div()
            .absolute()
            .top(px(OVERLAY_TOP))
            .right(px(OVERLAY_RIGHT))
            .child(editor.clone())
    })
}

/// A control of the editor that takes the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Stop {
    Close,
    Field(Field),
    /// The alignment that pins the item's position.
    Pin(Alignment),
    /// No bounds, or bounds with this fit.
    Fit(Option<BoundsFit>),
    /// Where the content sits in its bounds.
    BoundsPin(Alignment),
    /// The scale filter of the items showing a source (ADR-0293).
    Scale(ScaleFilter),
    /// Align on the canvas, or with each other.
    Align(Align),
    Reset,
}

/// What the editor shows.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    /// The canvas the items are on.
    on: StudioCanvas,
    scene: SceneId,
    /// The items selected, as the rail lists them.
    selected: Vec<SceneItemId>,
    title: String,
    target: Target,
    /// The scale filter of the items that show a source.
    scale: Option<Scaled>,
}

/// The transform editor.
pub struct TransformEditor {
    service: Arc<SceneService>,
    /// The rail, which owns the selection.
    rail: Entity<ScenesRail>,
    open: bool,
    /// The scene service's `opened()` when the editor opened: a
    /// collection switch closes it.
    opened: u64,
    shown: Option<Shown>,
    /// The scenes that was read from.
    read: Option<Arc<SceneCollection>>,
    /// The fields, made the first time the editor opens.
    inputs: HashMap<Field, Entity<TextInput>>,
    /// What each field was last filled with, to tell typing apart.
    written: HashMap<Field, String>,
    /// The field whose text was refused.
    invalid: Option<Field>,
    /// Why the last change was refused.
    notice: Option<SharedString>,
    /// The panel, which takes the keys no control takes.
    focus: FocusHandle,
    stops: HashMap<Stop, FocusHandle>,
    /// The stops drawn in the last frame, in the order Tab visits them.
    order: Vec<Stop>,
    /// Whether the keyboard moved the focus last, for the focus ring.
    keyboard: bool,
    /// The arrow key held on a field, and its gesture.
    held: Option<(Field, GestureId)>,
    /// A stop to focus once it is drawn; the first stop drawn when it is
    /// not.
    pending_focus: Option<Stop>,
    /// The panel's scrolling, so that the control Tab reaches shows.
    scroll: ScrollHandle,
    /// Which of the panel's children holds each stop, from the last
    /// frame.
    places: HashMap<Stop, usize>,
    /// The child being drawn, while the panel is drawn.
    section: usize,
    /// The language the fields were filled in.
    language: Language,
    subscriptions: Vec<Subscription>,
    _watch: Task<()>,
}

impl fmt::Debug for TransformEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Item names are the user's content: counts only.
        f.debug_struct("TransformEditor")
            .field("open", &self.open)
            .field(
                "selected",
                &self.shown.as_ref().map(|shown| shown.selected.len()),
            )
            .finish_non_exhaustive()
    }
}

impl Focusable for TransformEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TransformEditor {
    /// A closed editor of the items selected in `rail`. It makes nothing
    /// and reads nothing until it opens.
    pub fn new(rail: Entity<ScenesRail>, cx: &mut Context<'_, Self>) -> Self {
        bind_keys(cx);
        let service = Arc::clone(&cx.global::<UiServices>().scenes.service);
        let mut changes = service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while changes.changed().await.is_some() {
                if this.update(cx, Self::sync).is_err() {
                    break;
                }
            }
        });
        let selection = cx.observe(&rail, |editor: &mut Self, _, cx| editor.sync(cx));
        let language = cx.observe_global::<Locale>(|editor: &mut Self, cx| editor.relabel(cx));
        Self {
            opened: service.opened(),
            read: None,
            service,
            rail,
            open: false,
            shown: None,
            inputs: HashMap::new(),
            written: HashMap::new(),
            invalid: None,
            notice: None,
            focus: cx.focus_handle(),
            stops: HashMap::new(),
            order: Vec::new(),
            keyboard: false,
            held: None,
            pending_focus: None,
            scroll: ScrollHandle::new(),
            places: HashMap::new(),
            section: 0,
            language: locale::language(cx),
            subscriptions: vec![selection, language],
            _watch: watch,
        }
    }

    /// Whether the editor is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// What the panel is titled, with something to edit.
    #[cfg(test)]
    pub(super) fn title(&self) -> Option<String> {
        self.shown.as_ref().map(|shown| shown.title.clone())
    }

    /// Open the editor on the selection, the focus on its first field, or
    /// close it.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open {
            self.close(cx);
        } else {
            self.open(window, cx);
        }
    }

    /// Open the editor on the selection, the focus on its first field.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.make_fields(window, cx);
        self.open = true;
        self.opened = self.service.opened();
        self.notice = None;
        self.invalid = None;
        self.written.clear();
        self.sync(cx);
        self.pending_focus = Some(Stop::Field(Field::X));
        window.refresh();
        cx.notify();
    }

    /// Close the editor.
    pub fn close(&mut self, cx: &mut Context<'_, Self>) {
        self.end_held();
        if self.open {
            self.open = false;
            self.shown = None;
            self.read = None;
            self.notice = None;
            self.invalid = None;
            self.order.clear();
            cx.notify();
        }
    }

    /// Make the fields, once. A number typed in a field and left without
    /// Enter is applied when the focus leaves it, or put back when it is
    /// not one.
    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.inputs.is_empty() {
            return;
        }
        let language = locale::language(cx);
        for field in Field::ALL {
            let name = field.name(language);
            let input = cx.new(|cx| TextInput::plain("", name, NUMBER_BYTES, cx));
            let events =
                cx.subscribe(
                    &input,
                    move |editor, _, event: &TextInputEvent, cx| match event {
                        TextInputEvent::Submitted => editor.commit(field, cx),
                        TextInputEvent::Cancelled => editor.cancel(field, cx),
                        TextInputEvent::Changed => editor.clear_invalid(field, cx),
                    },
                );
            let focus = input.focus_handle(cx);
            let left = cx.on_focus_out(&focus, window, move |editor, _, _, cx| {
                editor.leave(field, cx);
            });
            self.subscriptions.extend([events, left]);
            self.inputs.insert(field, input);
        }
    }

    /// The language changed: name the fields and write their numbers in
    /// it.
    fn relabel(&mut self, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        if language == self.language {
            return;
        }
        self.language = language;
        for (field, input) in &self.inputs {
            let name = field.name(language);
            input.update(cx, |input, cx| input.set_labels("", name, cx));
        }
        self.written.clear();
        self.sync(cx);
    }

    /// What the editor shows now, from the scene service and the rail.
    fn read_target(&self, cx: &App) -> Option<Shown> {
        let rail = self.rail.read(cx);
        let on = rail.selected_canvas();
        let scene = rail.scene_id_on(on)?;
        let snapshot = self.service.snapshot();
        let selected = rail.selected_on(on).to_vec();
        let sizes = Measures::read(on, cx);
        let layout = arrange::layout(&snapshot, scene, on.stage(), &|source| sizes.get(source));
        let language = self.language;
        let one = |item: SceneItemId, placed: Option<&Placed>| {
            let found = snapshot.item(scene, item)?;
            Some((
                item_name(&snapshot, found, language),
                Target::One(Box::new(One {
                    item,
                    // As the canvas shows it: a chat can have a place of its
                    // own on a Mobile canvas that follows the PC one.
                    transform: placed.map_or(found.transform, |placed| placed.transform),
                    group: matches!(found.content, ItemContent::Group(_)),
                    locked: found.locked,
                    placed: placed.cloned(),
                })),
            ))
        };
        let (title, target) = match selected.as_slice() {
            [] => return None,
            [item] => one(*item, layout.item(*item))?,
            _ => {
                let items = chosen(&layout, &selected);
                match items.as_slice() {
                    [] => return None,
                    [placed] => one(placed.id, Some(placed))?,
                    _ => (
                        several_title(items.len(), language),
                        Target::Several(items.into_iter().cloned().collect()),
                    ),
                }
            }
        };
        let title = if rail.lists(StudioCanvas::Mobile) {
            on_canvas(&title, on)
        } else {
            title
        };
        Some(Shown {
            on,
            scale: scaled(&snapshot, scene, &selected, language),
            scene,
            selected,
            title,
            target,
        })
    }

    /// Show the selection as the service holds it, and fill the fields
    /// the user is not typing in; close when the collection was switched.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        if !self.open {
            return;
        }
        if self.service.opened() != self.opened {
            self.close(cx);
            return;
        }
        // The rail reads the scenes first: the selection is its own.
        self.rail.update(cx, ScenesRail::sync);
        let mut shown = self.read_target(cx);
        let reselected = shown
            .as_ref()
            .map(|shown| (shown.on, shown.selected.clone()))
            != self.shown.as_ref().map(|shown| {
                let named = self.renamed(shown);
                let ids = shown.selected.iter();
                let ids = ids.map(|id| named.get(id).copied().unwrap_or(*id));
                (shown.on, ids.collect())
            });
        if reselected {
            self.end_held();
            self.invalid = None;
            self.notice = self.apply_typed(cx);
            self.written.clear();
            // Read again: a member moves with its group, and the edit may
            // have given the items of the Mobile canvas other identifiers.
            self.rail.update(cx, ScenesRail::sync);
            shown = self.read_target(cx);
        }
        let language = self.language;
        for field in Field::ALL {
            let Some(input) = self.inputs.get(&field).cloned() else {
                continue;
            };
            let value = shown.as_ref().and_then(|shown| shown.target.read(field));
            let fresh =
                value.map_or_else(String::new, |value| model::format(value, field, language));
            let typed = input.read(cx).text().to_owned();
            let typing = self
                .written
                .get(&field)
                .is_some_and(|written| *written != typed);
            let editable = shown
                .as_ref()
                .is_some_and(|shown| shown.target.editable(field));
            let state = if !editable {
                FieldState::Disabled
            } else if self.invalid == Some(field) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| {
                if !typing {
                    input.set_text(&fresh, cx);
                }
                input.set_state(state, cx);
            });
            if !typing {
                self.written.insert(field, fresh);
            }
        }
        if self.shown != shown {
            self.shown = shown;
        }
        self.read = Some(self.service.snapshot());
        cx.notify();
    }

    /// The selection moves on from what the editor shows: give those
    /// items the numbers typed in the fields and not applied yet, as
    /// leaving the field does. A press on the canvas selects another item
    /// before GPUI tells that the field lost the focus. Returns why a
    /// number was refused.
    fn apply_typed(&mut self, cx: &mut Context<'_, Self>) -> Option<SharedString> {
        let before = self.shown.as_ref()?;
        let mut refused = None;
        for field in Field::ALL {
            let typed = self.inputs.get(&field)?.read(cx).text();
            if self
                .written
                .get(&field)
                .is_none_or(|written| written == typed)
            {
                continue;
            }
            let Some(value) = parse(typed, self.language) else {
                continue;
            };
            let changes = before.target.edit(field, value);
            let made = !changes.is_empty() && self.edit(before, changes, None).is_ok();
            if !made {
                refused = Some(text(Key::TransformNotApplied, self.language).into());
            }
        }
        refused
    }

    fn language(&self) -> Language {
        self.language
    }

    /// The text of `field` was submitted: give it its value.
    fn commit(&mut self, field: Field, cx: &mut Context<'_, Self>) {
        let Some(input) = self.inputs.get(&field) else {
            return;
        };
        let typed = input.read(cx).text().to_owned();
        let Some(value) = parse(&typed, self.language()) else {
            self.refuse(field, Key::TransformNotANumber, cx);
            return;
        };
        self.end_held();
        // Filled again with the value as the scene takes it.
        self.written.insert(field, typed);
        self.set_field(field, value, None, cx);
    }

    /// The focus left `field`: apply what was typed there, or put back
    /// its value when it is not a number.
    fn leave(&mut self, field: Field, cx: &mut Context<'_, Self>) {
        let Some(input) = self.inputs.get(&field).cloned() else {
            return;
        };
        let typed = input.read(cx).text().to_owned();
        let written = self.written.get(&field).cloned().unwrap_or_default();
        if !self.open || typed == written {
            return;
        }
        if parse(&typed, self.language()).is_some() {
            self.commit(field, cx);
        } else {
            input.update(cx, |input, cx| input.set_text(&written, cx));
            self.clear_invalid(field, cx);
            self.sync(cx);
        }
    }

    /// Escape: put back the text of the field that has the focus, or
    /// close the editor when nothing was typed there or no field has the
    /// focus. Escape is bound in the panel, so it comes here before the
    /// field sees it.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = Field::ALL.into_iter().find(|field| {
            self.inputs
                .get(field)
                .is_some_and(|input| input.focus_handle(cx).is_focused(window))
        });
        match focused {
            Some(field) => self.cancel(field, cx),
            None => self.close(cx),
        }
    }

    /// Escape in `field`: put back its value, or close the editor when
    /// nothing was typed.
    fn cancel(&mut self, field: Field, cx: &mut Context<'_, Self>) {
        let Some(input) = self.inputs.get(&field).cloned() else {
            return;
        };
        let written = self.written.get(&field).cloned().unwrap_or_default();
        if input.read(cx).text() == written && self.invalid != Some(field) {
            self.close(cx);
            return;
        }
        input.update(cx, |input, cx| input.set_text(&written, cx));
        self.clear_invalid(field, cx);
        self.notice = None;
        self.sync(cx);
    }

    fn clear_invalid(&mut self, field: Field, cx: &mut Context<'_, Self>) {
        if self.invalid == Some(field) {
            self.invalid = None;
            if let Some(input) = self.inputs.get(&field) {
                input.update(cx, |input, cx| input.set_state(FieldState::Normal, cx));
            }
            cx.notify();
        }
    }

    /// `field` was refused, for the reason `why`.
    fn refuse(&mut self, field: Field, why: Key, cx: &mut Context<'_, Self>) {
        self.invalid = Some(field);
        self.notice = Some(text(why, self.language()).into());
        if let Some(input) = self.inputs.get(&field) {
            input.update(cx, |input, cx| input.set_state(FieldState::Invalid, cx));
        }
        cx.notify();
    }

    /// Give `field` the value `value`, in `gesture` if any.
    fn set_field(
        &mut self,
        field: Field,
        value: f64,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(shown) = &self.shown else {
            return;
        };
        let changes = shown.target.edit(field, value);
        if changes.is_empty() {
            self.refuse(field, Key::TransformOutOfRange, cx);
            return;
        }
        self.invalid = None;
        self.change(changes, gesture, cx);
    }

    /// The identifiers the items of `shown` were given since they were
    /// read, when their Mobile canvas got a list of its own meanwhile, or
    /// follows the PC one again.
    fn renamed(&self, shown: &Shown) -> HashMap<SceneItemId, SceneItemId> {
        if shown.on == StudioCanvas::Pc {
            return HashMap::new();
        }
        let now = self.service.snapshot();
        self.read
            .as_ref()
            .and_then(|before| before.scene(shown.scene))
            .and_then(|before| Some(renamed_ids(before, now.scene(shown.scene)?)))
            .unwrap_or_default()
    }

    /// Make `changes` to the items of `shown` as one step, or in `gesture`.
    fn edit(
        &self,
        shown: &Shown,
        mut changes: Vec<(SceneItemId, Transform)>,
        gesture: Option<GestureId>,
    ) -> Result<(), SceneError> {
        let named = self.renamed(shown);
        for (item, _) in &mut changes {
            *item = named.get(item).copied().unwrap_or(*item);
        }
        self.service
            .set_item_transforms_on(shown.scene, shown.on, &changes, gesture)
            .map(|_| ())
    }

    /// Make `changes` to what is shown as one step, or in `gesture`.
    fn change(
        &mut self,
        changes: Vec<(SceneItemId, Transform)>,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(shown) = &self.shown else {
            return;
        };
        let result = self.edit(shown, changes, gesture);
        self.report(result, cx);
    }

    /// Say why a change was refused, and show the scene as it is now.
    fn report(&mut self, result: Result<(), SceneError>, cx: &mut Context<'_, Self>) {
        self.notice = result.err().map(|error| {
            let why = match error {
                SceneError::Locked => Key::TransformLockedNotice,
                _ => Key::TransformNotApplied,
            };
            text(why, self.language()).into()
        });
        self.sync(cx);
    }

    /// An arrow key on `field`: step its value up or down, `large` with
    /// Shift. A held key continues the press's gesture.
    fn step(
        &mut self,
        field: Field,
        up: bool,
        large: bool,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(value) = self
            .shown
            .as_ref()
            .filter(|shown| shown.target.editable(field))
            .and_then(|shown| shown.target.read(field))
        else {
            return;
        };
        let gesture = match self.held {
            Some((current, gesture)) if held && current == field => gesture,
            _ => {
                self.end_held();
                let gesture = self.service.begin_gesture();
                self.held = Some((field, gesture));
                gesture
            }
        };
        let by = field.step(large);
        let next = if up { value + by } else { value - by };
        // The field shows the new value even while it has the focus.
        if let Some(input) = self.inputs.get(&field) {
            let typed = input.read(cx).text().to_owned();
            self.written.insert(field, typed);
        }
        self.set_field(field, next, Some(gesture), cx);
    }

    /// The arrow key was released: its steps are one undo entry.
    fn end_held(&mut self) {
        if let Some((_, gesture)) = self.held.take() {
            self.service.end_gesture(gesture);
        }
    }

    /// A press on the button `stop`.
    fn press(&mut self, stop: Stop, cx: &mut Context<'_, Self>) {
        self.end_held();
        if let Stop::Scale(filter) = stop {
            self.set_scale(filter, cx);
            return;
        }
        let Some(shown) = &self.shown else {
            return;
        };
        let changes = match (&shown.target, stop) {
            (Target::One(one), Stop::Pin(alignment)) => one
                .placed
                .as_ref()
                .and_then(|placed| realigned(placed, alignment))
                .map(|transform| vec![(one.item, transform)]),
            (Target::One(one), Stop::Fit(fit)) => one
                .placed
                .as_ref()
                .and_then(|placed| bounded(placed, fit))
                .map(|transform| vec![(one.item, transform)]),
            (Target::One(one), Stop::BoundsPin(alignment)) => one.transform.bounds.map(|bounds| {
                let transform = Transform {
                    bounds: Some(Bounds {
                        align: alignment,
                        ..bounds
                    }),
                    ..one.transform
                };
                vec![(one.item, transform)]
            }),
            (Target::One(one), Stop::Reset) => Some(vec![(one.item, Transform::IDENTITY)]),
            (Target::Several(items), Stop::Reset) => Some(
                items
                    .iter()
                    .filter(|placed| !placed.locked)
                    .map(|placed| (placed.id, Transform::IDENTITY))
                    .collect(),
            ),
            (target, Stop::Align(align)) => {
                let items: Vec<&Placed> = match target {
                    Target::One(one) => one.placed.iter().collect(),
                    Target::Several(items) => items.iter().collect(),
                };
                align_target(&items, shown.on.stage()).map(|to: RectF| aligned(&items, align, to))
            }
            _ => None,
        };
        let locked = match &shown.target {
            Target::One(one) => one.locked,
            Target::Several(items) => items.iter().all(|placed| placed.locked),
        };
        match changes {
            Some(changes) if !locked => self.change(changes, None, cx),
            _ => cx.notify(),
        }
    }

    /// Step the scene's history back (`undo`) or forward.
    fn step_history(&mut self, undo: bool, cx: &mut Context<'_, Self>) {
        self.end_held();
        let result = if undo {
            self.service.undo()
        } else {
            self.service.redo()
        };
        self.report(result.map(|_| ()), cx);
    }

    /// The focus handle of a button, made the first time it is drawn.
    fn stop(&mut self, stop: Stop, cx: &mut Context<'_, Self>) -> FocusHandle {
        if let Stop::Field(field) = stop {
            if let Some(input) = self.inputs.get(&field) {
                return input.focus_handle(cx);
            }
        }
        self.stops
            .entry(stop)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}
