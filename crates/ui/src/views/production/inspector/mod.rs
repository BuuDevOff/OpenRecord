//! The source inspector (TASK.md 5.4, ADR-0144): the blend mode and the
//! filter chain of one scene item.
//!
//! It shows the item's opacity (ADR-0458), its blend mode as four choices,
//! then its filters in
//! the order they apply: each with a switch, buttons that move it up or
//! down and take it out, and its parameters as sliders over the ranges
//! the scene model accepts; a chroma key adds colour swatches, an image
//! mask its image, channel and invert switch, and one a plugin makes what
//! its plugin is doing ([`plugin_filters`], ADR-0451). Buttons add a color
//! correction, a chroma key, an image mask or the filter of an installed
//! plugin at the end of the chain.
//!
//! Every edit goes through the [`SceneService`] of [`UiServices`], so it
//! lands in the scene's undo history: one step per press, and one per
//! slider drag or held key, whose values share one gesture. The
//! inspector redraws from the service whenever the scene changes,
//! whoever changed it, and closes when its item is gone or the scene
//! collection is switched (identifiers are per collection, ADR-0129, so
//! the new one may hold another item of the same number). Every control
//! is a Tab stop; the arrow, Page, Home and End keys move a slider,
//! Escape closes the inspector, and the undo keys step the scene's
//! history from anywhere in it.
//!
//! [`SceneService`]: openrecord_application::services::scene::SceneService

mod animation;
mod draw;
mod model;
mod plugin_effects;
#[cfg(test)]
mod plugin_effects_tests;
mod plugin_filters;
#[cfg(test)]
mod plugin_filters_tests;
mod source_settings;
#[cfg(test)]
mod source_settings_tests;
mod status;
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    actions, div, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Focusable, IntoElement, KeyBinding, Keystroke, ParentElement as _, Pixels, ScrollHandle,
    Styled as _, Task, Window,
};
use openrecord_application::services::scene::{renamed_ids, GestureId, SceneService};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{
    BlendMode, ChromaKey, ImageMask, MaskChannel, SceneCollection, SceneError, SourceFilter,
};
use openrecord_domain::studio::StudioCanvas;

use self::animation::AnimationEditor;
use self::model::{FilterKind, Knob, Shown};
use super::hotkeys::{follow_part_shortcuts, is_part_shortcut, INSPECT};
use super::scenes::keys::{REDO_KEYS, UNDO_KEYS};
use super::scenes::words::refusal_key;
use super::scenes::ScenesRail;
use super::selection::ItemOn;
use crate::locale::{say, Key, Reason, Sentence};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::tokens::px;

/// The keys that open the inspector on the item selected in the scenes
/// rail: Cmd+I (Get Info) on macOS.
#[cfg(target_os = "macos")]
pub(super) const INSPECT_KEYS: &[&str] = &["cmd-i"];
/// The keys that open the inspector on the item selected in the scenes
/// rail: Alt+Enter (Properties).
#[cfg(not(target_os = "macos"))]
pub(super) const INSPECT_KEYS: &[&str] = &["alt-enter"];

actions!(
    source_inspector,
    [
        /// Open the source inspector on the selected item.
        InspectItem,
        /// Close the source inspector.
        CloseInspector,
        /// Undo the last scene edit.
        UndoSceneEdit,
        /// Redo the last undone scene edit.
        RedoSceneEdit,
    ]
);

/// Key context set by the inspector's panel. Bindings are dispatched
/// before key-down listeners, and a deeper context sorts first, so
/// Escape closes the inspector before Production's `CloseDrawer` sees it.
pub(super) const KEY_CONTEXT: &str = "SourceInspector";

/// Bind Escape and the scene's undo and redo keys, as the user has them,
/// in the inspector.
fn bind_keys(cx: &mut App) {
    let mut bindings = vec![KeyBinding::new("escape", CloseInspector, Some(KEY_CONTEXT))];
    bindings.extend(
        UNDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, UndoSceneEdit, Some(KEY_CONTEXT))),
    );
    bindings.extend(
        REDO_KEYS
            .iter()
            .map(|keys| KeyBinding::new(keys, RedoSceneEdit, Some(KEY_CONTEXT))),
    );
    cx.bind_keys(bindings);
    follow_part_shortcuts(cx);
}

