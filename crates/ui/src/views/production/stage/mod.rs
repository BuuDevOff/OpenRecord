//! Preview stage: the PC 16:9 and Mobile 9:16 canvases side by side, as
//! large as the stage allows (TASK.md 11.4).
//!
//! The PC canvas shows the program preview (ADR-0028): the active scene,
//! drawn at the canvas's size in physical pixels, or a share of it on each
//! side under a lower [`PreviewQuality`] (ADR-0095). While the stage is on
//! screen and the PC canvas can be seen, [`PreviewStage`] reads it on the
//! background executor as soon as it publishes a frame, however many a
//! second its canvas has (ADR-0372), and every 33 ms for its status when
//! none comes; it stops it, closing its captures,
//! once the stage leaves the screen, the window is minimised or hidden, or
//! other windows cover all of the PC canvas (ADR-0034, through
//! [`Exposed`]), and starts it again when the canvas can be seen (see
//! [`gate`]). Only the preview stops: recordings, streams and the program
//! output do not depend on it. The Mobile canvas draws the scene prepared for
//! it through a view of its own ([`ProgramView::prepared`]), while a Mobile
//! canvas is on in Settings; arranging it by hand is for later. Sizes come from the stage's laid-out size through
//! `gpui::container_query`
//! (<https://docs.rs/gpui/0.3.0/gpui/fn.container_query.html>).
//!
//! Items of the active scene are arranged on the PC canvas (ADR-0029). A
//! press selects through the scenes rail, which owns the selection; a drag
//! moves, resizes or crops, as one gesture of the undo history; the arrow
//! keys nudge. The geometry is in `super::arrange`. Presses and drags use
//! the scenes as they are now; the outlines are drawn from the scenes the
//! frame on screen was drawn from, so they move with the picture.
//!
//! A selected box also turns by its rotation knob, the safe areas can be
//! shown and snapped to, and a right click or the menu keys open the
//! menu of the item under the pointer, or of the canvas, through the
//! rail (ADR-0119). The item keys that menu lists work here too, on the
//! one selected item (ADR-0168). A press on one of several selected
//! items drags all of them, and the arrow keys nudge all of them, each
//! drag or held key one undo step (`herding`, ADR-0272).

#[cfg(test)]
mod arrange_tests;
#[cfg(test)]
mod changed_keys_tests;
#[cfg(test)]
mod exposure_tests;
mod gate;
mod herding;
#[cfg(test)]
mod herding_tests;
#[cfg(test)]
mod item_keys_tests;
pub(super) mod keys;
mod latency;
mod overlay;
#[cfg(test)]
mod overlay_tests;
mod power;
#[cfg(test)]
mod quality_tests;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    container_query, div, img, linear_color_stop, linear_gradient, prelude::*, AnyElement, App,
    BoxShadow, Context, CursorStyle, Div, Entity, FocusHandle, FutureExt as _, ImageSource,
    KeyUpEvent, Modifiers, Pixels, Point, RenderImage, SharedString, Size, Subscription, Task,
    Window,
};
use openrecord_application::ports::program::{PreviewFrame, PreviewStatus, ProgramPreview};
use openrecord_application::services::program_preview::PreviewConfig;
use openrecord_application::services::scene::{GestureId, SceneService};
use openrecord_domain::canvas::Size as CanvasSize;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{PointF, SceneCollection};
use openrecord_domain::studio::StudioCanvas;

use self::gate::{ShowGate, POLL_PERIOD};
use self::keys::{Cancel, OpenMenu, Redo, Undo, KEY_CONTEXT};
use self::latency::DragLatency;
use self::overlay::{Outline, Overlay, Reach, View};
use self::power::Power;
use super::arrange::{self, Action, Drag, Guide, Herd, Layout, Placed, Press, SafeArea};
use super::layout::{header_meta, panel_header};
use super::sampling::Tick;
use super::scenes::keys::{FitToCanvas, ResetTransform, ToggleLocked, ToggleVisible};
use super::scenes::{ItemShortcut, ScenesRail};
use super::selection::ItemOn;
use super::studio::program_view::ProgramView;
use super::studio::StudioBar;
use crate::components::{glass_panel, GHOST_HEIGHT};
use crate::exposure::Exposed;
use crate::locale::{say, say_with, service_words, Key};
use crate::preview_quality::PreviewQuality;
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{design, font_size, px, radius, spacing, ui_scale};
use crate::views::projector::menu::ProjectorButton;
use crate::views::shell::Shell;

/// Width over height of the PC canvas.
const PC_ASPECT: f32 = 16.0 / 9.0;
/// Width over height of the Mobile canvas.
const MOBILE_ASPECT: f32 = 9.0 / 16.0;
/// Space between the two canvases.
pub(super) const GAP: f32 = spacing::L;
/// Height of the label chip in a canvas corner.
const CHIP_HEIGHT: f32 = 20.0;
/// Least width of a canvas whose label also says its aspect ratio.
const FULL_CHIP_WIDTH: f32 = 120.0;
/// Least width of a canvas that has a label.
const CHIP_WIDTH: f32 = 72.0;
/// The program canvas the scenes are laid out on.
const CANVAS: CanvasSize = PreviewConfig::DEFAULT.canvas;

/// Height of canvases with the given `aspects` (width over height) laid
/// out in a row with `gap` between them, as tall as fits in `width` by
/// `height`. Floored to whole pixels; never negative.
pub fn fit_canvas_height(width: f32, height: f32, aspects: &[f32], gap: f32) -> f32 {
    let total_aspect: f32 = aspects.iter().sum();
    if total_aspect <= 0.0 {
        return 0.0;
    }
    let gaps: f32 = aspects.iter().skip(1).map(|_| gap).sum();
    let width_bound = (width - gaps) / total_aspect;
    width_bound.min(height).max(0.0).floor()
}

