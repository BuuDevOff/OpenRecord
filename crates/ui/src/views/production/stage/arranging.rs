//! The items arranged by hand on a canvas of the stage (ADR-0029,
//! ADR-0119, ADR-0168, ADR-0419): presses, drags, right clicks and keys.
//!
//! Both canvases go through here, each on its own stage of 1920 × 1080 or
//! 1080 × 1920 pixels. The pointer acts on the canvas it is over, the
//! keyboard on the one the selection is on. A drag stays on the canvas it
//! began on, wherever the pointer goes.
//!
//! The first edit of a Mobile canvas that follows the PC one gives its
//! items other identifiers. The gesture that made it goes on with those
//! (`Copies`), and the rail, which owns the selection, reads the scenes
//! right after every edit.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use gpui::{App, Context, CursorStyle, Modifiers, Pixels, Point, Window};
use openrecord_application::services::scene::{copied_ids, GestureId};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{find, PointF, SceneCollection, SceneError, Transform};
use openrecord_domain::studio::StudioCanvas;

use super::super::arrange::{self, Action, Drag, Guide, Herd, Layout, Press};
use super::super::measures::Measures;
use super::super::scenes::{ItemShortcut, ScenesRail};
use super::super::selection::ItemOn;
use super::keys::{Cancel, OpenMenu, Redo, Undo};
use super::latency::DragLatency;
use super::overlay::{self, Reach};
use super::PreviewStage;

/// The items of a scene as a gesture on it began, and what they are called
/// since the Mobile canvas got a list of its own: made by the gesture, or by
/// another edit, such as a number typed in the transform editor.
#[derive(Debug)]
struct Copies {
    before: Arc<SceneCollection>,
    given: HashMap<SceneItemId, SceneItemId>,
}

impl Copies {
    fn since(before: Arc<SceneCollection>) -> Self {
        Self {
            before,
            given: HashMap::new(),
        }
    }

    /// What `item`, as the gesture began with it, is called now.
    fn id(&self, item: SceneItemId) -> SceneItemId {
        self.given.get(&item).copied().unwrap_or(item)
    }

    /// `scene` is now as `after` has it.
    fn follow(&mut self, on: StudioCanvas, scene: SceneId, after: &SceneCollection) {
        if on == StudioCanvas::Pc || !self.given.is_empty() {
            return;
        }
        if let (Some(before), Some(after)) = (self.before.scene(scene), after.scene(scene)) {
            self.given = copied_ids(before, after);
        }
    }
}

/// A drag on a canvas: one gesture of the undo history.
pub(super) struct Dragging {
    /// The canvas it is on.
    pub(super) on: StudioCanvas,
    scene: SceneId,
    /// The item pressed, as it was called then.
    item: SceneItemId,
    copies: Copies,
    /// The scene service's `opened` when the drag began: after a
    /// collection switch its identifiers may name items of the new
    /// collection (ADR-0129), so the drag ends without another edit.
    opened: u64,
    drag: Drag,
    /// When several selected items move together, their drag.
    herd: Option<Herd>,
    gesture: GestureId,
    /// Whether an edit was made with the gesture, which Escape undoes.
    applied: bool,
    /// Where the pointer went last, and whether Shift was held, not yet
    /// applied: edits are made at most once a frame.
    pending: Option<(PointF, bool)>,
    /// Whether an edit was made since the last frame began: moves wait
    /// for the next frame.
    waiting: bool,
    /// How near a line must come to snap, in canvas pixels.
    snap: f64,
    pub(super) guides: Vec<Guide>,
    pub(super) cursor: CursorStyle,
}

impl PreviewStage {
    /// The scene arranged on `on`: the one it shows, prepared in studio
    /// mode. `None` for a Mobile canvas that is off in Settings.
    pub(super) fn scene_on(&self, on: StudioCanvas, cx: &App) -> Option<SceneId> {
        let rail = self.rail.read(cx);
        rail.lists(on).then(|| rail.scene_id_on(on)).flatten()
    }

