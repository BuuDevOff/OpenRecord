//! The projectors as the app opens them (ADR-0334): from the projector
//! menu of the Preview stage ([`super::menu`]) and from the menus of the
//! scenes rail, on the user's click only.
//!
//! [`install`] hands the window's app a [`ProjectorHost`] over the feeds
//! of [`UiServices::projector_feeds`]; without them no menu offers a
//! projector. It opens nothing: projectors are not kept between runs, so
//! no start, safe or not, opens one.
//!
//! While a projector is open, [`check`] runs once every [`WATCH_PERIOD`],
//! and at once when a display comes or goes. It closes the projectors
//! whose display, canvas or scene went away and says why in a
//! notification, and opens again, in place, those whose display or canvas
//! changed size. With none open nothing runs. The projectors close with
//! the main window, so none keeps the app running.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Entity, Window};
use openrecord_application::ports::projector::ProjectorWindow;
use openrecord_application::services::projectors::OpenProjectorError;
use openrecord_domain::canvas::{CanvasSet, Size as CanvasSize};
use openrecord_domain::ids::SceneId;
use openrecord_domain::projector::{
    CloseReason, Projector, ProjectorError, ProjectorId, ProjectorSource, Screen, ScreenBounds,
    ScreenKey,
};
use openrecord_domain::studio::StudioCanvas;

use super::displays::{self, Name};
use super::windows::Slot;
use super::{menu, ProjectorHost};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;
use crate::views::production::ProductionView;

/// How often the open projectors are checked against the displays, the
/// canvases and the scenes.
pub(crate) const WATCH_PERIOD: Duration = Duration::from_secs(1);

/// What a projector's window was made for: its display's bounds and its
/// canvas's size.
pub(super) type Shape = (ScreenBounds, CanvasSize);

/// Let the app whose main window is `window` open projectors, when the
/// services have feeds for them.
pub(crate) fn install(window: &Window, cx: &mut App) {
    let Some(feeds) = cx
        .try_global::<UiServices>()
        .and_then(|services| services.projector_feeds.clone())
    else {
        return;
    };
    menu::bind_keys(cx);
    let main = window.window_handle().window_id();
    let closed = cx.on_window_closed(move |cx, id| {
        if id == main {
            ProjectorHost::close_all(cx);
        }
    });
    let displays = cx.observe_displays(|_, cx| check(cx));
    let mut host = ProjectorHost::new(Arc::new(move |window: &ProjectorWindow| feeds.feed(window)));
    host.wired = vec![closed, displays];
    cx.set_global(host);
}

/// Let the shortcuts of `production` work in the projectors: a projector
/// takes the keyboard as it opens, while the main window stays in sight.
pub(crate) fn share_shortcuts(production: &Entity<ProductionView>, cx: &mut App) {
    if available(cx) {
        cx.global_mut::<ProjectorHost>().shortcuts = Some(production.downgrade());
    }
}

/// Whether projectors can be opened.
pub(crate) fn available(cx: &App) -> bool {
    cx.has_global::<ProjectorHost>()
}

/// A display in a projector menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScreenRow {
    pub(crate) key: ScreenKey,
    /// The display by its position and size, never by its device name.
    pub(crate) label: String,
    /// Whether the projector is open there, else whether it is the main
    /// display.
    pub(crate) hint: Option<&'static str>,
}

/// A menu listing the displays opens: ask how the sources' picker names
/// them. The menus observe the [`ProjectorHost`] to name them again then.
pub(crate) fn read_displays(cx: &mut App) {
    displays::read(cx);
}

/// The displays `source` can be shown on, by number.
pub(crate) fn screen_rows(source: ProjectorSource, cx: &App) -> Vec<ScreenRow> {
    let language = locale::language(cx);
    let screens = ProjectorHost::screens(cx);
    let placed = cx
        .try_global::<ProjectorHost>()
        .map_or(&[][..], |host| &host.placed);
    let mut named: Vec<(Name, Screen)> = displays::names(&screens, placed)
        .into_iter()
        .zip(screens)
        .collect();
    named.sort_by_key(|(name, _)| name.number);
    named
        .into_iter()
        .map(|(name, screen)| {
            let hint = if showing(source, &screen.key, cx).is_some() {
                Some(Key::ProjectorShowing)
            } else {
                screen.primary.then_some(Key::ProjectorMainDisplay)
            };
            ScreenRow {
                label: screen_name(name, language),
                hint: hint.map(|key| text(key, language)),
                key: screen.key,
            }
        })
        .collect()
}