/// The preview stage.
pub struct PreviewStage {
    gate: ShowGate,
    /// Whether the PC canvas can be seen (ADR-0034): the preview also
    /// stops while other windows cover all of it.
    exposed: Entity<Exposed>,
    /// The PC canvas's preview switch (ADR-0291): off, the preview stops.
    power: Power,
    /// The polling loop; dropping it cancels the loop.
    poller: Option<Task<()>>,
    /// The preview being stopped, which the next start waits for.
    stopping: Option<Task<()>>,
    /// The Mobile canvas: the scene prepared for it (ADR-0291), when the
    /// app draws one.
    mobile: Option<Entity<ProgramView>>,
    /// Inside of the PC canvas in physical pixels, written at layout.
    well: Rc<Cell<Option<(u32, u32)>>>,
    /// Size the preview was last started with.
    started: Option<(u32, u32)>,
    /// The frame on screen.
    shown: Option<Shown>,
    status: Option<PreviewStatus>,
    /// Whether the window-dependent observers are installed.
    window_wired: bool,
    subscriptions: Vec<Subscription>,
    /// The rail, which owns the selection.
    rail: Entity<ScenesRail>,
    /// Focus of the stage, given by a press on the canvas, for the keys.
    focus: FocusHandle,
    /// The projector menu of the header (ADR-0334), where there is one.
    projector: Option<Entity<ProjectorButton>>,
    /// The studio mode controls of the header (ADR-0416).
    bar: Option<Entity<StudioBar>>,
    /// Sizes the preview drew the sources at.
    sizes: Arc<HashMap<SourceId, CanvasSize>>,
    /// The active scene as it is now, laid out by the last render, for
    /// presses and drags.
    layout: Rc<Layout>,
    /// The drag in progress.
    drag: Option<Dragging>,
    /// The arrow key held down, as one gesture.
    nudge: Option<Nudging>,
    /// The arrow key held down on several items, as one gesture.
    herd_nudge: Option<herding::HerdNudge>,
    /// Timings of the last drag, until they are logged.
    latency: Option<DragLatency>,
    /// Where the overlay last drew the PC canvas on screen.
    screen: Rc<Cell<Option<View>>>,
    /// What the overlay painted last, for the tests.
    #[cfg(test)]
    painted: Rc<std::cell::RefCell<Option<overlay::Painted>>>,
    /// Redraws when the scenes change.
    _watch: Task<()>,
}

impl std::fmt::Debug for PreviewStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewStage")
            .field("gate", &self.gate)
            .field("started", &self.started)
            .field("status", &self.status)
            .field("dragging", &self.drag.is_some())
            .finish_non_exhaustive()
    }
}

/// A preview frame on screen.
struct Shown {
    /// Its sequence number.
    sequence: u64,
    image: Arc<RenderImage>,
    /// Revision of the scenes it was drawn from.
    revision: u64,
    /// The scene it shows, laid out as it was drawn: the outlines.
    layout: Layout,
}

/// What one poll read from the preview.
struct Polled {
    started: Option<(u32, u32)>,
    status: PreviewStatus,
    /// The newest frame, when it is not the one on screen.
    frame: Option<Shown>,
    sizes: Arc<HashMap<SourceId, CanvasSize>>,
}

/// A drag on the canvas: one gesture of the undo history.
struct Dragging {
    scene: SceneId,
    item: SceneItemId,
    /// The scene service's [`SceneService::opened`] when the drag began:
    /// after a collection switch its identifiers may name items of the
    /// new collection (ADR-0129), so the drag ends without another edit.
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
    guides: Vec<Guide>,
    cursor: CursorStyle,
}

/// Arrow-key moves of one item, merged into one entry until the key is
/// released.
#[derive(Debug, Clone, Copy)]
struct Nudging {
    scene: SceneId,
    item: SceneItemId,
    /// As [`Dragging::opened`].
    opened: u64,
    gesture: GestureId,
}

impl PreviewStage {
    /// A stage that arranges the items selected in `rail`, and redraws
    /// when the appearance, the preview quality, the rail or the scenes
    /// change. Window observers are installed by the first render.
    pub fn new(rail: Entity<ScenesRail>, cx: &mut Context<'_, Self>) -> Self {
        keys::bind_keys(cx);
        let appearance = cx.observe_global::<Appearance>(|stage: &mut Self, cx| {
            stage.request_redraw(cx);
        });
        // A new quality changes the well's size in frame pixels, which the
        // next poll asks the preview for.
        let quality = cx.observe_global::<PreviewQuality>(|stage: &mut Self, cx| {
            stage.request_redraw(cx);
        });
        let selection = cx.observe(&rail, |stage, _, cx| stage.request_redraw(cx));
        // A change redraws the stage, which starts the preview again if
        // the canvas can be seen; the poller stops it otherwise.
        let exposed = cx.new(Exposed::new);
        let exposure = cx.observe(&exposed, |stage: &mut Self, _, cx| {
            stage.request_redraw(cx);
        });
        let mut changes = cx.global::<UiServices>().scenes.service.subscribe();
        let watch = cx.spawn(async move |this, cx| {
            while changes.changed().await.is_some() {
                if this.update(cx, Self::scenes_changed).is_err() {
                    break;
                }
            }
        });
        Self {
            gate: ShowGate::default(),
            exposed,
            power: Power::new(cx),
            poller: None,
            stopping: None,
            mobile: mobile_canvas(cx),
            well: Rc::new(Cell::new(None)),
            started: None,
            shown: None,
            status: None,
            window_wired: false,
            subscriptions: vec![appearance, quality, selection, exposure],
            rail,
            focus: cx.focus_handle(),
            projector: ProjectorButton::new(cx),
            bar: None,
            sizes: Arc::default(),
            layout: Rc::default(),
            drag: None,
            nudge: None,
            herd_nudge: None,
            latency: None,
            screen: Rc::default(),
            #[cfg(test)]
            painted: Rc::default(),
            _watch: watch,
        }
    }

