//! Fullscreen projector (ADR-0166): one canvas or one scene, alone and
//! edge to edge on a display, letterboxed on black when the display's
//! shape differs from the canvas's. Nothing of the app's interface is
//! drawn on it.
//!
//! - [`ProjectorView`] is the window's root. It starts its frame feed (a
//!   [`ProgramPreview`] drawing the projected canvas or scene) at the size
//!   the picture takes on the display, in physical pixels, shows each frame
//!   it publishes, however many a second the canvas has (ADR-0372), and
//!   stops it when it closes.
//!   While nobody can see the window (the display is off, the session is
//!   locked, another window covers it) the feed is stopped, as the stage's
//!   preview is (ADR-0034), and its captures close; the last picture stays
//!   and the feed starts again as soon as the window can be seen.
//!   Escape closes it, and the shortcuts of the Production tab work in it
//!   as in the main window, whose keyboard it took. Every call to the
//!   feed, and the copy of each new frame, runs on the background
//!   executor, as the preview stage's do: a feed's `stop` waits for its
//!   captures to close.
//! - [`control`] opens projectors from the app's menus ([`menu`]), closes
//!   the ones that lose what they show and says so (ADR-0334).
//! - [`ProjectorHost`] is the GPUI global that keeps the
//!   [`ProjectorService`] and the open windows: it opens a projector
//!   window through [`windows::GpuiProjectorWindows`], the GPUI adapter of
//!   the [`ProjectorWindows`] port, and closes it on Escape, from a menu,
//!   or when its display, canvas or scene goes away.
//!
//! The tests open windows on GPUI's test platform only: no real window.
//!
//! [`ProjectorWindows`]: openrecord_application::ports::projector::ProjectorWindows

pub(crate) mod control;
#[cfg(test)]
mod control_tests;
mod displays;
#[cfg(test)]
mod exposure_tests;
pub(crate) mod menu;
#[cfg(test)]
mod tests;
pub(crate) mod windows;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, App, Context, Entity, FocusHandle, FutureExt as _, Global, ImageSource,
    KeyDownEvent, RenderImage, Rgba, Subscription, Task, WeakEntity, Window, WindowHandle,
};
use openrecord_application::ports::capture::PlacedDisplay;
use openrecord_application::ports::program::{PreviewFrame, ProgramPreview};
use openrecord_application::ports::projector::ProjectorWindow;
use openrecord_application::services::projectors::{OpenProjectorError, ProjectorService};
use openrecord_domain::canvas::{CanvasSet, FrameRate, Size as CanvasSize};
use openrecord_domain::projector::{
    CloseReason, Projector, ProjectorId, ProjectorSource, Screen, ScreenKey,
};
use openrecord_domain::scene::SceneCollection;

use self::control::Shape;
use self::windows::{GpuiProjectorWindows, Slot};
use super::production::actions::KEY_CONTEXT;
use super::production::ProductionView;
use crate::exposure::Exposed;
use crate::locale::{self, text, Key};
use crate::native::notifications::NotificationTone;
use crate::services::UiServices;

/// Longest time between two polls of the feed. A new frame wakes the
/// projector sooner.
pub const POLL_PERIOD: Duration = Duration::from_micros(16_667);

/// Why a projector window closes from inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseCause {
    /// The Escape key: the window must be closed.
    Escape,
    /// The window system closed the window (its close button, Alt+F4).
    Window,
}

/// Called, deferred, when a projector window closes from inside.
pub type OnClose = Rc<dyn Fn(ProjectorId, CloseCause, &mut App)>;

/// Makes the frame feed of a projector window.
pub type FeedFactory = Arc<dyn Fn(&ProjectorWindow) -> Arc<dyn ProgramPreview>>;

