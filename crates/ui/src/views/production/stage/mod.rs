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
//! canvas is on in Settings. Sizes come from the stage's laid-out size
//! through `gpui::container_query`
//! (<https://docs.rs/gpui/0.3.0/gpui/fn.container_query.html>).
//!
//! Items are arranged on both canvases the same way (ADR-0029, ADR-0419),
//! each in the scene it shows and on its own list of items (`arranging`). A
//! press selects through the scenes rail, which owns the one selection and
//! says which canvas it is on; that canvas is outlined. A drag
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
mod arranging;
#[cfg(test)]
mod changed_keys_tests;
mod drawn;
#[cfg(test)]
mod exposure_tests;
mod gate;
mod herding;
#[cfg(test)]
mod herding_tests;
mod hint;
#[cfg(test)]
mod item_keys_tests;
pub(super) mod keys;
mod latency;
#[cfg(test)]
mod mobile_tests;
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

use crate::frame_wait::{FrameWait, Room};
use crate::preview_picture::{surfaces_wanted, Drawing, Picture, StillShown};
use gpui::{
    container_query, div, linear_color_stop, linear_gradient, prelude::*, AnyElement, App,
    BoxShadow, Context, Div, Entity, FocusHandle, KeyUpEvent, Pixels, SharedString, Size,
    Subscription, Task, Window,
};
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::ids::SceneItemId;
use openrecord_domain::scene::SceneCollection;
use openrecord_domain::studio::StudioCanvas;

use self::arranging::Dragging;
pub(super) use self::drawn::Drawn;
use self::gate::{ShowGate, POLL_PERIOD};
use self::herding::Nudging;
use self::keys::KEY_CONTEXT;
use self::latency::DragLatency;
use self::overlay::{Outline, Overlay, View};
use self::power::Power;
use super::arrange::{Layout, SafeArea};
use super::layout::{header_meta, panel_header};
use super::measures::Sizes;
use super::sampling::Tick;
use super::scenes::keys::{FitToCanvas, Remove, ResetTransform, ToggleLocked, ToggleVisible};
use super::scenes::{ItemShortcut, ScenesRail};
use super::studio::program_view::{ProgramView, Redrawn};
use super::studio::StudioBar;
use crate::components::{glass_panel, GHOST_HEIGHT};
use crate::exposure::{presented_at, Exposed};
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
    /// Spaces the redraws asked for while the picture is on a surface.
    still_shown: StillShown,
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
    well: Rc<Room>,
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
    sizes: Sizes,
    /// The drag in progress, on either canvas.
    drag: Option<Dragging>,
    /// The arrow key held down, as one gesture.
    nudge: Option<Nudging>,
    /// Timings of the last drag, until they are logged.
    latency: Option<DragLatency>,
    /// The canvas of that drag.
    timed: StudioCanvas,
    /// Where each canvas was drawn last, PC first.
    surfaces: [Surface; 2],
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

/// Where the overlay of a canvas drew it last.
#[derive(Default)]
struct Surface {
    /// The canvas on screen.
    screen: Rc<Cell<Option<View>>>,
    /// What was painted, for the tests.
    #[cfg(test)]
    painted: Rc<std::cell::RefCell<Option<overlay::Painted>>>,
}

/// A preview frame on screen.
struct Shown {
    /// Its sequence number.
    sequence: u64,
    picture: Picture,
    /// What it was drawn from: the outlines.
    drawn: Drawn,
}

/// A frame the stage does not show yet, as a poll read it.
struct Fresh {
    sequence: u64,
    polled: crate::preview_picture::Polled,
    drawn: Drawn,
}