    /// What `on` shows, laid out from the scenes as they are now.
    pub(super) fn layout_on(&self, on: StudioCanvas, cx: &App) -> Layout {
        let Some(scene) = self.scene_on(on, cx) else {
            return Layout::default();
        };
        let pc = Arc::clone(&self.sizes);
        let sizes = match (on, &self.mobile) {
            (StudioCanvas::Mobile, Some(mobile)) => Measures::new(mobile.read(cx).sizes(), pc),
            _ => Measures::new(Arc::default(), pc),
        };
        let snapshot = Self::service(cx).snapshot();
        arrange::layout(&snapshot, scene, on.stage(), &|source| sizes.get(source))
    }

    /// The canvas the keys act on: the one the selection is on.
    pub(super) fn keyboard_canvas(&self, cx: &App) -> StudioCanvas {
        let rail = self.rail.read(cx);
        Some(rail.selected_canvas())
            .filter(|canvas| rail.lists(*canvas))
            .unwrap_or(StudioCanvas::Pc)
    }

    /// Give the items of `changes`, which `on` shows in `scene`, their
    /// transforms, in `gesture`, and have the rail go on with what they
    /// are called now, which is returned.
    pub(super) fn transform_items(
        &self,
        on: StudioCanvas,
        scene: SceneId,
        changes: &[(SceneItemId, Transform)],
        gesture: GestureId,
        cx: &mut Context<'_, Self>,
    ) -> Result<Vec<SceneItemId>, SceneError> {
        let service = Self::service(cx);
        let result = service.set_item_transforms_on(scene, on, changes, Some(gesture));
        self.rail.update(cx, ScenesRail::sync);
        result
    }

    /// The scenes, or the canvas of one, changed: a gesture whose item is
    /// gone, whose scene its canvas no longer shows, or whose collection
    /// was switched away, ends.
    pub(super) fn end_gone(&mut self, cx: &mut Context<'_, Self>) {
        let service = Self::service(cx);
        let opened = service.opened();
        if let Some(drag) = self.drag.as_mut() {
            let (on, scene) = (drag.on, drag.scene);
            drag.copies.follow(on, scene, &service.snapshot());
        }
        let gone = |on: StudioCanvas, scene: SceneId, items: &[SceneItemId], began: u64| {
            if began != opened || self.scene_on(on, cx) != Some(scene) {
                return true;
            }
            let snapshot = service.snapshot();
            let shown = snapshot
                .scene(scene)
                .map_or_default(|scene| scene.items_on(on));
            items.iter().any(|item| find(shown, *item).is_none())
        };
        let drag = self.drag.as_ref().is_some_and(|drag| {
            let item = drag.copies.id(drag.item);
            gone(drag.on, drag.scene, &[item], drag.opened)
        });
        let nudge = self
            .nudge
            .as_ref()
            .is_some_and(|nudge| gone(nudge.on, nudge.scene, &nudge.items, nudge.opened));
        if drag {
            self.release(cx);
        }
        if nudge {
            self.end_nudge(cx);
        }
    }