    /// Draw the studio mode controls `bar` in the header.
    pub(super) fn set_studio_bar(&mut self, bar: Entity<StudioBar>) {
        self.bar = Some(bar);
    }

    fn service(cx: &App) -> Arc<SceneService> {
        Arc::clone(&cx.global::<UiServices>().scenes.service)
    }

    /// The scenes changed: a drag whose item is gone, whose scene is no
    /// longer shown, or whose collection was switched away, ends.
    fn scenes_changed(&mut self, cx: &mut Context<'_, Self>) {
        let service = Self::service(cx);
        let opened = service.opened();
        let gone = |scene: SceneId, item: SceneItemId, began: u64| {
            began != opened
                || service.active() != Some(scene)
                || service.snapshot().item(scene, item).is_none()
        };
        if self
            .drag
            .as_ref()
            .is_some_and(|drag| gone(drag.scene, drag.item, drag.opened))
        {
            self.release(cx);
        }
        if self
            .nudge
            .is_some_and(|nudge| gone(nudge.scene, nudge.item, nudge.opened))
        {
            self.end_nudge(cx);
        }
        self.request_redraw(cx);
    }

    /// Whether a drag is in progress.
    fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// A press on the canvas at `at`. `reach` says how near a handle or
    /// the rotation knob must be, how near a line, and where the knob
    /// sits, in canvas pixels; the knob of a selected item comes first.
    fn press(
        &mut self,
        at: PointF,
        modifiers: Modifiers,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Reach {
            handle: reach,
            snap,
            knob,
        } = reach;
        window.focus(&self.focus, cx);
        self.release(cx);
        self.end_nudge(cx);
        let service = Self::service(cx);
        let Some(scene) = service.active() else {
            return;
        };
        let selected = self.rail.read(cx).selected_on(StudioCanvas::Pc).to_vec();
        let safe_areas = self.rail.read(cx).safe_areas();
        let toggle = modifiers.secondary(cx);
        self.log_latency();
        let turned = (!toggle)
            .then(|| arrange::knob_under(&self.layout, &selected, at, reach, knob, CANVAS))
            .flatten()
            .map(|item| Press::Select {
                item,
                drag: Some(Action::Rotate),
            });
        let press = turned.unwrap_or_else(|| {
            arrange::press(&self.layout, &selected, at, reach, toggle, modifiers.alt)
        });
        match press {
            Press::Select { item, drag } => {
                self.rail.update(cx, |rail, cx| {
                    rail.select_from_canvas(ItemOn::new(StudioCanvas::Pc, item), cx);
                });
                if let (Some(action), Some(start)) = (drag, self.layout.item(item)) {
                    self.latency = Some(DragLatency::default());
                    let drag = Drag::new(start.clone(), action, at, CANVAS, &self.layout);
                    let herd = self.herd(action, at, safe_areas, cx);
                    self.drag = Some(Dragging {
                        scene,
                        item,
                        opened: service.opened(),
                        drag: if safe_areas {
                            drag.with_safe_areas(CANVAS)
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
                rail.toggle_from_canvas(ItemOn::new(StudioCanvas::Pc, item), cx);
            }),
            Press::Clear => self.rail.update(cx, ScenesRail::clear_from_canvas),
            Press::Nothing => {}
        }
        self.request_redraw(cx);
    }

    /// A right click on the canvas at `at`, `position` in the window: the
    /// rail opens the menu of the item under it, or of the canvas.
    fn context_menu(
        &mut self,
        at: PointF,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.focus(&self.focus, cx);
        self.release(cx);
        self.end_nudge(cx);
        let selected = self.rail.read(cx).selected_on(StudioCanvas::Pc).to_vec();
        let item = self
            .layout
            .hit(at)
            .and_then(|path| arrange::pick(path, &selected));
        let focus = self.focus.clone();
        self.rail.update(cx, |rail, cx| {
            let item = item.map(|id| ItemOn::new(StudioCanvas::Pc, id));
            rail.context_menu_from_canvas(item, position, focus, cx);
        });
    }

    /// The menu keys: the menu of the one selected item, at its centre,
    /// or of the canvas, at its top-left corner.
    fn open_menu(&mut self, _: &OpenMenu, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(view) = self.screen.get() else {
            return;
        };
        let item = match self.rail.read(cx).selected_on(StudioCanvas::Pc) {
            &[item] => self.layout.item(item),
            _ => None,
        };
        let at = item.map_or_else(|| PointF::new(0.0, 0.0), |placed| placed.point((0.5, 0.5)));
        let item = item.map(|placed| placed.id);
        self.release(cx);
        self.end_nudge(cx);
        let position = view.screen(at);
        let focus = self.focus.clone();
        window.focus(&focus, cx);
        self.rail.update(cx, |rail, cx| {
            let item = item.map(|id| ItemOn::new(StudioCanvas::Pc, id));
            rail.context_menu_from_canvas(item, position, focus, cx);
        });
    }

    /// The pointer moved to `at` during a drag. The first move after a
    /// frame is applied at once; the moves after it wait for the next
    /// frame, so that edits are made at most once a frame.
    fn drag_to(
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
    /// the item.
    fn apply_drag(&mut self, cx: &mut Context<'_, Self>) {
        let service = Self::service(cx);
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if drag.opened != service.opened() {
            // Switched away: the last move is not made.
            drag.pending = None;
            self.release(cx);
            return;
        }
        let Some((at, shift)) = drag.pending.take() else {
            return;
        };
        if drag.herd.is_some() {
            self.apply_herd(at, cx);
            return;
        }
        let Some((transform, guides)) = drag.drag.to(at, shift, drag.snap) else {
            return;
        };
        drag.guides = guides;
        let current = service
            .snapshot()
            .item(drag.scene, drag.item)
            .map(|item| item.transform);
        if current != Some(transform) {
            match service.set_item_transform(drag.scene, drag.item, transform, Some(drag.gesture)) {
                Ok(()) => drag.applied = true,
                Err(_) => {
                    // Locked or gone meanwhile: the drag is over.
                    self.release(cx);
                }
            }
        }
        if let Some(latency) = self.latency.as_mut() {
            latency.applied(service.revision());
        }
        self.request_redraw(cx);
    }

    /// The button was released: the last move is applied and the gesture
    /// ends.
    fn release(&mut self, cx: &mut Context<'_, Self>) {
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
    fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(drag) = self.drag.take() else {
            cx.propagate();
            return;
        };
        let service = Self::service(cx);
        service.end_gesture(drag.gesture);
        if drag.applied {
            let _ = service.undo();
        }
        if let Some(latency) = self.latency.as_mut() {
            latency.end(Instant::now());
        }
        self.request_redraw(cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.release(cx);
        self.end_nudge(cx);
        let _ = Self::service(cx).undo();
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.release(cx);
        self.end_nudge(cx);
        let _ = Self::service(cx).redo();
    }

    /// Move the one selected item by `delta` canvas pixels, or the
    /// several selected (`herding`). Moves while the key is held merge
    /// into one entry.
    fn nudge(&mut self, delta: (f64, f64), cx: &mut Context<'_, Self>) {
        if self.drag.is_some() || self.nudge_several(delta, cx) {
            return;
        }
        let service = Self::service(cx);
        let Some(scene) = service.active() else {
            return;
        };
        let &[item] = self.rail.read(cx).selected_on(StudioCanvas::Pc) else {
            return;
        };
        let snapshot = service.snapshot();
        let layout = Rc::clone(&self.layout);
        let (Some(placed), Some(current)) = (layout.item(item), snapshot.item(scene, item)) else {
            return;
        };
        if current.locked {
            return;
        }
        let opened = service.opened();
        let gesture = match self.nudge {
            Some(nudge) if nudge.scene == scene && nudge.item == item && nudge.opened == opened => {
                nudge.gesture
            }
            _ => {
                self.end_nudge(cx);
                let gesture = service.begin_gesture();
                self.nudge = Some(Nudging {
                    scene,
                    item,
                    opened,
                    gesture,
                });
                gesture
            }
        };
        // From the item's transform now, so presses faster than frames add up.
        let start = Placed {
            transform: current.transform,
            ..placed.clone()
        };
        let moved = arrange::moved(&start, PointF::new(delta.0, delta.1));
        let _ = service.set_item_transform(scene, item, moved, Some(gesture));
    }

    /// An item key: run it on the one selected item, not during a drag.
    fn item_shortcut(&mut self, shortcut: ItemShortcut, cx: &mut Context<'_, Self>) {
        if self.drag.is_some() {
            return;
        }
        self.end_nudge(cx);
        let &[item] = self.rail.read(cx).selected_on(StudioCanvas::Pc) else {
            return;
        };
        self.rail.update(cx, |rail, cx| {
            rail.run_item_shortcut(ItemOn::new(StudioCanvas::Pc, item), shortcut, cx);
        });
        self.request_redraw(cx);
    }

    fn end_nudge(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(nudge) = self.nudge.take() {
            Self::service(cx).end_gesture(nudge.gesture);
        }
        if let Some(nudge) = self.herd_nudge.take() {
            Self::service(cx).end_gesture(nudge.gesture);
        }
    }

    /// Every redraw request goes through here (see [`gate`]).
    fn request_redraw(&mut self, cx: &mut Context<'_, Self>) {
        self.gate.redraw_requested(Instant::now());
        cx.notify();
    }

    /// Whether the preview may run now: it is switched on, the window is
    /// shown and the PC canvas can be seen, or the platform cannot tell.
    fn shows(&self, window: &Window, cx: &App) -> bool {
        self.power.is_on() && self.exposed.read(cx).shows(window)
    }

    /// Observe the shell, whose every change may hide or show the stage,
    /// and the window's visibility.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.window_wired {
            return;
        }
        self.window_wired = true;
        if let Some(Some(shell)) = window.root::<Shell>() {
            let shell = cx.observe_in(&shell, window, |stage, _, _, _| {
                stage.gate.redraw_requested(Instant::now());
            });
            self.subscriptions.push(shell);
        }
        let visibility = cx.observe_window_visibility(window, |_, visibility, _, cx| {
            if visibility.is_visible() {
                cx.notify();
            }
        });
        self.subscriptions.push(visibility);
    }

    fn spawn_poller(&mut self, window: &Window, cx: &mut Context<'_, Self>) -> Task<()> {
        let preview = Arc::clone(&cx.global::<UiServices>().preview);
        let mut frames = preview.subscribe();
        let well = Rc::clone(&self.well);
        let stopping = self.stopping.take();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(stopping) = stopping {
                stopping.await;
            }
            loop {
                let tick = cx.update(|window, cx| {
                    this.update(cx, |stage, cx| {
                        let visible = stage.shows(window, cx);
                        stage.gate.tick(Instant::now(), visible)
                    })
                });
                match tick {
                    Ok(Ok(Tick::Sample)) => {}
                    Ok(Ok(Tick::Stop)) => {
                        let _ = cx.update(|window, cx| {
                            this.update(cx, |stage, cx| stage.stop(window, cx))
                        });
                        break;
                    }
                    _ => break,
                }
                let Ok((started, shown, refresh)) = this.read_with(cx, |stage, cx| {
                    (
                        stage.started,
                        stage.shown.as_ref().map(|shown| shown.sequence),
                        stage.exposed.read(cx).refresh_rate(),
                    )
                }) else {
                    break;
                };
                let wanted = well.get();
                let preview = Arc::clone(&preview);
                let polled = cx
                    .background_executor()
                    .spawn(async move {
                        preview.shown_at(refresh);
                        poll(&*preview, wanted, started, shown)
                    })
                    .await;
                let applied = cx.update(|window, cx| {
                    this.update(cx, |stage, cx| stage.apply(polled, window, cx))
                });
                if !matches!(applied, Ok(Ok(()))) {
                    break;
                }
                // The next frame or the next poll, whichever comes first.
                let executor = cx.background_executor().clone();
                if let Ok(false) = frames.next().with_timeout(POLL_PERIOD, &executor).await {
                    // No frame will wake the stage any more.
                    executor.timer(POLL_PERIOD).await;
                }
            }
        })
    }

    fn apply(&mut self, polled: Polled, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.started = polled.started;
        let mut changed = false;
        if let Some(frame) = polled.frame {
            if let Some(old) = self.shown.replace(frame) {
                let _ = window.drop_image(old.image);
            }
            changed = true;
        }
        if self.status.as_ref() != Some(&polled.status) {
            self.status = Some(polled.status);
            changed = true;
        }
        if *self.sizes != *polled.sizes {
            self.sizes = polled.sizes;
            changed = true;
        }
        if changed {
            self.request_redraw(cx);
        }
    }

    /// The stage left the screen: stop the preview, closing its captures,
    /// and let the frame go.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.release(cx);
        self.end_nudge(cx);
        self.log_latency();
        let preview = Arc::clone(&cx.global::<UiServices>().preview);
        self.stopping = Some(
            cx.background_executor()
                .spawn(async move { preview.stop() }),
        );
        self.started = None;
        self.status = None;
        if let Some(old) = self.shown.take() {
            let _ = window.drop_image(old.image);
        }
        // Redraws only if the stage is still shown, which starts it again.
        cx.notify();
    }
}

