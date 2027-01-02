//! A Program view of studio mode (TASK.md 5.7a, ADR-0194, ADR-0291): the
//! Program of the PC or of the Mobile canvas, the scene on air there,
//! drawn beside the Preview stage.
//!
//! It draws the frames of its canvas's Program preview of
//! [`StudioServices`](crate::services::StudioServices), a program preview
//! that follows the shared studio's Program and whose captures are shared
//! with the stage's (ADR-0194), so it opens no capture the stage holds
//! already. The view runs that preview only while studio mode is on and
//! the view is on screen: from its first render in a visible window until
//! studio mode turns off, the window is hidden, or a redraw it was asked
//! for goes unanswered for [`HIDDEN_AFTER`], which is how a view learns
//! that the Production tab left the screen. Like the stage (ADR-0034), it
//! also stops while its well cannot be seen: covered by other windows,
//! minimised, on a display turned off or in a locked session, as the
//! exposure tracker of [`UiServices`](crate::services::UiServices) says;
//! stopping it releases the captures only it read. Starting and stopping
//! the preview wait for its thread, so they run on the background
//! executor.
//!
//! The Mobile canvas of the stage is such a view too
//! ([`ProgramView::prepared`]): it draws the scene prepared for the Mobile
//! canvas, in studio mode or not, while a Mobile canvas is on in Settings.
//! It keeps what its frame was drawn from ([`ProgramView::drawn`]), which
//! the stage outlines the selected items from, and tells it when that
//! changes ([`Redrawn`]). The Program views keep none: nothing is arranged
//! on them.
//!
//! It stops as well while its canvas's previews are switched off
//! ([`preview_switch`]): the view then stays, saying so. The views stand in
//! one panel ([`program_panel`], ADR-0416), whose header holds the Mobile
//! canvas's switch; the PC canvas's is in the stage's header. The frames
//! are read through the status lines of the studio strip by assistive technology, and the well is labelled.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::frame_wait::{FrameWait, Room};
use crate::preview_picture::{surfaces_wanted, Drawing, Picture, StillShown};
use gpui::{
    container_query, div, linear_color_stop, linear_gradient, prelude::*, App, Context, Div,
    Entity, EventEmitter, FocusHandle, Hsla, Role, SharedString, Subscription, Task, Window,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::{PreviewStatus, ProgramPreview};
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::studio::StudioCanvas;

use super::super::layout::{header_meta, panel_header};
use super::super::measures::Sizes;
use super::super::stage::{canvas_chip, fit_canvas_height, Drawn, GAP as CANVAS_GAP};
use super::preview_switch::preview_switch;
use crate::components::glass_panel;
use crate::exposure::{presented_at, Exposed};
use crate::locale::{say, say_with, service_words, Key};
use crate::preview_quality::PreviewQuality;
use crate::theme::{Appearance, Palette};
use crate::tokens::{design, font_size, px, radius, ui_scale};
use crate::views::shell::Shell;

/// Width over height of `canvas`.
const fn aspect_of(canvas: StudioCanvas) -> f32 {
    match canvas {
        StudioCanvas::Pc => 16.0 / 9.0,
        StudioCanvas::Mobile => 9.0 / 16.0,
    }
}

/// Longest time between two polls of the preview. Each new frame wakes the
/// view sooner, so this is no limit on how many a second it shows.
const POLL_PERIOD: Duration = Duration::from_millis(33);
/// How long a redraw request may go unanswered before the view counts as
/// off screen.
pub(in crate::views::production) const HIDDEN_AFTER: Duration = Duration::from_millis(500);

/// A Program frame on screen.
struct Shown {
    sequence: u64,
    picture: Picture,
}

/// A frame the view does not show yet, as a poll read it.
struct Fresh {
    sequence: u64,
    polled: crate::preview_picture::Polled,
}

/// What one poll read.
struct Polled {
    started: Option<(u32, u32)>,
    status: PreviewStatus,
    frame: Option<Fresh>,
    /// What that frame was drawn from, when the view keeps it.
    drawn: Option<Drawn>,
}

/// The scenes the stage's Mobile canvas is drawn from, or their places,
/// changed on screen.
pub(in crate::views::production) struct Redrawn;

impl EventEmitter<Redrawn> for ProgramView {}

/// The Program view. See the module documentation.
pub(in crate::views::production) struct ProgramView {
    preview: Arc<dyn ProgramPreview>,
    canvas: StudioCanvas,
    /// Set for the Mobile canvas of the stage, which shows the scene
    /// prepared: where the canvases in use are read. `None`: a Program
    /// view.
    canvases: Option<Arc<dyn PreferencesStore>>,
    /// The studio, for the switch of the canvas's previews.
    studio: Arc<StudioService>,
    /// The switch's Tab stop.
    pub(in crate::views::production) switch: FocusHandle,
    /// Whether studio mode is on.
    on: bool,
    /// Whether the polling loop runs.
    running: bool,
    /// When the oldest redraw request no render answered was made.
    unanswered_since: Option<Instant>,
    /// Spaces the redraws asked for while the picture is on a surface.
    still_shown: StillShown,
    poller: Option<Task<()>>,
    /// The stop of the preview, which the next start waits for.
    stopping: Option<Task<()>>,
    /// The well's inside in frame pixels, as last laid out.
    well: Rc<Room>,
    /// The size the preview was started at.
    started: Option<(u32, u32)>,
    shown: Option<Shown>,
    /// What the frame shown was drawn from, on the stage's Mobile canvas.
    drawn: Option<Drawn>,
    /// The sizes its preview drew the sources at last, kept when it stops.
    sizes: Sizes,
    status: Option<PreviewStatus>,
    window_wired: bool,
    /// Whether the well can be seen, made with the window's observers.
    exposed: Option<Entity<Exposed>>,
    subscriptions: Vec<Subscription>,
}

impl ProgramView {
    /// A view of the frames of `preview`, the Program of `canvas` in
    /// `studio`, off until studio mode turns on.
    pub(in crate::views::production) fn new(
        preview: Arc<dyn ProgramPreview>,
        canvas: StudioCanvas,
        studio: Arc<StudioService>,
        cx: &App,
    ) -> Self {
        Self {
            preview,
            canvas,
            canvases: None,
            studio,
            switch: cx.focus_handle().tab_stop(true),
            on: false,
            running: false,
            unanswered_since: None,
            still_shown: StillShown::default(),
            poller: None,
            stopping: None,
            well: Rc::default(),
            started: None,
            shown: None,
            drawn: None,
            sizes: Sizes::default(),
            status: None,
            window_wired: false,
            exposed: None,
            subscriptions: Vec::new(),
        }
    }

    /// The Mobile canvas of the stage: the scene prepared for it, drawn
    /// by `preview`, in studio mode or not. It draws nothing while the
    /// canvases kept in `canvases` have no Mobile one on, and `studio`'s
    /// switch turns it off as it does the Program.
    pub(in crate::views::production) fn prepared(
        preview: Arc<dyn ProgramPreview>,
        studio: Arc<StudioService>,
        canvases: Arc<dyn PreferencesStore>,
        cx: &App,
    ) -> Self {
        Self {
            on: true,
            canvases: Some(canvases),
            ..Self::new(preview, StudioCanvas::Mobile, studio, cx)
        }
    }

    /// Whether studio mode is on, so the view is shown.
    pub(in crate::views::production) fn is_on(&self) -> bool {
        self.on
    }

    /// Studio mode turned on or off, or the canvas's previews did. Off,
    /// the polling loop stops the preview at its next tick, after any
    /// start it made, closing the captures only it read.
    pub(in crate::views::production) fn set_on(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        self.on = on;
        cx.notify();
    }

    /// What the frame shown on the stage's Mobile canvas was drawn from.
    pub(in crate::views::production) fn drawn(&self) -> Option<&Drawn> {
        self.drawn.as_ref()
    }

    /// The sizes the sources were drawn at last there.
    pub(in crate::views::production) fn sizes(&self) -> Sizes {
        Arc::clone(&self.sizes)
    }

    /// The frame now shown was drawn from `drawn`.
    fn draw_from(&mut self, drawn: Option<Drawn>, cx: &mut Context<'_, Self>) {
        let same = match (&self.drawn, &drawn) {
            (None, None) => true,
            (Some(before), Some(now)) => before.is_as(now),
            _ => false,
        };
        if let Some(now) = &drawn {
            self.sizes = Arc::clone(&now.sizes);
        }
        self.drawn = drawn;
        if !same {
            cx.emit(Redrawn);
        }
    }

    /// Ask for a redraw; a view off screen never answers it.
    fn request_redraw(&mut self, cx: &mut Context<'_, Self>) {
        if self.running && self.unanswered_since.is_none() {
            self.unanswered_since = Some(Instant::now());
        }
        cx.notify();
    }

    /// Observe the shell, whose every change may hide the view, and the
    /// window's visibility.
    fn wire_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.window_wired {
            return;
        }
        self.window_wired = true;
        if let Some(Some(shell)) = window.root::<Shell>() {
            let shell = cx.observe_in(&shell, window, |view, _, _, cx| {
                view.request_redraw(cx);
            });
            self.subscriptions.push(shell);
        }
        let visibility = cx.observe_window_visibility(window, |view, _, _, cx| {
            view.request_redraw(cx);
        });
        self.subscriptions.push(visibility);
        // A change redraws the view, which starts the preview again if the
        // well can be seen; the poller stops it otherwise.
        let exposed = cx.new(Exposed::new);
        let exposure = cx.observe(&exposed, |view: &mut Self, _, cx| {
            view.request_redraw(cx);
        });
        self.subscriptions.push(exposure);
        self.exposed = Some(exposed);
    }

    /// Whether the well is drawn in `window`: the canvas's previews are
    /// on, the window is shown and the exposure tracker says the well can
    /// be seen or cannot tell.
    fn shows(&self, window: &Window, cx: &App) -> bool {
        if !self.studio.is_preview_on(self.canvas) {
            return false;
        }
        self.exposed.as_ref().map_or_else(
            || window.is_visible(),
            |exposed| exposed.read(cx).shows(window),
        )
    }

    /// Whether the polling loop goes on at `now`.
    fn keeps_running(&self, now: Instant, window: &Window, cx: &App) -> bool {
        let hidden = self
            .unanswered_since
            .is_some_and(|since| now.saturating_duration_since(since) >= HIDDEN_AFTER);
        self.on && self.running && self.shows(window, cx) && !hidden
    }

    fn spawn_poller(&mut self, window: &Window, cx: &mut Context<'_, Self>) -> Task<()> {
        let preview = Arc::clone(&self.preview);
        let mut frames = FrameWait::new(preview.subscribe(), POLL_PERIOD);
        let well = Rc::clone(&self.well);
        let canvases = self.canvases.clone();
        let stopping = self.stopping.take();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(stopping) = stopping {
                stopping.await;
            }
            loop {
                let goes_on = cx.update(|window, cx| {
                    let goes_on = this.update(cx, |view, cx| {
                        let goes_on = view.keeps_running(Instant::now(), window, cx);
                        if !goes_on {
                            view.stop(window, cx);
                        }
                        goes_on
                    });
                    (goes_on, presented_at(window))
                });
                let Ok((Ok(true), presented)) = goes_on else {
                    break;
                };
                let Ok((started, shown, refresh)) = this.read_with(cx, |view, cx| {
                    (
                        view.started,
                        view.shown.as_ref().map(|shown| shown.sequence),
                        view.exposed
                            .as_ref()
                            .and_then(|exposed| exposed.read(cx).refresh_rate()),
                    )
                }) else {
                    break;
                };
                let wanted = well.get();
                let arranged = canvases.is_some();
                let unused = canvases
                    .as_ref()
                    .is_some_and(|canvases| !has_mobile(&**canvases));
                // Stopping the preview, or starting it, may wait for its
                // thread: off the UI thread. Any other poll reads what the
                // preview keeps (see the stage's).
                let waits = if unused {
                    started.is_some()
                } else {
                    wanted.is_some_and(|size| Some(size) != started)
                };
                let one = {
                    let preview = Arc::clone(&preview);
                    move || {
                        if unused {
                            return rest(&*preview, started);
                        }
                        preview.shown_at(refresh);
                        preview.presented_at(presented);
                        preview.shown_from_surface(surfaces_wanted());
                        poll(&*preview, wanted, started, shown, arranged)
                    }
                };
                let polled = if waits {
                    cx.background_executor().spawn(async move { one() }).await
                } else {
                    one()
                };
                let applied = cx.update(|window, cx| {
                    this.update(cx, |view, cx| {
                        view.apply(polled, window, cx);
                        let shown = view.shown.as_ref();
                        shown.is_some_and(|shown| shown.picture.is_on_surface())
                    })
                });
                let Ok(Ok(on_surface)) = applied else {
                    break;
                };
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
                // On the surface the view shows already: it is on screen,
                // and only a change of what it was drawn from redraws.
                Some(shown) if shown.picture.shows(&fresh.polled) => {
                    shown.sequence = fresh.sequence;
                    // Unless the view left the screen, which only a
                    // redraw request that goes unanswered tells.
                    changed = self.still_shown.due(Instant::now());
                }
                _ => {
                    let old = self.shown.take().map(|shown| shown.picture);
                    self.shown =
                        Picture::adopt(fresh.polled, old, window, cx).map(|picture| Shown {
                            sequence: fresh.sequence,
                            picture,
                        });
                    changed = true;
                }
            }
            self.draw_from(polled.drawn, cx);
        }
        if self.started.is_none() && self.canvases.is_some() {
            // Turned off in Settings: no old picture stays.
            if let Some(old) = self.shown.take() {
                old.picture.forget(window);
                self.draw_from(None, cx);
                changed = true;
            }
        }
        if self.status.as_ref() != Some(&polled.status) {
            self.status = Some(polled.status);
            changed = true;
        }
        if changed {
            self.request_redraw(cx);
        }
    }

    /// Stop the preview on the background executor, after the poll that
    /// may have started it, and let the frame go.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.running = false;
        self.unanswered_since = None;
        self.started = None;
        let preview = Arc::clone(&self.preview);
        self.stopping = Some(
            cx.background_executor()
                .spawn(async move { preview.stop() }),
        );
        self.status = None;
        if let Some(old) = self.shown.take() {
            old.picture.forget(window);
        }
        self.draw_from(None, cx);
        // Redraws only if the view is still shown, which starts it again.
        cx.notify();
    }
}