/// The size, in whole pixels, of a `canvas`-shaped picture as large as
/// fits in `room`, centred with black bars on the other sides. Never
/// zero on a side unless `room` is.
#[must_use]
pub fn fit(canvas: CanvasSize, room: (u32, u32)) -> (u32, u32) {
    let (room_w, room_h) = room;
    if canvas.width == 0 || canvas.height == 0 || room_w == 0 || room_h == 0 {
        return (0, 0);
    }
    // Compare room_w / room_h with canvas.width / canvas.height exactly.
    let wider =
        u64::from(room_w) * u64::from(canvas.height) > u64::from(room_h) * u64::from(canvas.width);
    if wider {
        let width = u64::from(room_h) * u64::from(canvas.width) / u64::from(canvas.height);
        (u32::try_from(width).unwrap_or(room_w).max(1), room_h)
    } else {
        let height = u64::from(room_w) * u64::from(canvas.height) / u64::from(canvas.width);
        (room_w, u32::try_from(height).unwrap_or(room_h).max(1))
    }
}

/// The root of a projector window.
pub struct ProjectorView {
    id: ProjectorId,
    feed: Arc<dyn ProgramPreview>,
    canvas: CanvasSize,
    focus: FocusHandle,
    /// Size the feed was last started at.
    started: Option<(u32, u32)>,
    /// The frame on screen and its sequence number.
    shown: Option<(u64, Arc<RenderImage>)>,
    on_close: OnClose,
    closing: bool,
    /// Whether the window can be seen; none in an app without services.
    exposed: Option<Entity<Exposed>>,
    /// The polling loop; dropping it cancels the loop. None while the
    /// window cannot be seen.
    poller: Option<Task<()>>,
}

impl std::fmt::Debug for ProjectorView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectorView")
            .field("id", &self.id)
            .field("canvas", &self.canvas)
            .field("started", &self.started)
            .field("closing", &self.closing)
            .finish_non_exhaustive()
    }
}