/// What one poll read from the preview.
struct Polled {
    started: Option<(u32, u32)>,
    status: PreviewStatus,
    /// The newest frame, when it is not the one on screen.
    frame: Option<Fresh>,
    sizes: Sizes,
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
        let selection = cx.observe(&rail, |stage: &mut Self, _, cx| {
            stage.end_gone(cx);
            stage.request_redraw(cx);
        });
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
        let mobile = mobile_canvas(cx);
        let mut subscriptions = vec![appearance, quality, selection, exposure];
        if let Some(mobile) = &mobile {
            subscriptions.push(
                cx.subscribe(mobile, |stage: &mut Self, _, _: &Redrawn, cx| {
                    stage.request_redraw(cx);
                }),
            );
        }
        Self {
            gate: ShowGate::default(),
            still_shown: StillShown::default(),
            exposed,
            power: Power::new(cx),
            poller: None,
            stopping: None,
            mobile,
            well: Rc::default(),
            started: None,
            shown: None,
            status: None,
            window_wired: false,
            subscriptions,
            rail,
            focus: cx.focus_handle(),
            projector: ProjectorButton::new(cx),
            bar: None,
            sizes: Arc::default(),
            drag: None,
            nudge: None,
            latency: None,
            timed: StudioCanvas::Pc,
            surfaces: Default::default(),
            _watch: watch,
        }
    }

    /// Draw the studio mode controls `bar` in the header.
    pub(super) fn set_studio_bar(&mut self, bar: Entity<StudioBar>) {
        self.bar = Some(bar);
    }

    fn surface(&self, canvas: StudioCanvas) -> &Surface {
        match canvas {
            StudioCanvas::Pc => &self.surfaces[0],
            StudioCanvas::Mobile => &self.surfaces[1],
        }
    }

    /// What the frame `canvas` shows was drawn from; `None` without one.
    fn drawn_on<'a>(&'a self, canvas: StudioCanvas, cx: &'a App) -> Option<&'a Drawn> {
        match canvas {
            StudioCanvas::Pc => self.shown.as_ref().map(|shown| &shown.drawn),
            StudioCanvas::Mobile => self.mobile.as_ref()?.read(cx).drawn(),
        }
    }

    fn service(cx: &App) -> Arc<SceneService> {
        Arc::clone(&cx.global::<UiServices>().scenes.service)
    }

    /// The scenes changed: what the pointer or a key was doing to an item
    /// that is gone ends.
    fn scenes_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.rail.update(cx, ScenesRail::sync);
        self.end_gone(cx);
        self.request_redraw(cx);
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
        let mut frames = FrameWait::new(preview.subscribe(), POLL_PERIOD);
        let well = Rc::clone(&self.well);
        let stopping = self.stopping.take();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(stopping) = stopping {
                stopping.await;
            }
            loop {
                let tick = cx.update(|window, cx| {
                    let ticked = this.update(cx, |stage, cx| {
                        let visible = stage.shows(window, cx);
                        stage.gate.tick(Instant::now(), visible)
                    });
                    (ticked, presented_at(window))
                });
                let presented = match tick {
                    Ok((Ok(Tick::Sample), presented)) => presented,
                    Ok((Ok(Tick::Stop), _)) => {
                        let _ = cx.update(|window, cx| {
                            this.update(cx, |stage, cx| stage.stop(window, cx))
                        });
                        break;
                    }
                    _ => break,
                };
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
                // Starting the preview may wait for one that stops: off
                // the UI thread. Any other poll reads what the preview
                // keeps, which a thread of the pool woken for each frame
                // cost more than.
                let polled = if wanted.is_some_and(|size| Some(size) != started) {
                    let preview = Arc::clone(&preview);
                    cx.background_executor()
                        .spawn(async move {
                            preview.shown_at(refresh);
                            preview.presented_at(presented);
                            preview.shown_from_surface(surfaces_wanted());
                            poll(&*preview, wanted, started, shown)
                        })
                        .await
                } else {
                    preview.shown_at(refresh);
                    preview.presented_at(presented);
                    preview.shown_from_surface(surfaces_wanted());
                    poll(&*preview, wanted, started, shown)
                };
                let applied = cx.update(|window, cx| {
                    this.update(cx, |stage, cx| {
                        stage.apply(polled, window, cx);
                        let shown = stage.shown.as_ref();
                        shown.is_some_and(|shown| shown.picture.is_on_surface())
                    })
                });
                let Ok(Ok(on_surface)) = applied else {
                    break;
                };
                // The next frame or the next poll, whichever comes first.
                frames
                    .next_in(cx.background_executor(), &well, on_surface)
                    .await;
            }
        })
    }

    fn apply(&mut self, polled: Polled, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.started = polled.started;
        let mut changed = false;
        if let Some(fresh) = polled.frame {
            match &mut self.shown {
                // On the surface the stage shows already, drawn from the
                // same scenes: it is on screen, and nothing is redrawn.
                Some(shown)
                    if shown.picture.shows(&fresh.polled) && shown.drawn.is_as(&fresh.drawn) =>
                {
                    shown.sequence = fresh.sequence;
                    shown.drawn = fresh.drawn;
                    // Unless the stage left the screen, which only a
                    // redraw request that goes unanswered tells.
                    changed = self.still_shown.due(Instant::now());
                }
                _ => {
                    let old = self.shown.take().map(|shown| shown.picture);
                    self.shown =
                        Picture::adopt(fresh.polled, old, window, cx).map(|picture| Shown {
                            sequence: fresh.sequence,
                            picture,
                            drawn: fresh.drawn,
                        });
                    changed = true;
                }
            }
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
            old.picture.forget(window);
        }
        // Redraws only if the stage is still shown, which starts it again.
        cx.notify();
    }
}