/// `name` in words.
fn screen_name(name: Name, language: Language) -> String {
    fill(
        Key::ProjectorDisplay,
        language,
        &[
            ("number", &name.number.to_string()),
            ("width", &name.width.to_string()),
            ("height", &name.height.to_string()),
        ],
    )
}

/// The canvases as the preferences keep them; `None` when they cannot be
/// read.
pub(crate) fn canvases(cx: &App) -> Option<CanvasSet> {
    let kept = cx.try_global::<UiServices>()?.preferences.canvas_set();
    Some(kept.ok()?.unwrap_or_else(CanvasSet::standard))
}

/// The scene the stage prepares, on the first canvas that is on.
pub(crate) fn preview_source(cx: &App) -> Option<ProjectorSource> {
    let set = canvases(cx)?;
    let canvas = set.enabled().next()?.id();
    Some(ProjectorSource::Preview(canvas))
}

/// The scene the stage prepares on `canvas`, on the first canvas in
/// Settings that is on and shows it.
pub(crate) fn preview_source_of(canvas: StudioCanvas, cx: &App) -> Option<ProjectorSource> {
    let set = canvases(cx)?;
    let shows = set
        .enabled()
        .find(|on| StudioCanvas::of_mode(on.settings().mode) == canvas)?;
    Some(ProjectorSource::Preview(shows.id()))
}

/// `scene`, on the first canvas that is on.
pub(crate) fn scene_source(scene: SceneId, cx: &App) -> Option<ProjectorSource> {
    let set = canvases(cx)?;
    let canvas = set.enabled().next()?.id();
    Some(ProjectorSource::Scene { scene, canvas })
}

/// The open projector of `source` on `screen`.
fn showing(source: ProjectorSource, screen: &ScreenKey, cx: &App) -> Option<Projector> {
    ProjectorHost::projectors(cx)
        .into_iter()
        .find(|open| open.source == source && &open.screen == screen)
}

/// The user picked `screen` for `source` in a menu: show it there, or
/// close it when it is shown there already.
pub(crate) fn toggle(source: ProjectorSource, screen: &ScreenKey, cx: &mut App) {
    if let Some(open) = showing(source, screen, cx) {
        ProjectorHost::close(cx, open.id);
        return;
    }
    // Before a scene is named: identifiers are per collection.
    check(cx);
    if project(source, screen, true, cx) {
        watch(cx);
    }
}

/// Open a projector of `source` on `screen`, with the keyboard when
/// `focus` says so, and say why when it does not open.
fn project(source: ProjectorSource, screen: &ScreenKey, focus: bool, cx: &mut App) -> bool {
    let Some(canvases) = canvases(cx) else {
        say(NotificationTone::Failure, Key::ProjectorNoCanvas, cx);
        return false;
    };
    let scenes = cx.global::<UiServices>().scenes.service.snapshot();
    cx.global_mut::<ProjectorHost>().takes_focus = focus;
    match ProjectorHost::open(cx, source, screen, &canvases, &scenes) {
        Ok(id) => {
            let shape = shape(source, screen, &canvases, cx);
            cx.global_mut::<ProjectorHost>().shapes.insert(id, shape);
            true
        }
        Err(error) => {
            say(NotificationTone::Failure, refusal(&error), cx);
            false
        }
    }
}

/// Whether the window of the projector `id` has the keyboard; one still
/// opening is about to take it.
fn has_focus(id: ProjectorId, cx: &mut App) -> bool {
    match cx.global::<ProjectorHost>().windows.get(&id).copied() {
        Some(Slot::Open(window)) => window.is_active(cx).unwrap_or(false),
        Some(Slot::Opening) => cx.global::<ProjectorHost>().takes_focus,
        None => false,
    }
}