/// One poll, on the background executor: start or resize the preview when
/// the well's size changed, then read its status and any newer frame.
fn poll(
    preview: &dyn ProgramPreview,
    wanted: Option<(u32, u32)>,
    started: Option<(u32, u32)>,
    shown: Option<u64>,
) -> Polled {
    let mut started = started;
    if let Some((width, height)) = wanted.filter(|size| Some(*size) != started) {
        preview.start(width, height);
        started = Some((width, height));
    }
    let status = preview.status();
    // Stopped behind the stage's back: start it again at the next poll.
    if status == PreviewStatus::Stopped {
        started = None;
    }
    let drawn = preview.drawn();
    let frame = drawn
        .as_ref()
        .filter(|drawn| Some(drawn.frame.sequence) != shown)
        .and_then(|drawn| {
            let image = render_image(&drawn.frame)?;
            let layout = drawn.scene.map_or_else(Layout::default, |scene| {
                arrange::layout(&drawn.collection, scene, CANVAS, &|source| {
                    drawn.sizes.get(&source).copied()
                })
            });
            Some(Shown {
                sequence: drawn.frame.sequence,
                image,
                revision: drawn.revision,
                layout,
            })
        });
    Polled {
        started,
        status,
        frame,
        sizes: drawn.map_or_default(|drawn| drawn.sizes),
    }
}