impl ProjectorView {
    /// The view of projector `id`, fed by `feed`, showing a canvas of
    /// size `canvas`. It takes the focus so that Escape reaches it.
    pub fn new(
        id: ProjectorId,
        feed: Arc<dyn ProgramPreview>,
        canvas: CanvasSize,
        on_close: OnClose,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_release(|view: &mut Self, cx| {
            if view.started.take().is_some() {
                stop_in_background(&view.feed, cx);
            }
        })
        .detach();
        let entity = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = entity.update(cx, |view, cx| view.close(CloseCause::Window, cx));
            true
        });
        // A change of what can be seen starts the loop again: the picture
        // comes back at once.
        let exposed = cx.has_global::<UiServices>().then(|| {
            let exposed = cx.new(Exposed::new);
            cx.observe_in(&exposed, window, |view, _, window, cx| {
                view.keep_polling(window, cx);
            })
            .detach();
            exposed
        });
        cx.observe_window_visibility(window, |view, _, window, cx| {
            view.keep_polling(window, cx);
        })
        .detach();
        let poller = Some(Self::poll(&feed, window, cx));
        Self {
            id,
            feed,
            canvas,
            focus,
            started: None,
            shown: None,
            on_close,
            closing: false,
            exposed,
            poller,
        }
    }

    /// Its projector.
    #[must_use]
    pub fn id(&self) -> ProjectorId {
        self.id
    }

    /// The size the feed runs at, if started.
    #[must_use]
    pub fn started(&self) -> Option<(u32, u32)> {
        self.started
    }

    /// The polling loop, which ends once the feed is stopped because
    /// nobody can see the window.
    fn poll(feed: &Arc<dyn ProgramPreview>, window: &Window, cx: &Context<'_, Self>) -> Task<()> {
        let mut frames = feed.subscribe();
        cx.spawn_in(window, async move |this, cx| loop {
            let Ok(Some(request)) = this.update_in(cx, |view, window, cx| view.request(window, cx))
            else {
                break;
            };
            let polled = cx
                .background_executor()
                .spawn(async move { request.run() })
                .await;
            if !matches!(
                this.update_in(cx, |view, window, cx| view.apply(polled, window, cx)),
                Ok(true)
            ) {
                break;
            }
            // A frame wakes the window, however many a second the canvas
            // has (ADR-0372).
            let executor = cx.background_executor().clone();
            if let Ok(false) = frames.next().with_timeout(POLL_PERIOD, &executor).await {
                executor.timer(POLL_PERIOD).await;
            }
        })
    }

    /// Poll again if the window can be seen and the loop had ended.
    fn keep_polling(&mut self, window: &Window, cx: &Context<'_, Self>) {
        if !self.closing && self.poller.is_none() && self.seen(window, cx) {
            self.poller = Some(Self::poll(&self.feed, window, cx));
        }
    }

    /// Whether the window is shown and can be seen, or the platform cannot
    /// tell.
    fn seen(&self, window: &Window, cx: &App) -> bool {
        self.exposed.as_ref().map_or_else(
            || window.is_visible(),
            |exposed| exposed.read(cx).shows(window),
        )
    }

    /// What the next poll asks of the feed; `None` once closing.
    fn request(&self, window: &Window, cx: &App) -> Option<Request> {
        (!self.closing).then(|| Request {
            feed: Arc::clone(&self.feed),
            seen: self.seen(window, cx),
            refresh: self
                .exposed
                .as_ref()
                .and_then(|exposed| exposed.read(cx).refresh_rate()),
            wanted: fit(self.canvas, room(window)),
            started: self.started,
            shown: self.shown.as_ref().map(|(sequence, _)| *sequence),
        })
    }

    /// Keep what a poll found. Returns `false` once closing, or once the
    /// feed is stopped while nobody can see the window: the loop ends.
    fn apply(&mut self, polled: Polled, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        if self.closing {
            // Closed while the poll ran: a feed it started is stopped too.
            if polled.started.is_some() && polled.started != self.started {
                stop_in_background(&self.feed, cx);
            }
            return false;
        }
        self.started = polled.started;
        if self.started.is_none() && !self.seen(window, cx) {
            self.poller = None;
            return false;
        }
        if let Some((sequence, image)) = polled.frame {
            if let Some((_, old)) = self.shown.replace((sequence, image)) {
                let _ = window.drop_image(old);
            }
            cx.notify();
        }
        true
    }

    /// Close the projector: stop the feed and tell the host, after this
    /// update. Closing twice does nothing.
    fn close(&mut self, cause: CloseCause, cx: &mut Context<'_, Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.poller = None;
        if self.started.take().is_some() {
            stop_in_background(&self.feed, cx);
        }
        let id = self.id;
        let on_close = Rc::clone(&self.on_close);
        cx.defer(move |cx| on_close(id, cause, cx));
    }
}

/// Stop `feed` on the background executor: it returns once its captures
/// are closed.
fn stop_in_background(feed: &Arc<dyn ProgramPreview>, cx: &App) {
    let feed = Arc::clone(feed);
    cx.background_executor()
        .spawn(async move { feed.stop() })
        .detach();
}

/// One poll of the feed, run on the background executor.
struct Request {
    feed: Arc<dyn ProgramPreview>,
    /// Whether the window can be seen: the feed is stopped otherwise.
    seen: bool,
    /// The refresh rate of the display the window is on, when known.
    refresh: Option<FrameRate>,
    /// The picture's size now.
    wanted: (u32, u32),
    /// The size the feed was started at.
    started: Option<(u32, u32)>,
    /// The sequence number of the frame on screen.
    shown: Option<u64>,
}

/// What a poll found.
struct Polled {
    /// The size the feed runs at now.
    started: Option<(u32, u32)>,
    /// A newer frame, ready for GPUI.
    frame: Option<(u64, Arc<RenderImage>)>,
}

impl Request {
    /// Start or resize the feed to the picture's size, and take a newer
    /// frame; stop it while nobody can see it. Stopped here, before the
    /// next poll may start it, so that the two never cross.
    fn run(self) -> Polled {
        if !self.seen {
            if self.started.is_some() {
                self.feed.stop();
            }
            return Polled {
                started: None,
                frame: None,
            };
        }
        self.feed.shown_at(self.refresh);
        let mut started = self.started;
        if self.wanted != (0, 0) && started != Some(self.wanted) {
            self.feed.start(self.wanted.0, self.wanted.1);
            started = Some(self.wanted);
        }
        let frame = self
            .feed
            .latest()
            .filter(|frame| Some(frame.sequence) != self.shown)
            .and_then(|frame| Some((frame.sequence, render_image(&frame)?)));
        Polled { started, frame }
    }
}