/// Whether a canvas in use is a Mobile one: the standard canvases when
/// none are kept. Read from memory (`PreferencesStore`).
fn has_mobile(canvases: &dyn PreferencesStore) -> bool {
    let set = canvases.canvas_set().ok().flatten();
    set.unwrap_or_else(CanvasSet::standard)
        .enabled()
        .any(|canvas| StudioCanvas::of_mode(canvas.settings().mode) == StudioCanvas::Mobile)
}

/// One poll of a canvas that is not in use: its preview stopped.
fn rest(preview: &dyn ProgramPreview, started: Option<(u32, u32)>) -> Polled {
    if started.is_some() {
        preview.stop();
    }
    Polled {
        started: None,
        status: PreviewStatus::Stopped,
        frame: None,
        drawn: None,
    }
}

/// One poll: start or resize the preview when the well's size changed,
/// on the background executor, then read its status and any newer
/// frame, with what it was drawn from for a canvas that is `arranged`.
fn poll(
    preview: &dyn ProgramPreview,
    wanted: Option<(u32, u32)>,
    started: Option<(u32, u32)>,
    shown: Option<u64>,
    arranged: bool,
) -> Polled {
    let mut started = started;
    if let Some((width, height)) = wanted.filter(|size| Some(*size) != started) {
        preview.start(width, height);
        started = Some((width, height));
    }
    let status = preview.status();
    if status == PreviewStatus::Stopped {
        started = None;
    }
    // Read together, so that the outlines fit the picture.
    let drawn = arranged.then(|| preview.drawn()).flatten();
    let newest = match &drawn {
        Some(drawn) => Some(Arc::clone(&drawn.frame)),
        None => preview.latest(),
    };
    let frame = newest
        .filter(|frame| Some(frame.sequence) != shown)
        .and_then(|frame| {
            Some(Fresh {
                sequence: frame.sequence,
                polled: crate::preview_picture::Polled::of(&frame)?,
            })
        });
    Polled {
        started,
        status,
        drawn: drawn
            .filter(|_| frame.is_some())
            .map(|drawn| Drawn::of(&drawn, StudioCanvas::Mobile)),
        frame,
    }
}