/// `frame` as a GPUI image. GPUI draws a `RenderImage`'s bytes as BGRA
/// whatever the buffer's pixel type says, so the rows are copied as they
/// are.
fn render_image(frame: &PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// What the header says about the preview, briefly: why nothing or not
/// everything is drawn.
fn note(status: Option<&PreviewStatus>, collection: &SceneCollection) -> Option<SharedString> {
    match status? {
        PreviewStatus::Unavailable { reason } => Some(service_words(reason).into()),
        PreviewStatus::Stopped => None,
        PreviewStatus::Running {
            problem: Some(problem),
            ..
        } => Some(service_words(problem).into()),
        PreviewStatus::Running { not_drawn, .. } => match not_drawn.as_slice() {
            [] => None,
            [one] => Some(match collection.source(one.source) {
                Some(source) => say_with(
                    Key::PanelNotDrawnOne,
                    &[
                        ("source", &source.name),
                        ("reason", &service_words(&one.reason)),
                    ],
                )
                .into(),
                None => service_words(&one.reason).into(),
            }),
            several => Some(
                say_with(
                    Key::PanelNotDrawnMany,
                    &[("count", &several.len().to_string())],
                )
                .into(),
            ),
        },
    }
}

impl Render for PreviewStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let _probe = crate::probe::enter(crate::probe::View::PreviewStage);
        self.wire_window(window, cx);
        if self.gate.rendered(self.shows(window, cx)) {
            self.poller = Some(self.spawn_poller(window, cx));
        }
        let palette = cx.global::<Appearance>().settings.palette();
        let service = Self::service(cx);
        // Read before the snapshot: the snapshot is at least this new.
        let revision = service.revision();
        let collection = service.snapshot();
        let note = note(self.status.as_ref(), &collection);
        let overlay = self.overlay(&collection, &palette, cx);
        let outlined = self.shown.as_ref().map_or(revision, |shown| shown.revision);
        self.time_render(outlined);
        let well = Rc::clone(&self.well);
        let exposed = self.exposed.clone();
        let image = self.shown.as_ref().map(|shown| Arc::clone(&shown.image));
        let colors = palette;
        // The user's choice, or the adaptive policy's cap when coarser
        // (ADR-0220).
        let mobile = self.mobile.clone();
        let quality = PreviewQuality::drawn(cx);
        let mut header = panel_header(say(Key::PanelPreview), &palette);
        if let Some(note) = note {
            header = header.child(
                header_meta(note, &palette)
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .truncate(),
            );
        }
        let controls = self.header_controls();
        // Its controls write less in a narrow stage.
        let header = div().flex_none().h(px(GHOST_HEIGHT)).child(container_query(
            move |size, window, cx| {
                let header = header.w_full();
                controls.on(header, design(size.width), &colors, window, cx)
            },
        ));
        let panel = glass_panel(&palette)
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::open_menu))
            .on_action(cx.listener(|stage, _: &ToggleVisible, _, cx| {
                stage.item_shortcut(ItemShortcut::ToggleVisible, cx);
            }))
            .on_action(cx.listener(|stage, _: &ToggleLocked, _, cx| {
                stage.item_shortcut(ItemShortcut::ToggleLocked, cx);
            }))
            .on_action(cx.listener(|stage, _: &FitToCanvas, _, cx| {
                stage.item_shortcut(ItemShortcut::Fit, cx);
            }))
            .on_action(cx.listener(|stage, _: &ResetTransform, _, cx| {
                stage.item_shortcut(ItemShortcut::ResetTransform, cx);
            }))
            .on_key_up(cx.listener(|stage, _: &KeyUpEvent, _, cx| stage.end_nudge(cx)));
        Self::with_nudges(panel, cx)
            .flex_1()
            .min_h(px(0.0))
            .child(header)
            .child(
                div().flex_1().min_h(px(0.0)).relative().child(
                    container_query(move |size, window, _| {
                        let scale = quality.frame_scale(window.scale_factor());
                        let mobile = mobile.clone();
                        canvases(
                            size,
                            scale,
                            &well,
                            &exposed,
                            (image, mobile),
                            &colors,
                            overlay,
                        )
                    })
                    .absolute()
                    .top_0()
                    .left_0(),
                ),
            )
    }
}