/// How far the inspector floats from the window's top edge.
const OVERLAY_TOP: f32 = 72.0;
/// How far it floats from the window's right edge.
const OVERLAY_RIGHT: f32 = 24.0;

/// Whether `keystroke` opens the inspector.
pub(super) fn is_inspect_key(keystroke: &Keystroke, cx: &App) -> bool {
    is_part_shortcut(INSPECT, keystroke, cx)
}

/// The inspector floating over the tab near the window's top right
/// corner, when it is open. It is an absolutely placed child of the
/// tab, not a deferred one, so that its controls stay inside the tab's
/// focus and keys.
pub(super) fn overlay(inspector: &Entity<SourceInspector>, cx: &App) -> Option<impl IntoElement> {
    inspector.read(cx).target()?;
    Some(
        div()
            .absolute()
            .top(px(OVERLAY_TOP))
            .right(px(OVERLAY_RIGHT))
            .child(inspector.clone()),
    )
}

/// Open `inspector` on the one item selected in `rail`, on either canvas.
/// Returns whether it opened: not when nothing is selected or
/// several items are.
pub(super) fn inspect_selection(
    inspector: &Entity<SourceInspector>,
    rail: &Entity<ScenesRail>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let rail = rail.read(cx);
    let canvas = rail.selected_canvas();
    let &[item] = rail.selected_on(canvas) else {
        return false;
    };
    let Some(scene) = rail.scene_id_on(canvas) else {
        return false;
    };
    let item = ItemOn::new(canvas, item);
    inspector.update(cx, |inspector, cx| inspector.open(scene, item, window, cx));
    true
}

/// One slider: the filter it belongs to, by index, or `None` for the item
/// itself, and its knob.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Control {
    slot: Option<usize>,
    knob: Knob,
}

/// A Tab stop of the inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Stop {
    Close,
    Blend(BlendMode),
    Add(FilterKind),
    /// Add the filter of an installed plugin, by its place in the list.
    AddPlugin(usize),
    Switch(usize),
    Up(usize),
    Down(usize),
    Remove(usize),
    Knob(Control),
    Swatch(usize, usize),
    Channel(usize, MaskChannel),
    Invert(usize),
    Choose(usize),
    Clear(usize),
    /// Reconnect a lost source (ADR-0197).
    Reconnect,
    /// Draw an effect that was too slow again.
    EffectAgain(usize),
    /// The presets of an effect.
    EffectPreset(usize),
    /// Part of the settings of an effect, by its place.
    EffectSetting(usize, usize),
    /// An action of an effect, by its place.
    EffectAction(usize, usize),
    /// Put the settings of an effect back.
    EffectReset(usize),
    /// One part of the settings of a plugin source, by its place.
    Setting(usize),
    /// A control of the animation, by its place (ADR-0463).
    Animation(usize),
}

impl Stop {
    /// The filter the stop belongs to, if any.
    const fn slot(self) -> Option<usize> {
        match self {
            Self::Close
            | Self::Blend(_)
            | Self::Add(_)
            | Self::AddPlugin(_)
            | Self::Reconnect
            | Self::Setting(_)
            | Self::Animation(_) => None,
            Self::Switch(slot)
            | Self::Up(slot)
            | Self::Down(slot)
            | Self::Remove(slot)
            | Self::Swatch(slot, _)
            | Self::Channel(slot, _)
            | Self::Invert(slot)
            | Self::Choose(slot)
            | Self::Clear(slot)
            | Self::EffectAgain(slot)
            | Self::EffectPreset(slot)
            | Self::EffectSetting(slot, _)
            | Self::EffectAction(slot, _)
            | Self::EffectReset(slot) => Some(slot),
            Self::Knob(control) => control.slot,
        }
    }
}

/// Where a slider was laid out in the last frame, for a press to find
/// the value under the pointer.
type Track = Rc<Cell<Option<Bounds<Pixels>>>>;

/// What the inspector tells the view that hosts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorEvent {
    /// The inspector closed: by its Close button, by Escape, or because
    /// its item is gone.
    Closed,
}