/// The Program beside the Preview, in one panel laid out as the Preview
/// is: the wells of `programs`, PC first, as large as fits, and in the
/// header the switch of the Mobile canvas's previews.
pub(in crate::views::production) fn program_panel(
    programs: Vec<Entity<ProgramView>>,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let mut header = panel_header(say(Key::PanelProgram), palette);
    if let Some(note) = programs.iter().find_map(|program| program.read(cx).note()) {
        header = header.child(
            header_meta(note, palette)
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .truncate(),
        );
    }
    let mobile = programs.iter().map(|program| program.read(cx));
    let mobile = mobile
        .filter(|program| program.canvas == StudioCanvas::Mobile)
        .map(|program| (Arc::clone(&program.studio), program.switch.clone()))
        .next();
    if let Some((studio, focus)) = mobile {
        let canvas = StudioCanvas::Mobile;
        header = header.child(preview_switch(
            &studio, canvas, true, &focus, palette, window, cx,
        ));
    }
    let wells: Vec<_> = programs
        .into_iter()
        .map(|program| (aspect_of(program.read(cx).canvas), program))
        .collect();
    glass_panel(palette)
        .debug_selector(|| "program-panel".to_owned())
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .child(container_query(move |size, _, _| {
                    let aspects: Vec<f32> = wells.iter().map(|(aspect, _)| *aspect).collect();
                    let height = fit_canvas_height(
                        design(size.width),
                        design(size.height),
                        &aspects,
                        CANVAS_GAP,
                    );
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(CANVAS_GAP))
                        .children(wells.into_iter().map(|(aspect, program)| {
                            div()
                                .flex_none()
                                .w(px((height * aspect).floor()))
                                .h(px(height))
                                .child(program)
                        }))
                })),
        )
}