impl PreviewStage {
    /// Count this render in the timings of the last drag, its outline
    /// drawn from the scenes at `outline`; log them once it is over.
    fn time_render(&mut self, outline: u64) {
        let picture = self.shown.as_ref().map(|shown| shown.revision);
        let Some(latency) = self.latency.as_mut() else {
            return;
        };
        let now = Instant::now();
        latency.rendered(outline, picture, now);
        if latency.finished(now) {
            self.log_latency();
        }
    }

    /// Log the timings of the last drag, and forget them.
    fn log_latency(&mut self) {
        let Some(latency) = self.latency.take() else {
            return;
        };
        let (picture, outline) = latency.summary();
        let tenth = |ms: f64| (ms * 10.0).round() / 10.0;
        tracing::debug!(
            moves = picture.count + picture.unshown,
            picture_unshown = picture.unshown,
            picture_median_ms = tenth(picture.median_ms),
            picture_p95_ms = tenth(picture.p95_ms),
            picture_max_ms = tenth(picture.max_ms),
            outline_median_ms = tenth(outline.median_ms),
            outline_p95_ms = tenth(outline.p95_ms),
            outline_max_ms = tenth(outline.max_ms),
            "drag shown"
        );
    }

    /// Lay out the active scene, and say what the overlay draws: the
    /// outlines of the selected items, where the frame on screen shows
    /// them (where they are now when there is no frame), and the guides of
    /// the drag.
    fn overlay(
        &mut self,
        collection: &SceneCollection,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Overlay {
        let sizes = Arc::clone(&self.sizes);
        let layout = Self::service(cx)
            .active()
            .map_or_else(Layout::default, |scene| {
                arrange::layout(collection, scene, CANVAS, &|source| {
                    sizes.get(&source).copied()
                })
            });
        let rail = self.rail.read(cx);
        let selected = rail.selected_on(StudioCanvas::Pc);
        let safe_areas = if rail.safe_areas() {
            SafeArea::ALL.map(|area| area.rect(CANVAS)).to_vec()
        } else {
            Vec::new()
        };
        let shown = self.shown.as_ref().map_or(&layout, |shown| &shown.layout);
        let outlines = shown
            .items()
            .iter()
            .filter(|placed| selected.contains(&placed.id))
            .map(Outline::of)
            .collect();
        self.layout = Rc::new(layout);
        Overlay {
            stage: cx.entity(),
            canvas: CANVAS,
            outlines,
            guides: self
                .drag
                .as_ref()
                .map_or_else(Vec::new, |drag| drag.guides.clone()),
            safe_areas,
            screen: Rc::clone(&self.screen),
            dragging: self.drag.as_ref().map(|drag| drag.cursor),
            line: palette.shared.accent,
            guide: palette.shared.accent_hover,
            safe: palette.text_muted,
            #[cfg(test)]
            painted: Rc::clone(&self.painted),
        }
    }

    /// `panel` with the arrow keys bound to nudges.
    fn with_nudges(panel: Div, cx: &mut Context<'_, Self>) -> Div {
        use self::keys::{
            NudgeDown, NudgeDownFar, NudgeLeft, NudgeLeftFar, NudgeRight, NudgeRightFar, NudgeUp,
            NudgeUpFar, NUDGE, NUDGE_FAR,
        };
        panel
            .on_action(cx.listener(|stage, _: &NudgeLeft, _, cx| stage.nudge((-NUDGE, 0.0), cx)))
            .on_action(cx.listener(|stage, _: &NudgeRight, _, cx| stage.nudge((NUDGE, 0.0), cx)))
            .on_action(cx.listener(|stage, _: &NudgeUp, _, cx| stage.nudge((0.0, -NUDGE), cx)))
            .on_action(cx.listener(|stage, _: &NudgeDown, _, cx| stage.nudge((0.0, NUDGE), cx)))
            .on_action(cx.listener(|stage, _: &NudgeLeftFar, _, cx| {
                stage.nudge((-NUDGE_FAR, 0.0), cx);
            }))
            .on_action(cx.listener(|stage, _: &NudgeRightFar, _, cx| {
                stage.nudge((NUDGE_FAR, 0.0), cx);
            }))
            .on_action(cx.listener(|stage, _: &NudgeUpFar, _, cx| {
                stage.nudge((0.0, -NUDGE_FAR), cx);
            }))
            .on_action(cx.listener(|stage, _: &NudgeDownFar, _, cx| {
                stage.nudge((0.0, NUDGE_FAR), cx);
            }))
    }
}

/// The PC and Mobile canvases, as large as `size` allows. The PC canvas
/// writes its inside to `well`, in frame pixels at `scale` per logical
/// pixel, and carries the probe of `exposed`. The wells are drawn through
/// `tokens::px`, so they are fitted in design pixels (ADR-0161).
fn canvases(
    size: Size<Pixels>,
    scale: f32,
    well: &Cell<Option<(u32, u32)>>,
    exposed: &Entity<Exposed>,
    (image, mobile): (Option<Arc<RenderImage>>, Option<Entity<ProgramView>>),
    palette: &Palette,
    overlay: Overlay,
) -> Div {
    let height = fit_canvas_height(
        design(size.width),
        design(size.height),
        &[PC_ASPECT, MOBILE_ASPECT],
        GAP,
    );
    let width = (height * PC_ASPECT).floor();
    // Inside the 1 px border, at the interface scale the well is drawn at.
    well.set(physical(width - 2.0, height - 2.0, scale * ui_scale()));
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(GAP))
        .child(
            canvas(
                StudioCanvas::Pc,
                PC_ASPECT,
                height,
                image.map(picture),
                palette,
                Some(overlay),
            )
            // Last, over the picture and the overlay; it takes no input.
            .child(Exposed::probe(exposed)),
        )
        .child(canvas(
            StudioCanvas::Mobile,
            MOBILE_ASPECT,
            height,
            mobile.map(IntoElement::into_any_element),
            palette,
            None,
        ))
}