/// The source inspector.
pub struct SourceInspector {
    service: Arc<SceneService>,
    /// The item inspected.
    target: Option<(SceneId, SceneItemId)>,
    /// The scene service's [`SceneService::opened`] when the item was
    /// opened.
    opened: u64,
    /// The canvas the item is inspected on.
    canvas: StudioCanvas,
    /// The scenes, as last read.
    read: Arc<SceneCollection>,
    /// What is shown of it.
    shown: Option<Shown>,
    /// The panel, which takes the keys no control takes.
    focus: FocusHandle,
    stops: HashMap<Stop, FocusHandle>,
    /// Whether the keyboard moved the focus last, for the focus ring.
    keyboard: bool,
    /// The slider drag or held key in progress, and its gesture.
    gesture: Option<(Control, GestureId)>,
    tracks: HashMap<Control, Track>,
    /// Why the last edit was refused.
    notice: Option<Sentence>,
    /// A stop to focus once it is drawn.
    pending_focus: Option<Stop>,
    /// The stops drawn in the last frame, in the order Tab visits them.
    order: Vec<Stop>,
    /// The panel's scrolling, so that the control the keyboard reaches
    /// is brought into view.
    scroll: ScrollHandle,
    /// Where the first filter's card is among the panel's children.
    first_card: usize,
    /// Where the animation is among them.
    animation_row: usize,
    /// The stop that had the focus when the panel was last drawn.
    focused: Option<Stop>,
    /// The stop the focus moves to once this frame is drawn.
    moving_focus: Option<Stop>,
    /// What the inspected source is doing, as last read (ADR-0197).
    status: Option<status::Inspected>,
    /// The animation of the item (ADR-0463).
    animation: Entity<AnimationEditor>,
    /// The installed plugins that filter pictures, once read.
    plugins: Option<Vec<plugin_filters::FilterPlugin>>,
    /// Reads them while the inspector is open.
    reading: Task<()>,
    /// The effects of the item (ADR-0467).
    effects: plugin_effects::EffectCards,
    _effects: Task<()>,
    /// What the plugin of the source lets the user set.
    settings: source_settings::SourceSettings,
    _watch: Task<()>,
    /// Reads the status again about once a second.
    _status: Task<()>,
}

impl fmt::Debug for SourceInspector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Names and mask paths are the user's content: ids and counts only.
        f.debug_struct("SourceInspector")
            .field("target", &self.target)
            .field(
                "filters",
                &self.shown.as_ref().map(|shown| shown.filters.len()),
            )
            .finish_non_exhaustive()
    }
}

impl EventEmitter<InspectorEvent> for SourceInspector {}