/// The window's inside in physical pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn room(window: &Window) -> (u32, u32) {
    let viewport = window.viewport_size();
    let scale = window.scale_factor();
    let physical = |logical: gpui::Pixels| (f32::from(logical) * scale).round().max(0.0) as u32;
    (physical(viewport.width), physical(viewport.height))
}

/// `frame` as a GPUI image. GPUI draws a `RenderImage`'s bytes as BGRA
/// whatever the buffer's pixel type says, so the rows are copied as they
/// are.
fn render_image(frame: &PreviewFrame) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.to_vec())?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

impl Render for ProjectorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let black = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let scale = window.scale_factor().max(f32::EPSILON);
        let picture = self.shown.as_ref().map(|(_, image)| {
            #[allow(clippy::cast_precision_loss)]
            let (width, height) = {
                let (width, height) = fit(self.canvas, room(window));
                (width as f32 / scale, height as f32 / scale)
            };
            img(ImageSource::Render(Arc::clone(image)))
                .id("projector-picture")
                .w(gpui::px(width))
                .h(gpui::px(height))
        });
        let production = cx
            .try_global::<ProjectorHost>()
            .and_then(|host| host.shortcuts.as_ref()?.upgrade());
        let root = match production {
            Some(production) => {
                production.update(cx, |production, cx| production.with_shortcuts(div(), cx))
            }
            None => div(),
        };
        root.id("projector")
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .relative()
            .size_full()
            .bg(black)
            .flex()
            .items_center()
            .justify_center()
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key == "escape" && !keystroke.modifiers.modified() {
                    view.close(CloseCause::Escape, cx);
                    cx.stop_propagation();
                }
            }))
            .children(picture)
            .children(self.exposed.as_ref().map(Exposed::probe))
    }
}

/// The open projectors and their windows, a GPUI global.
pub struct ProjectorHost {
    service: ProjectorService,
    windows: HashMap<ProjectorId, Slot>,
    feed: FeedFactory,
    /// What each window opened from the app's menus was made for.
    shapes: HashMap<ProjectorId, Option<Shape>>,
    /// The scene collection the projectors were last checked against.
    collection: Option<u64>,
    /// The displays as the sources' picker numbers and measures them, read
    /// as a menu opens.
    placed: Vec<PlacedDisplay>,
    /// Whether the open projectors are being checked now and then.
    watching: bool,
    /// The main window's end and the displays, followed for the app.
    wired: Vec<Subscription>,
    /// The Production tab, whose shortcuts work in the projectors too.
    shortcuts: Option<WeakEntity<ProductionView>>,
    /// Whether a window opened now takes the keyboard: always when the
    /// user opens it, and only when the former one had it when it is
    /// opened again.
    takes_focus: bool,
}

impl Global for ProjectorHost {}

impl ProjectorHost {
    /// No projector open; `feed` makes each window's frame feed.
    #[must_use]
    pub fn new(feed: FeedFactory) -> Self {
        Self {
            service: ProjectorService::new(),
            windows: HashMap::new(),
            feed,
            shapes: HashMap::new(),
            collection: None,
            placed: Vec::new(),
            watching: false,
            wired: Vec::new(),
            shortcuts: None,
            takes_focus: true,
        }
    }

    /// The connected screens, in the window system's order.
    #[must_use]
    pub fn screens(cx: &App) -> Vec<Screen> {
        windows::screens(cx)
    }

    /// The open projectors, oldest first; empty when there is no host.
    #[must_use]
    pub fn projectors(cx: &App) -> Vec<Projector> {
        cx.try_global::<Self>()
            .map_or_default(|host| host.service.projectors().to_vec())
    }