    /// Whether a drag is in progress.
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether a drag is in progress on `on`: the pointer's moves are read
    /// in the pixels of that canvas alone.
    pub(super) fn dragging_on(&self, on: StudioCanvas) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.on == on)
    }

    /// Something new begins: what the pointer or a key was doing ends, and
    /// the rail reads the scenes as they are now.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.focus(&self.focus, cx);
        self.release(cx);
        self.end_nudge(cx);
        self.rail.update(cx, ScenesRail::sync);
    }

    /// A press on the canvas `on` at `at`. `reach` says how near a handle
    /// or the rotation knob must be, how near a line, and where the knob
    /// sits, in canvas pixels; the knob of a selected item comes first.
    pub(super) fn press(
        &mut self,
        on: StudioCanvas,
        at: PointF,
        modifiers: Modifiers,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Reach {
            handle: reach,
            inset,
            snap,
            knob,
        } = reach;
        self.begin(window, cx);
        let Some(scene) = self.scene_on(on, cx) else {
            return;
        };
        let layout = self.layout_on(on, cx);
        let selected = self.rail.read(cx).selected_on(on).to_vec();
        let toggle = modifiers.secondary(cx);
        self.log_latency();
        let turned = (!toggle)
            .then(|| arrange::knob_under(&layout, &selected, at, reach, knob, on.stage()))
            .flatten()
            .map(|item| Press::Select {
                item,
                drag: Some(Action::Rotate),
            });
        let shown = || {
            let near = (reach, inset);
            arrange::press_shown(&layout, &selected, at, near, on.stage(), modifiers.alt)
        };
        let grip = (!toggle && turned.is_none()).then(shown).flatten();
        let press = turned.or(grip).unwrap_or_else(|| {
            arrange::press(&layout, &selected, at, reach, toggle, modifiers.alt)
        });
        match press {
            Press::Select { item, drag } => {
                self.rail.update(cx, |rail, cx| {
                    rail.select_from_canvas(ItemOn::new(on, item), cx);
                });
                if let (Some(action), Some(start)) = (drag, layout.item(item)) {
                    let service = Self::service(cx);
                    self.latency = Some(DragLatency::default());
                    let drag = Drag::new(start.clone(), action, at, on.stage(), &layout);
                    let herd = self.herd(on, &layout, action, at, cx);
                    self.timed = on;
                    self.drag = Some(Dragging {
                        on,
                        scene,
                        item,
                        copies: Copies::since(service.snapshot()),
                        opened: service.opened(),
                        drag: if self.rail.read(cx).safe_areas() {
                            drag.with_safe_areas(on.stage())
                        } else {
                            drag
                        },
                        herd,
                        gesture: service.begin_gesture(),
                        applied: false,
                        pending: None,
                        waiting: false,
                        snap,
                        guides: Vec::new(),
                        cursor: overlay::drag_cursor(start, action),
                    });
                }
            }
            Press::Toggle(item) => self.rail.update(cx, |rail, cx| {
                rail.toggle_from_canvas(ItemOn::new(on, item), cx);
            }),
            Press::Clear => self
                .rail
                .update(cx, |rail, cx| rail.clear_from_canvas(on, cx)),
            Press::Nothing => {}
        }
        self.request_redraw(cx);
    }

    /// A right click on the canvas `on` at `at`, `position` in the window:
    /// the rail opens the menu of the item under it, or of the canvas.
    pub(super) fn context_menu(
        &mut self,
        on: StudioCanvas,
        at: PointF,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin(window, cx);
        let item = self
            .layout_on(on, cx)
            .hit(at)
            .and_then(|path| arrange::pick(path, self.rail.read(cx).selected_on(on)));
        self.show_menu(on, item, position, cx);
    }

    /// The menu keys: the menu of the one selected item, at its centre,
    /// or of the canvas, at its top-left corner.
    pub(super) fn open_menu(
        &mut self,
        _: &OpenMenu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let on = self.keyboard_canvas(cx);
        let Some(view) = self.surface(on).screen.get() else {
            return;
        };
        self.begin(window, cx);
        let layout = self.layout_on(on, cx);
        let item = match self.rail.read(cx).selected_on(on) {
            &[item] => layout.item(item),
            _ => None,
        };
        let at = item.map_or_else(|| PointF::new(0.0, 0.0), |placed| placed.point((0.5, 0.5)));
        self.show_menu(on, item.map(|placed| placed.id), view.screen(at), cx);
    }

    fn show_menu(
        &self,
        on: StudioCanvas,
        item: Option<SceneItemId>,
        position: Point<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        let focus = self.focus.clone();
        self.rail.update(cx, |rail, cx| {
            rail.context_menu_from_canvas(on, item, position, focus, cx);
        });
    }

    /// The pointer moved to `at` during a drag, in the pixels of its
    /// canvas. The first move after a frame is applied at once; the moves
    /// after it wait for the next frame, so that edits are made at most
    /// once a frame.
    pub(super) fn drag_to(
        &mut self,
        at: PointF,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if let Some(latency) = self.latency.as_mut() {
            latency.moved(Instant::now());
        }
        drag.pending = Some((at, shift));
        if drag.waiting {
            return;
        }
        drag.waiting = true;
        self.apply_drag(cx);
        Self::after_frame(window, cx);
    }

    /// At the next frame, make the edit of the move that waited for it and
    /// wait again; with none, let the next move be applied at once.
    fn after_frame(window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.on_next_frame(window, |stage, window, cx| {
            let Some(drag) = stage.drag.as_mut() else {
                return;
            };
            if drag.pending.is_none() {
                drag.waiting = false;
                return;
            }
            stage.apply_drag(cx);
            Self::after_frame(window, cx);
        });
    }

    /// Make the edit of the drag's last pointer position, if it changes
    /// what is dragged.
    fn apply_drag(&mut self, cx: &mut Context<'_, Self>) {
        let service = Self::service(cx);
        let Some((on, began)) = self
            .drag
            .as_ref()
            .map(|drag| (drag.on, (drag.opened, Some(drag.scene))))
        else {
            return;
        };
        let now = (service.opened(), self.scene_on(on, cx));
        let layout = self.layout_on(on, cx);
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if began != now {
            // Switched away: the last move is not made.
            drag.pending = None;
            self.release(cx);
            return;
        }
        let Some((at, shift)) = drag.pending.take() else {
            return;
        };
        let moved = match &drag.herd {
            Some(herd) => Some(herd.to(at, drag.snap)),
            None => drag
                .drag
                .to(at, shift, drag.snap)
                .map(|(transform, guides)| (vec![(drag.item, transform)], guides)),
        };
        let Some((mut changes, guides)) = moved else {
            return;
        };
        drag.guides = guides;
        drag.copies.follow(on, drag.scene, &service.snapshot());
        for (item, _) in &mut changes {
            *item = drag.copies.id(*item);
        }
        // As the canvas shows them: on a Mobile canvas that follows, a chat
        // widget can have another place than its item says.
        let differs = changes.iter().any(|(item, transform)| {
            layout.item(*item).map(|placed| placed.transform) != Some(*transform)
        });
        if differs {
            let (scene, gesture) = (drag.scene, drag.gesture);
            let result = self.transform_items(on, scene, &changes, gesture, cx);
            match (result, self.drag.as_mut()) {
                (Ok(_), Some(drag)) => drag.applied = true,
                // Locked or gone meanwhile: the drag is over.
                _ => self.release(cx),
            }
        }
        if let Some(latency) = self.latency.as_mut() {
            latency.applied(service.revision());
        }
        self.request_redraw(cx);
    }

    /// The button was released: the last move is applied and the gesture
    /// ends.
    pub(super) fn release(&mut self, cx: &mut Context<'_, Self>) {
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.pending.is_some())
        {
            self.apply_drag(cx);
        }
        if let Some(drag) = self.drag.take() {
            Self::service(cx).end_gesture(drag.gesture);
            if let Some(latency) = self.latency.as_mut() {
                latency.end(Instant::now());
            }
            self.request_redraw(cx);
        }
    }

    /// Escape: stop the drag and undo what it did; with no drag, let
    /// Production have the key.
    pub(super) fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(drag) = self.drag.take() else {
            cx.propagate();
            return;
        };
        let service = Self::service(cx);
        service.end_gesture(drag.gesture);
        if drag.applied {
            let _ = service.undo();
            // A list the drag made is gone, and its identifiers with it.
            self.rail.update(cx, ScenesRail::sync);
        }
        if let Some(latency) = self.latency.as_mut() {
            latency.end(Instant::now());
        }
        self.request_redraw(cx);
    }

    pub(super) fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.release(cx);
        self.end_nudge(cx);
        let _ = Self::service(cx).undo();
        self.rail.update(cx, ScenesRail::sync);
    }

    pub(super) fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.release(cx);
        self.end_nudge(cx);
        let _ = Self::service(cx).redo();
        self.rail.update(cx, ScenesRail::sync);
    }

    /// An item key: run it on the one selected item, not during a drag.
    pub(super) fn item_shortcut(&mut self, shortcut: ItemShortcut, cx: &mut Context<'_, Self>) {
        if self.dragging() {
            return;
        }
        self.end_nudge(cx);
        let on = self.keyboard_canvas(cx);
        let &[item] = self.rail.read(cx).selected_on(on) else {
            return;
        };
        self.rail.update(cx, |rail, cx| {
            rail.run_item_shortcut(ItemOn::new(on, item), shortcut, cx);
        });
        self.request_redraw(cx);
    }

    /// The Remove key: the scenes rail asks before it takes the selected
    /// items off their canvas, as from their menu.
    pub(super) fn remove(&mut self, cx: &mut Context<'_, Self>) {
        if self.dragging() {
            return;
        }
        self.end_nudge(cx);
        self.rail.update(cx, ScenesRail::remove_from_canvas);
    }
}