/// `width` × `height` logical pixels in physical pixels, or `None` when
/// the well is too small to draw in.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn physical(width: f32, height: f32, scale: f32) -> Option<(u32, u32)> {
    let width = (width * scale).round();
    let height = (height * scale).round();
    // Well sides stay far below u32::MAX.
    (width >= 2.0 && height >= 2.0).then_some((width as u32, height as u32))
}

/// `image` over a whole well.
fn picture(image: Arc<RenderImage>) -> AnyElement {
    img(ImageSource::Render(image))
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(radius::MD - 1.0))
        .into_any_element()
}

/// The view of the Mobile canvas, when the app draws the scene prepared
/// for it over the studio the rail's scenes are in.
fn mobile_canvas(cx: &mut Context<'_, PreviewStage>) -> Option<Entity<ProgramView>> {
    let services = cx.global::<UiServices>();
    let studio = Arc::clone(services.studio.shared(&services.scenes.service)?);
    let preview = Arc::clone(services.studio.mobile_preview.as_ref()?);
    let canvases = Arc::clone(&services.preferences);
    Some(cx.new(|cx| ProgramView::prepared(preview, studio, canvases, cx)))
}

/// The label in the corner of a well of `canvas`, `width` wide: its name,
/// with its aspect ratio where it fits; none in a well too narrow for it.
pub(super) fn canvas_chip(canvas: StudioCanvas, width: f32, palette: &Palette) -> Option<Div> {
    if width < CHIP_WIDTH {
        return None;
    }
    let label = match (canvas, width >= FULL_CHIP_WIDTH) {
        (StudioCanvas::Pc, true) => Key::PanelPcCanvas,
        (StudioCanvas::Pc, false) => Key::SelectionPc,
        (StudioCanvas::Mobile, true) => Key::PanelMobileCanvas,
        (StudioCanvas::Mobile, false) => Key::SelectionMobile,
    };
    let chip = div()
        .absolute()
        .top(px(spacing::S))
        .left(px(spacing::S))
        .flex()
        .items_center()
        .h(px(CHIP_HEIGHT))
        .px(px(spacing::S))
        .rounded(px(radius::SM))
        .bg(palette.panel_strong)
        .border_1()
        .border_color(palette.border)
        .text_size(px(font_size::CAPTION))
        .text_color(palette.text_muted)
        .whitespace_nowrap()
        .child(say(label));
    Some(chip)
}