/// Why nothing or not everything is drawn, briefly.
fn note(status: Option<&PreviewStatus>) -> Option<SharedString> {
    match status? {
        PreviewStatus::Unavailable { reason } => Some(service_words(reason).into()),
        PreviewStatus::Running {
            problem: Some(problem),
            ..
        } => Some(service_words(problem).into()),
        PreviewStatus::Running { not_drawn, .. } if !not_drawn.is_empty() => {
            Some(match not_drawn.len() {
                1 => say(Key::PanelNotDrawn).into(),
                count => say_with(Key::PanelNotDrawnMany, &[("count", &count.to_string())]).into(),
            })
        }
        PreviewStatus::Running { .. } | PreviewStatus::Stopped => None,
    }
}

impl Render for ProgramView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.unanswered_since = None;
        let palette = cx.global::<Appearance>().settings.palette();
        let canvas = self.canvas;
        if !self.on {
            return div().debug_selector(|| "program-view-off".to_owned());
        }
        self.wire_window(window, cx);
        if !self.running && self.shows(window, cx) {
            self.running = true;
            self.poller = Some(self.spawn_poller(window, cx));
        }
        if self.canvases.is_some() {
            return self.stage_canvas(palette.text_muted, cx);
        }
        let off = (!self.studio.is_preview_on(canvas)).then(|| say(Key::StudioPreviewOff));
        let well = Rc::clone(&self.well);
        let image = self.shown.as_ref().map(|shown| shown.picture.drawing());
        let quality = PreviewQuality::drawn(cx);
        div()
            .size_full()
            .relative()
            .child(container_query(move |size, window, _| {
                let aspect = aspect_of(canvas);
                let height = design(size.height)
                    .min(design(size.width).ceil() / aspect)
                    .floor()
                    .max(0.0);
                let scale = quality.frame_scale(window.scale_factor()) * ui_scale();
                well.set(physical(
                    (height * aspect).floor() - 2.0,
                    height - 2.0,
                    scale,
                ));
                program_well(canvas, height, image.clone(), off, &palette)
            }))
            // Last, over the well's room: whether it can be seen.
            .children(self.exposed.as_ref().map(Exposed::probe))
    }
}