/// What a projector of `source` on `screen` is made for now.
fn shape(
    source: ProjectorSource,
    screen: &ScreenKey,
    canvases: &CanvasSet,
    cx: &App,
) -> Option<Shape> {
    let screens = ProjectorHost::screens(cx);
    let bounds = screens.iter().find(|open| &open.key == screen)?.bounds;
    Some((bounds, canvases.get(source.canvas())?.settings().size))
}

/// Check the open projectors every [`WATCH_PERIOD`] until none is left.
fn watch(cx: &mut App) {
    let host = cx.global_mut::<ProjectorHost>();
    if std::mem::replace(&mut host.watching, true) {
        return;
    }
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(WATCH_PERIOD).await;
        let open = cx.update(|cx| {
            check(cx);
            let open = !ProjectorHost::projectors(cx).is_empty();
            cx.global_mut::<ProjectorHost>().watching = open;
            open
        });
        if !open {
            break;
        }
    })
    .detach();
}

/// Close the projectors that can no longer show what they show, and say
/// why; open again those whose display or canvas changed size.
pub(crate) fn check(cx: &mut App) {
    if !available(cx) || !cx.has_global::<UiServices>() {
        return;
    }
    let service = Arc::clone(&cx.global::<UiServices>().scenes.service);
    let opened = service.opened();
    let switched = cx
        .global_mut::<ProjectorHost>()
        .collection
        .replace(opened)
        .is_some_and(|former| former != opened);
    let open = ProjectorHost::projectors(cx);
    if open.is_empty() {
        cx.global_mut::<ProjectorHost>().shapes.clear();
        return;
    }
    let mut reasons = Vec::new();
    if switched {
        // Another scene may have the number of the one shown (ADR-0129).
        for projector in open.iter().filter(|open| open.source.scene().is_some()) {
            ProjectorHost::close(cx, projector.id);
            reasons.push(CloseReason::SceneGone);
        }
    }
    // While the canvases cannot be read, the projectors stay.
    if let Some(canvases) = canvases(cx) {
        let closed = ProjectorHost::reconcile(cx, &canvases, &service.snapshot());
        reasons.extend(closed.into_iter().map(|(_, reason)| reason));
        for projector in ProjectorHost::projectors(cx) {
            let now = shape(projector.source, &projector.screen, &canvases, cx);
            let made = cx
                .global::<ProjectorHost>()
                .shapes
                .get(&projector.id)
                .copied();
            if made.is_some_and(|made| made != now) {
                // It keeps the keyboard, and takes it from no other window.
                let focus = has_focus(projector.id, cx);
                project(projector.source, &projector.screen, focus, cx);
            }
        }
    }
    let left: Vec<_> = ProjectorHost::projectors(cx)
        .iter()
        .map(|open| open.id)
        .collect();
    cx.global_mut::<ProjectorHost>()
        .shapes
        .retain(|id, _| left.contains(id));
    for reason in reasons {
        say(NotificationTone::Info, closed_because(reason), cx);
    }
}

/// What the user reads when a projector closed for `reason`.
fn closed_because(reason: CloseReason) -> Key {
    match reason {
        CloseReason::ScreenGone => Key::ProjectorClosedDisplay,
        CloseReason::CanvasGone | CloseReason::CanvasDisabled => Key::ProjectorClosedCanvas,
        CloseReason::SceneGone => Key::ProjectorClosedScene,
    }
}

/// What the user reads when a projector did not open.
fn refusal(error: &OpenProjectorError) -> Key {
    match error {
        OpenProjectorError::Refused(ProjectorError::ScreenNotConnected) => Key::ProjectorNoDisplay,
        OpenProjectorError::Refused(
            ProjectorError::UnknownCanvas | ProjectorError::CanvasDisabled,
        ) => Key::ProjectorNoCanvas,
        OpenProjectorError::Refused(ProjectorError::UnknownScene) => Key::ProjectorNoScene,
        OpenProjectorError::Window(_) => Key::ProjectorNotOpened,
    }
}

/// Post the sentence of `key`.
pub(super) fn say(tone: NotificationTone, key: Key, cx: &mut App) {
    let said = text(key, locale::language(cx));
    notifications::post(Notification::new(tone, said), cx);
}