    /// The canvases the open projectors draw.
    #[must_use]
    pub fn projected_canvases(cx: &App) -> Vec<openrecord_domain::ids::CanvasId> {
        cx.try_global::<Self>()
            .map_or_default(|host| host.service.projected_canvases())
    }

    /// Open a projector of `source` fullscreen on `screen`.
    ///
    /// # Errors
    ///
    /// Why it did not open; also when no host was installed.
    pub fn open(
        cx: &mut App,
        source: ProjectorSource,
        screen: &ScreenKey,
        canvases: &CanvasSet,
        scenes: &SceneCollection,
    ) -> Result<ProjectorId, OpenProjectorError> {
        Self::with_windows(cx, |service, windows| {
            service.open(windows, source, screen, canvases, scenes)
        })
        .unwrap_or_else(|| {
            let reason = text(Key::ProjectorUnavailable, locale::current());
            Err(OpenProjectorError::Window(reason.to_owned()))
        })
    }

    /// Close the projector `id` and its window. Returns `false` when it
    /// was not open.
    pub fn close(cx: &mut App, id: ProjectorId) -> bool {
        Self::with_windows(cx, |service, windows| service.close(windows, id)).unwrap_or(false)
    }

    /// Close every projector (the app quits or the collection switches).
    pub fn close_all(cx: &mut App) {
        Self::with_windows(cx, |service, windows| service.close_all(windows));
    }

    /// Close the projectors whose screen, canvas or scene went away.
    pub fn reconcile(
        cx: &mut App,
        canvases: &CanvasSet,
        scenes: &SceneCollection,
    ) -> Vec<(Projector, CloseReason)> {
        Self::with_windows(cx, |service, windows| {
            service.reconcile(windows, canvases, scenes)
        })
        .unwrap_or_default()
    }

    /// Run `f` on the service with the GPUI adapter; `None` when no host
    /// was installed.
    fn with_windows<R>(
        cx: &mut App,
        f: impl FnOnce(&mut ProjectorService, &mut GpuiProjectorWindows<'_>) -> R,
    ) -> Option<R> {
        if !cx.has_global::<Self>() {
            return None;
        }
        Some(cx.update_global::<Self, _>(|host, cx| {
            let mut windows = GpuiProjectorWindows::new(
                cx,
                &mut host.windows,
                host.takes_focus,
                Arc::clone(&host.feed),
                Rc::new(on_close),
            );
            f(&mut host.service, &mut windows)
        }))
    }
}

impl std::fmt::Debug for ProjectorHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectorHost")
            .field("service", &self.service)
            .field("windows", &self.windows.len())
            .field("watching", &self.watching)
            .finish_non_exhaustive()
    }
}

/// GPUI opened the window of projector `id`, or failed to. A window whose
/// projector was closed while it opened is closed at once; a projector
/// whose window failed is forgotten.
fn window_opened(
    id: ProjectorId,
    opened: &gpui::Result<WindowHandle<ProjectorView>>,
    cx: &mut App,
) {
    let opening = cx
        .try_global::<ProjectorHost>()
        .is_some_and(|host| host.windows.get(&id) == Some(&Slot::Opening));
    match *opened {
        Ok(handle) if opening => {
            cx.global_mut::<ProjectorHost>()
                .windows
                .insert(id, Slot::Open(handle));
        }
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        Err(_) => {
            tracing::warn!("a projector window could not be opened");
            if opening {
                let host = cx.global_mut::<ProjectorHost>();
                host.windows.remove(&id);
                host.service.window_closed(id);
                control::say(NotificationTone::Failure, Key::ProjectorNotOpened, cx);
            }
        }
    }
}

/// What a projector window does when it closes from inside.
fn on_close(id: ProjectorId, cause: CloseCause, cx: &mut App) {
    match cause {
        CloseCause::Escape => {
            ProjectorHost::close(cx, id);
        }
        CloseCause::Window => {
            if cx.has_global::<ProjectorHost>() {
                cx.update_global::<ProjectorHost, _>(|host, _| {
                    host.windows.remove(&id);
                    host.service.window_closed(id);
                });
            }
        }
    }
}