impl ProgramView {
    /// Why nothing or not everything is drawn, briefly.
    fn note(&self) -> Option<SharedString> {
        note(self.status.as_ref())
    }

    /// The view as the inside of the stage's Mobile canvas, which the
    /// stage draws around it: the picture, or that the preview is off.
    fn stage_canvas(&self, muted: Hsla, cx: &App) -> Div {
        let off = !self.studio.is_preview_on(self.canvas);
        let well = Rc::clone(&self.well);
        let quality = PreviewQuality::drawn(cx);
        let image = self.shown.as_ref().map(|shown| shown.picture.drawing());
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .debug_selector(|| "stage-mobile-preview".to_owned())
            .child(
                container_query(move |size, window, _| {
                    let scale = quality.frame_scale(window.scale_factor());
                    well.set(physical(
                        f32::from(size.width),
                        f32::from(size.height),
                        scale,
                    ));
                    let inside = div().size_full().flex().items_center().justify_center();
                    match &image {
                        Some(image) => inside.child(image.element(px(radius::MD - 1.0))),
                        None if off => inside
                            .text_size(px(font_size::CAPTION))
                            .text_color(muted)
                            .child(say(Key::StudioPreviewOff)),
                        None => inside,
                    }
                })
                .absolute()
                .top_0()
                .left_0(),
            )
            .children(self.exposed.as_ref().map(Exposed::probe))
    }
}