impl Focusable for SourceInspector {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SourceInspector {
    /// A closed inspector over the scene collection in [`UiServices`].
    pub fn new(cx: &mut Context<'_, Self>) -> Self {
        bind_keys(cx);
        let service = Arc::clone(&cx.global::<UiServices>().scenes.service);
        let mut subscription = service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while subscription.changed().await.is_some() {
                if this.update(cx, Self::sync).is_err() {
                    break;
                }
            }
        });
        let animation = cx.new(AnimationEditor::new);
        Self {
            animation,
            target: None,
            canvas: StudioCanvas::Pc,
            read: service.snapshot(),
            opened: service.opened(),
            service,
            shown: None,
            focus: cx.focus_handle(),
            stops: HashMap::new(),
            keyboard: false,
            gesture: None,
            tracks: HashMap::new(),
            notice: None,
            pending_focus: None,
            order: Vec::new(),
            scroll: ScrollHandle::new(),
            first_card: 0,
            animation_row: 0,
            focused: None,
            moving_focus: None,
            status: None,
            plugins: None,
            reading: Task::ready(()),
            effects: plugin_effects::EffectCards::default(),
            _effects: Self::watch_effects(cx),
            settings: source_settings::SourceSettings::new(cx),
            _watch: watch,
            _status: crate::views::production::scenes::source_status::poll(
                cx,
                Self::refresh_status,
            ),
        }
    }

    /// The item inspected, if the inspector is open.
    #[must_use]
    pub fn target(&self) -> Option<(SceneId, SceneItemId)> {
        self.target
    }

    /// Inspect `item` of `scene`, and move the focus to its blend mode.
    pub fn open(
        &mut self,
        scene: SceneId,
        item: ItemOn,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_gesture();
        self.target = Some((scene, item.id));
        self.canvas = item.canvas;
        self.read = self.service.snapshot();
        self.opened = self.service.opened();
        self.notice = None;
        self.sync(cx);
        self.reading = self.watch_plugins(cx);
        self.watch_settings(cx);
        self.refresh_status(cx);
        let Some(shown) = &self.shown else {
            return;
        };
        let first = if shown.source {
            Stop::Blend(shown.blend)
        } else {
            Stop::Close
        };
        self.pending_focus = Some(first);
        window.refresh();
        cx.notify();
    }

    /// Close the inspector.
    pub fn close(&mut self, cx: &mut Context<'_, Self>) {
        self.end_gesture();
        if self.target.take().is_some() {
            self.shown = None;
            self.stops.clear();
            self.tracks.clear();
            self.effects = plugin_effects::EffectCards::default();
            self.notice = None;
            self.status = None;
            drop(std::mem::replace(&mut self.reading, Task::ready(())));
            self.leave_settings(cx);
            cx.emit(InspectorEvent::Closed);
            cx.notify();
        }
    }

    /// Show the item as the service holds it; close when it is gone or
    /// its collection was switched away.
    fn sync(&mut self, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        if self.service.opened() != self.opened {
            self.close(cx);
            return;
        }
        let snapshot = self.service.snapshot();
        let before = std::mem::replace(&mut self.read, Arc::clone(&snapshot));
        let item = self.followed(scene, item, &before);
        let Some(found) = snapshot.item(scene, item) else {
            self.close(cx);
            return;
        };
        let canvas = self.canvas;
        self.animation
            .update(cx, |editor, cx| editor.show(scene, canvas, found, cx));
        let mut shown = model::shown(&snapshot, found, self.plugins.as_deref());
        self.show_effects(&mut shown, cx);
        let count = shown.filters.len();
        self.stops
            .retain(|stop, _| stop.slot().is_none_or(|slot| slot < count));
        self.tracks
            .retain(|control, _| control.slot.is_none_or(|slot| slot < count));
        if self.shown.as_ref() != Some(&shown) {
            self.shown = Some(shown);
            cx.notify();
        }
        self.show_settings(cx);
    }

    /// `item`, or what stands for it when it is inspected on the Mobile
    /// canvas and that canvas got a list of its own since `before`, or lost
    /// it by an undo (ADR-0419).
    fn followed(
        &mut self,
        scene: SceneId,
        item: SceneItemId,
        before: &SceneCollection,
    ) -> SceneItemId {
        if self.canvas == StudioCanvas::Pc {
            return item;
        }
        let (Some(before), Some(after)) = (before.scene(scene), self.read.scene(scene)) else {
            return item;
        };
        let Some(copy) = renamed_ids(before, after).get(&item).copied() else {
            return item;
        };
        self.target = Some((scene, copy));
        copy
    }

    /// The focus handle of `stop`, made the first time it is drawn.
    fn stop(&mut self, stop: Stop, cx: &mut Context<'_, Self>) -> FocusHandle {
        self.stops
            .entry(stop)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Scroll the panel so that the card or the animation holding `stop` shows, or to the
    /// top for a stop outside the cards.
    fn reveal(&self, stop: Stop) {
        if matches!(stop, Stop::Setting(_) | Stop::EffectSetting(..)) {
            // Its section does it, which knows where it is.
            return;
        }
        let row = match stop {
            Stop::Animation(_) => self.animation_row,
            stop => stop.slot().map_or(0, |slot| self.first_card + slot),
        };
        self.scroll.scroll_to_item(row);
    }

    /// Where the slider of `control` is laid out.
    fn track(&mut self, control: Control) -> Track {
        Rc::clone(self.tracks.entry(control).or_default())
    }

    /// Report how `result` went, a refused edit saying why, and show the
    /// item as it is now, so a key pressed again before the service's
    /// notice arrives starts from the new value.
    fn report(&mut self, result: Result<(), SceneError>, cx: &mut Context<'_, Self>) {
        self.notice = result.err().map(|error| {
            let refused = refusal_key(&error);
            Sentence::new(Key::InspectNotApplied).with_clause("error", Reason::new(error, refused))
        });
        self.sync(cx);
        cx.notify();
    }

    fn end_gesture(&mut self) {
        if let Some((_, gesture)) = self.gesture.take() {
            self.service.end_gesture(gesture);
        }
        self.end_effect_gesture();
    }

    // ----------------------------------------------------------------
    // Edits
    // ----------------------------------------------------------------

    fn set_blend(&mut self, blend: BlendMode, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let result = self.service.set_item_blend(scene, item, blend);
        self.report(result, cx);
    }

    fn add_filter(&mut self, kind: FilterKind, cx: &mut Context<'_, Self>) {
        self.add(kind.new_filter(), cx);
    }

    /// Add `filter` at the end of the chain; the focus goes to its switch.
    fn add(&mut self, filter: SourceFilter, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        match self.service.add_item_filter(scene, item, filter) {
            Ok(index) => {
                self.pending_focus = Some(Stop::Switch(index));
                self.report(Ok(()), cx);
            }
            Err(error) => self.report(Err(error), cx),
        }
    }

    fn switch_filter(&mut self, slot: usize, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let enabled = self
            .shown
            .as_ref()
            .and_then(|shown| shown.filters.get(slot))
            .is_some_and(|row| row.enabled);
        let result = self
            .service
            .set_item_filter_enabled(scene, item, slot, !enabled);
        self.report(result, cx);
    }

    /// Move the filter at `slot` one place towards the front (`up`) or
    /// the back; the focus follows it.
    fn move_filter(&mut self, slot: usize, up: bool, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let to = if up {
            slot.checked_sub(1)
        } else {
            slot.checked_add(1)
        };
        let Some(to) = to else {
            return;
        };
        let result = self.service.move_item_filter(scene, item, slot, to);
        if result.is_ok() {
            let count = self.shown.as_ref().map_or(0, |shown| shown.filters.len());
            // At an end, the button that still moves it takes the focus.
            self.pending_focus = Some(match (up, to) {
                (true, 0) => Stop::Down(0),
                (true, _) => Stop::Up(to),
                (false, last) if last + 1 >= count => Stop::Up(last),
                (false, _) => Stop::Down(to),
            });
        }
        self.report(result, cx);
    }

    fn remove_filter(&mut self, slot: usize, cx: &mut Context<'_, Self>) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let result = self.service.remove_item_filter(scene, item, slot);
        if result.is_ok() {
            let left = self
                .shown
                .as_ref()
                .map_or(0, |shown| shown.filters.len())
                .saturating_sub(1);
            // The next filter's Remove, or the last one's, or the first
            // Add button when none is left.
            self.pending_focus = Some(if left == 0 {
                Stop::Add(FilterKind::ColorCorrection)
            } else {
                Stop::Remove(slot.min(left - 1))
            });
        }
        self.report(result, cx);
    }

    /// Replace the filter at `slot` with what `change` makes of it, in
    /// `gesture` if any.
    fn edit_filter(
        &mut self,
        slot: usize,
        gesture: Option<GestureId>,
        change: impl FnOnce(&SourceFilter) -> Option<SourceFilter>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let Some(current) = self.shown.as_ref().and_then(|shown| shown.chain.get(slot)) else {
            return;
        };
        let Some(filter) = change(current) else {
            return;
        };
        let result = self
            .service
            .set_item_filter(scene, item, slot, filter, gesture);
        self.report(result, cx);
    }

    /// The gesture of `control`, begun if another control or none had
    /// one.
    fn gesture_of(&mut self, control: Control) -> GestureId {
        match self.gesture {
            Some((current, gesture)) if current == control => gesture,
            _ => {
                self.end_gesture();
                let gesture = self.service.begin_gesture();
                self.gesture = Some((control, gesture));
                gesture
            }
        }
    }

    /// Set the slider of `control` to the value at `position`, as part of
    /// a drag. `start` begins a new drag.
    fn drag_to(
        &mut self,
        control: Control,
        position: f32,
        start: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if start {
            self.end_gesture();
        }
        let gesture = self.gesture_of(control);
        let value = control.knob.value_at(position);
        self.set_knob(control, value, Some(gesture), cx);
    }

    /// Give `control` the value `value`, in `gesture` if any.
    fn set_knob(
        &mut self,
        control: Control,
        value: f32,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        match control.slot {
            Some(slot) => {
                self.edit_filter(slot, gesture, |filter| control.knob.set(filter, value), cx);
            }
            None => self.set_opacity(value, gesture, cx),
        }
    }

    /// Set the opacity of the item on the canvas it is inspected on. A
    /// Mobile canvas that followed gets its list by it: the inspector goes
    /// on with the item it has there.
    fn set_opacity(
        &mut self,
        opacity: f32,
        gesture: Option<GestureId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((scene, item)) = self.target else {
            return;
        };
        let result = self
            .service
            .set_item_opacity_on(scene, self.canvas, item, opacity, gesture)
            .map(|item| self.target = Some((scene, item)));
        self.report(result, cx);
    }

    /// The drag or the held key is over.
    fn release(&mut self, cx: &mut Context<'_, Self>) {
        if self.gesture.is_some() {
            self.end_gesture();
            cx.notify();
        }
    }

    /// Move the slider of `control` for `key`. Returns whether the key
    /// was taken. A held key continues the press's gesture.
    fn knob_key(
        &mut self,
        control: Control,
        key: &str,
        held: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(value) = self.shown.as_ref().and_then(|shown| match control.slot {
            Some(slot) => control.knob.get(shown.chain.get(slot)?),
            None => Some(shown.opacity.value),
        }) else {
            return false;
        };
        let Some(next) = control.knob.value_for_key(value, key) else {
            return false;
        };
        if !held {
            self.end_gesture();
        }
        let gesture = self.gesture_of(control);
        self.set_knob(control, next, Some(gesture), cx);
        true
    }

    /// Put the slider of `control` back to the value of a new filter, or of a
    /// new item.
    fn reset_knob(&mut self, control: Control, cx: &mut Context<'_, Self>) {
        self.end_gesture();
        let value = control.knob.default_value();
        self.set_knob(control, value, None, cx);
    }

    fn set_key_colour(&mut self, slot: usize, key: [u8; 3], cx: &mut Context<'_, Self>) {
        self.edit_filter(
            slot,
            None,
            |filter| match filter {
                SourceFilter::ChromaKey(current) => {
                    Some(SourceFilter::ChromaKey(ChromaKey { key, ..*current }))
                }
                _ => None,
            },
            cx,
        );
    }

    fn change_mask(
        &mut self,
        slot: usize,
        change: impl FnOnce(&mut ImageMask),
        cx: &mut Context<'_, Self>,
    ) {
        self.edit_filter(
            slot,
            None,
            |filter| match filter {
                SourceFilter::ImageMask(current) => {
                    let mut mask = current.clone();
                    change(&mut mask);
                    Some(SourceFilter::ImageMask(mask))
                }
                _ => None,
            },
            cx,
        );
    }

    /// Ask for a mask image for the filter at `slot`.
    fn choose_mask(slot: usize, cx: &mut Context<'_, Self>) {
        let picked = pick_path(OpenRequest::file(say(Key::SlideshowChoosePrompt)), cx);
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |inspector, cx| {
                        inspector.notice = Some(Key::SlideshowNoDialog.into());
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |inspector, cx| {
                let Some(file) = path.to_str() else {
                    inspector.notice = Some(Key::SlideshowBadPath.into());
                    cx.notify();
                    return;
                };
                inspector.set_mask_file(slot, Some(file.to_owned()), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Give the mask at `slot` the image `file`, or none.
    fn set_mask_file(&mut self, slot: usize, file: Option<String>, cx: &mut Context<'_, Self>) {
        self.change_mask(slot, |mask| mask.file = file, cx);
    }

    /// Step the scene's history back (`undo`) or forward.
    fn step_history(&mut self, undo: bool, cx: &mut Context<'_, Self>) {
        self.end_gesture();
        let result = if undo {
            self.service.undo()
        } else {
            self.service.redo()
        };
        self.report(result.map(|_| ()), cx);
    }
}