/// A canvas well `height` pixels tall, labelled in its corner, showing
/// `inside` when there is something, with `overlay` on top. The well deepens
/// towards ink along the diagonal; it is opaque unless the user turned
/// opaque canvases off.
fn canvas(
    canvas: StudioCanvas,
    aspect: f32,
    height: f32,
    inside: Option<AnyElement>,
    palette: &Palette,
    overlay: Option<Overlay>,
) -> Div {
    let well = div()
        .relative()
        .flex_none()
        .overflow_hidden()
        .w(px((height * aspect).floor()))
        .h(px(height))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(linear_gradient(
            135.0,
            linear_color_stop(palette.canvas, 0.0),
            linear_color_stop(palette.canvas_deep, 1.0),
        ))
        .shadow(vec![BoxShadow::new(px(0.0), px(1.0), palette.well_shade)
            .blur_radius(px(3.0))
            .inset()]);
    #[cfg(test)]
    let well = well.debug_selector(move || {
        if aspect > 1.0 {
            "stage-canvas-pc"
        } else {
            "stage-canvas-mobile"
        }
        .to_owned()
    });
    let well = well
        .children(inside)
        .children(canvas_chip(canvas, height * aspect, palette));
    match overlay {
        Some(overlay) => well.child(overlay::element(overlay)),
        None => well,
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::program::{DrawnFrame, NotDrawn};
    use openrecord_domain::ids::SourceId;
    use openrecord_domain::scene::{Transform, Vec2};
    use openrecord_domain::source::SourceKindTag;

    use super::*;

    const ASPECTS: [f32; 2] = [PC_ASPECT, MOBILE_ASPECT];

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_wide_stage_is_bound_by_its_height() {
        assert!(close(
            fit_canvas_height(4000.0, 400.0, &ASPECTS, 16.0),
            400.0
        ));
    }

    #[test]
    fn a_narrow_stage_is_bound_by_its_width() {
        // (832 - 16) / (16/9 + 9/16) = 348.67…, floored.
        let height = fit_canvas_height(832.0, 590.0, &ASPECTS, 16.0);
        assert!(close(height, 348.0), "height {height}");
        let used = height * PC_ASPECT + height * MOBILE_ASPECT + 16.0;
        assert!(used <= 832.0);
    }

    #[test]
    fn one_canvas_has_no_gap() {
        assert!(close(
            fit_canvas_height(160.0, 500.0, &[16.0 / 9.0], 16.0),
            90.0
        ));
    }

    #[test]
    fn no_space_or_no_canvas_gives_zero() {
        assert!(close(fit_canvas_height(10.0, 400.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(-50.0, -10.0, &ASPECTS, 16.0), 0.0));
        assert!(close(fit_canvas_height(800.0, 400.0, &[], 16.0), 0.0));
    }

    #[test]
    fn the_well_is_measured_in_physical_pixels() {
        assert_eq!(physical(640.0, 360.0, 1.5), Some((960, 540)));
        assert_eq!(physical(1.0, 360.0, 1.0), None);
        assert_eq!(physical(-2.0, -2.0, 2.0), None);
    }

    #[test]
    fn frames_keep_their_size_and_bytes() {
        let frame = PreviewFrame {
            width: 2,
            height: 1,
            bgra: Arc::from(vec![1, 2, 3, 255, 4, 5, 6, 255].into_boxed_slice()),
            sequence: 7,
        };
        let image = render_image(&frame).unwrap();
        assert_eq!(image.as_bytes(0), Some(&[1, 2, 3, 255, 4, 5, 6, 255][..]));
        let short = PreviewFrame {
            bgra: Arc::from(vec![0; 4].into_boxed_slice()),
            ..frame
        };
        assert!(render_image(&short).is_none(), "rows shorter than the size");
    }

    /// A running preview that drew `0`.
    struct Drew(DrawnFrame);

    impl ProgramPreview for Drew {
        fn status(&self) -> PreviewStatus {
            PreviewStatus::Running {
                not_drawn: Vec::new(),
                problem: None,
            }
        }
        fn start(&self, _: u32, _: u32) {}
        fn stop(&self) {}
        fn latest(&self) -> Option<Arc<PreviewFrame>> {
            Some(Arc::clone(&self.0.frame))
        }
        fn drawn(&self) -> Option<DrawnFrame> {
            Some(self.0.clone())
        }
    }

    #[test]
    fn a_frame_is_outlined_where_it_was_drawn() {
        let scenes = SceneService::in_memory();
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        let (source, item) = scenes
            .add_source(scene, SourceKindTag::Color.default_kind(), None)
            .unwrap();
        let at = |x| Transform {
            position: Vec2::new(x, 50.0),
            ..Transform::IDENTITY
        };
        scenes
            .set_item_transform(scene, item, at(100.0), None)
            .unwrap();
        let drawn_from = scenes.snapshot();
        // The scenes moved on after the frame was drawn.
        scenes
            .set_item_transform(scene, item, at(700.0), None)
            .unwrap();
        let preview = Drew(DrawnFrame {
            frame: Arc::new(PreviewFrame {
                width: 1,
                height: 1,
                bgra: Arc::from(vec![0; 4].into_boxed_slice()),
                sequence: 3,
            }),
            collection: drawn_from,
            scene: Some(scene),
            sizes: Arc::new(HashMap::from([(source, CanvasSize::new(400, 300))])),
            revision: 2,
        });
        let shown = poll(&preview, None, Some((1, 1)), None)
            .frame
            .expect("a new frame");
        assert_eq!((shown.sequence, shown.revision), (3, 2));
        let placed = shown.layout.item(item).expect("the item, as drawn");
        assert_eq!(placed.transform.position, Vec2::new(100.0, 50.0));
        assert!(
            poll(&preview, None, Some((1, 1)), Some(3)).frame.is_none(),
            "a frame on screen is not read again"
        );
    }

    #[test]
    fn the_note_names_one_source_and_counts_several() {
        let collection = SceneCollection::empty("Test").unwrap();
        let running = |not_drawn: Vec<NotDrawn>, problem: Option<&str>| PreviewStatus::Running {
            not_drawn,
            problem: problem.map(str::to_owned),
        };
        let missing = |raw| NotDrawn {
            source: SourceId::from_raw(raw),
            reason: "Choose a display.".into(),
        };
        assert_eq!(note(None, &collection), None);
        assert_eq!(note(Some(&PreviewStatus::Stopped), &collection), None);
        assert_eq!(note(Some(&running(Vec::new(), None)), &collection), None);
        assert_eq!(
            note(Some(&running(vec![missing(1)], None)), &collection).as_deref(),
            Some("Choose a display.")
        );
        assert_eq!(
            note(
                Some(&running(vec![missing(1), missing(2)], None)),
                &collection
            )
            .as_deref(),
            Some("2 sources are not shown")
        );
        assert_eq!(
            note(
                Some(&running(vec![missing(1)], Some("Too large."))),
                &collection
            )
            .as_deref(),
            Some("Too large.")
        );
    }
}