/// `width` × `height` logical pixels in physical pixels, or `None` when
/// the well is too small to draw in.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn physical(width: f32, height: f32, scale: f32) -> Option<(u32, u32)> {
    let width = (width * scale).round();
    let height = (height * scale).round();
    (width >= 2.0 && height >= 2.0).then_some((width as u32, height as u32))
}

/// The Program well of `canvas`, `height` pixels tall and centred, showing
/// `image` when there is one, or that its preview is `off`.
fn program_well(
    canvas: StudioCanvas,
    height: f32,
    image: Option<Drawing>,
    off: Option<&'static str>,
    palette: &Palette,
) -> Div {
    let (id, name) = match canvas {
        StudioCanvas::Pc => ("program-well", Key::PanelProgramPc),
        StudioCanvas::Mobile => ("program-well-mobile", Key::StudioProgramMobile),
    };
    let mut well = div()
        .id(id)
        .relative()
        .flex_none()
        .overflow_hidden()
        .w(px((height * aspect_of(canvas)).floor()))
        .h(px(height))
        .rounded(px(radius::MD))
        .border_1()
        .border_color(palette.border)
        .bg(linear_gradient(
            135.0,
            linear_color_stop(palette.canvas, 0.0),
            linear_color_stop(palette.canvas_deep, 1.0),
        ))
        .role(Role::Image)
        .aria_label(say(name))
        .debug_selector(move || id.to_owned());
    if let Some(off) = off {
        well = well.flex().items_center().justify_center().child(
            div()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(off),
        );
    }
    if let Some(image) = image {
        well = well.child(image.over(px(radius::MD - 1.0)));
    }
    let width = height * aspect_of(canvas);
    let well = well.children(canvas_chip(canvas, width, palette));
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(well)
}