/// One poll: start or resize the preview when the well's size changed, on
/// the background executor, then read its status and any newer frame.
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
            Some(Fresh {
                sequence: drawn.frame.sequence,
                polled: crate::preview_picture::Polled::of(&drawn.frame)?,
                drawn: Drawn::of(drawn, StudioCanvas::Pc),
            })
        });
    Polled {
        started,
        status,
        frame,
        sizes: drawn.map_or_default(|drawn| drawn.sizes),
    }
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
        let overlays =
            StudioCanvas::ALL.map(|canvas| self.overlay(canvas, &collection, &palette, cx));
        let picture = self.drawn_on(self.timed, cx).map(|drawn| drawn.revision);
        self.time_render(picture.unwrap_or(revision), picture);
        let well = Rc::clone(&self.well);
        let exposed = self.exposed.clone();
        let image = self.shown.as_ref().map(|shown| shown.picture.drawing());
        let colors = palette;
        // The user's choice, or the adaptive policy's cap when coarser
        // (ADR-0220).
        let mobile = self.mobile.clone();
        let quality = PreviewQuality::drawn(cx);
        let mut header = panel_header(say(Key::PanelPreview), &palette);
        if let Some(note) = &note {
            header = header.child(
                header_meta(note.clone(), &palette)
                    .flex_shrink(1.0)
                    .min_w(px(0.0))
                    .truncate(),
            );
        }
        let hint = note.is_none().then(|| self.hint(&collection, cx)).flatten();
        let controls = self.header_controls(hint);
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
            .on_action(cx.listener(|stage, _: &Remove, _, cx| stage.remove(cx)))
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
                            overlays,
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
    /// drawn from the scenes at `outline` and its picture from those at
    /// `picture`; log them once it is over.
    fn time_render(&mut self, outline: u64, picture: Option<u64>) {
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

    /// The canvas being arranged, when there are two to tell apart: the one
    /// something is selected on.
    fn active_canvas(&self, cx: &App) -> Option<StudioCanvas> {
        let rail = self.rail.read(cx);
        let canvas = rail.selected_canvas();
        (rail.lists(StudioCanvas::Mobile) && !rail.selected_on(canvas).is_empty()).then_some(canvas)
    }

    /// What the overlay of `canvas` draws: the outlines of the items
    /// selected there, where the frame on screen shows them (where they are
    /// now when there is no frame), and the guides of a drag on it. `None`
    /// while the canvas is off in Settings.
    fn overlay(
        &self,
        canvas: StudioCanvas,
        collection: &SceneCollection,
        palette: &Palette,
        cx: &Context<'_, Self>,
    ) -> Option<Overlay> {
        let rail = self.rail.read(cx);
        if !rail.lists(canvas) {
            return None;
        }
        let selected = rail.selected_on(canvas);
        let safe_areas = if rail.safe_areas() {
            SafeArea::ALL.map(|area| area.rect(canvas.stage())).to_vec()
        } else {
            Vec::new()
        };
        let outlines_of = |layout: &Layout, renamed: &HashMap<SceneItemId, SceneItemId>| {
            let name = |id: SceneItemId| renamed.get(&id).copied().unwrap_or(id);
            layout
                .items()
                .iter()
                .filter(|placed| selected.contains(&name(placed.id)))
                .map(Outline::of)
                .collect::<Vec<_>>()
        };
        let outlines = match self.drawn_on(canvas, cx) {
            _ if selected.is_empty() => Vec::new(),
            Some(drawn) => outlines_of(&drawn.layout, &drawn.renamed(collection)),
            None => outlines_of(&self.layout_on(canvas, cx), &HashMap::new()),
        };
        let drag = self.drag.as_ref().filter(|drag| drag.on == canvas);
        let surface = self.surface(canvas);
        Some(Overlay {
            stage: cx.entity(),
            on: canvas,
            active: self.active_canvas(cx) == Some(canvas),
            outlines,
            guides: drag.map_or_else(Vec::new, |drag| drag.guides.clone()),
            safe_areas,
            screen: Rc::clone(&surface.screen),
            dragging: drag.map(|drag| drag.cursor),
            line: palette.shared.accent,
            guide: palette.shared.accent_hover,
            safe: palette.text_muted,
            #[cfg(test)]
            painted: Rc::clone(&surface.painted),
        })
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
    well: &Room,
    exposed: &Entity<Exposed>,
    (image, mobile): (Option<Drawing>, Option<Entity<ProgramView>>),
    palette: &Palette,
    [pc_overlay, mobile_overlay]: [Option<Overlay>; 2],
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
                image.map(|image| image.over(px(radius::MD - 1.0))),
                palette,
                pc_overlay,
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
            mobile_overlay,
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
/// opaque canvases off. The edge of the canvas being arranged has the
/// accent colour.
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
        .border_color(if overlay.as_ref().is_some_and(|overlay| overlay.active) {
            palette.shared.accent
        } else {
            palette.border
        })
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
    use openrecord_application::ports::program::{DrawnFrame, NotDrawn, PreviewFrame};
    use openrecord_domain::canvas::Size as CanvasSize;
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
            bgra: vec![1, 2, 3, 255, 4, 5, 6, 255].into(),
            sequence: 7,
        };
        let image = crate::preview_rows::image(&frame).unwrap();
        assert_eq!(image.as_bytes(0), Some(&[1, 2, 3, 255, 4, 5, 6, 255][..]));
        let short = PreviewFrame {
            bgra: vec![0; 4].into(),
            ..frame
        };
        assert!(
            crate::preview_rows::image(&short).is_none(),
            "rows shorter than the size"
        );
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
                bgra: vec![0; 4].into(),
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
        assert_eq!((shown.sequence, shown.drawn.revision), (3, 2));
        let placed = shown.drawn.layout.item(item).expect("the item, as drawn");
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
