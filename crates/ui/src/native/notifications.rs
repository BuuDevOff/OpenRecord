//! In-app notifications for what happens in the background (`TASK.md`
//! 3.3, ADR-0206): a remux finished, a replay saved, a channel dropped.
//!
//! A channel that drops is noticed by [`super::stream_watch`].
//!
//! A notification shows for a while as a toast in the window's lower
//! right corner, and stays in the notification centre, which the bell of
//! the title bar opens, until the user dismisses it or clears the list.
//! The centre keeps the latest [`CAPACITY`]; the bell counts those not
//! seen yet. A notification with details (an error's) offers Copy
//! details, which puts them on the clipboard.
//!
//! The views post on the UI thread with [`post`]. Code on other threads,
//! such as the composition root's automatic remux, posts through a
//! [`NotificationInbox`], which wakes the centre as something is posted:
//! an inbox nobody posts to wakes nothing. [`Centre`] is pure, so its
//! rules are tested without a window. Nothing here logs what a
//! notification says.
//!
//! A notification of a [`BackgroundEvent`] is told outside the window
//! too while the window is not in front ([`super::system_notices`],
//! ADR-0247).

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, App, Context, Entity, EventEmitter, FocusHandle, Global, KeyDownEvent, Render,
    Role, SharedString, Stateful, Task, Window,
};

use openrecord_application::ports::streaming::StreamStatusPort;

use super::clipboard::copy_text;
use super::sound_notice::InputNews;
use super::system_notices::{BackgroundEvent, Outside, Told};
use super::title_notice::TitleNotSet;
use crate::components::{
    button, focus_ring, glass_panel, icon, icon_button, tooltip, ButtonKind, IconName,
};
use crate::locale::{self, fill, shortcut_label_in, text, Key};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{font_size, px, radius, spacing};

/// The most notifications the centre keeps; older ones are dropped.
pub(crate) const CAPACITY: usize = 50;
/// The most toasts shown at once, newest at the bottom.
pub(crate) const MAX_TOASTS: usize = 3;
/// How long a toast stays.
pub(crate) const TOAST_FOR: Duration = Duration::from_secs(6);
/// How long a toast for a failure stays: longer, to be read.
pub(crate) const FAILURE_TOAST_FOR: Duration = Duration::from_secs(12);
/// How often the window looks at what tells it nothing when it changes,
/// such as the events of the plugins (`super::plugin_watch`). The inbox is
/// not one of them: it wakes the centre.
pub(crate) const INBOX_PERIOD: Duration = Duration::from_millis(500);
/// The shortcut that opens and closes the notification centre, in GPUI
/// syntax: Ctrl+Shift+N (Cmd+Shift+N on macOS). The centre's button is
/// not a Tab stop of its own, so that the title bar keeps its one stop;
/// the shortcut is the keyboard's way in, and the panel's buttons are
/// Tab stops while it is open.
pub(crate) const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "cmd-shift-n"
} else {
    "ctrl-shift-n"
};
/// The longest details kept for Copy details, in bytes.
const MAX_DETAILS: usize = 4_096;

/// What kind of news a notification is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationTone {
    /// Something finished as asked: a replay saved, a remux done.
    Done,
    /// Something to know about.
    Info,
    /// Something that needs a look: a channel dropped.
    Warning,
    /// Something failed.
    Failure,
}

/// One notification: a sentence saying what happened, and what to do
/// when there is something to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// What happened, in one short sentence.
    pub title: SharedString,
    /// What to do, or more about it; shown under the title.
    pub body: Option<SharedString>,
    /// Its kind.
    pub tone: NotificationTone,
    /// Text Copy details puts on the clipboard, such as an error's whole
    /// message; no button without it.
    pub details: Option<String>,
    /// The background event it tells, which the system is told of too
    /// while the window is not in front; none for the others.
    pub outside: Option<BackgroundEvent>,
}

impl Notification {
    /// A notification saying `title`.
    pub fn new(tone: NotificationTone, title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            body: None,
            tone,
            details: None,
            outside: None,
        }
    }

    /// With `body` under the title.
    #[must_use]
    pub fn with_body(self, body: impl Into<SharedString>) -> Self {
        Self {
            body: Some(body.into()),
            ..self
        }
    }

    /// Telling `event`, so that the system is told of it too while the
    /// window is not in front, in the event's own words
    /// ([`BackgroundEvent::notice`]), never in this notification's.
    #[must_use]
    pub fn told_outside(self, event: BackgroundEvent) -> Self {
        Self {
            outside: Some(event),
            ..self
        }
    }

    /// With `details` to copy, cut to [`MAX_DETAILS`] bytes.
    #[must_use]
    pub fn with_details(self, details: impl Into<String>) -> Self {
        let mut details = details.into();
        if details.len() > MAX_DETAILS {
            let mut end = MAX_DETAILS;
            while !details.is_char_boundary(end) {
                end -= 1;
            }
            details.truncate(end);
        }
        Self {
            details: Some(details),
            ..self
        }
    }
}

/// A notification in the centre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Posted {
    /// Its number, unique for the run.
    pub id: u64,
    /// What it says.
    pub notification: Notification,
    /// When it was posted.
    pub at: Instant,
    /// Whether its toast is still to be shown (until it times out or is
    /// closed).
    pub toast: bool,
    /// Whether its details were copied, for the button's label.
    pub copied: bool,
}

impl Posted {
    /// When its toast goes.
    fn toast_until(&self) -> Instant {
        let stay = if self.notification.tone == NotificationTone::Failure {
            FAILURE_TOAST_FOR
        } else {
            TOAST_FOR
        };
        self.at + stay
    }
}

/// The notifications of the run, newest first. Pure: the time is given.
#[derive(Debug, Default)]
pub(crate) struct Centre {
    posted: VecDeque<Posted>,
    next: u64,
    unseen: usize,
}

impl Centre {
    /// Keep `notification`, posted at `now`, and show its toast. Returns
    /// its number.
    pub(crate) fn post(&mut self, notification: Notification, now: Instant) -> u64 {
        self.next += 1;
        self.posted.push_front(Posted {
            id: self.next,
            notification,
            at: now,
            toast: true,
            copied: false,
        });
        self.posted.truncate(CAPACITY);
        self.unseen = (self.unseen + 1).min(self.posted.len());
        self.next
    }

    /// Every notification kept, newest first.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Posted> {
        self.posted.iter()
    }

    /// How many were posted since the centre was last opened.
    pub(crate) fn unseen(&self) -> usize {
        self.unseen
    }

    /// The centre was opened: everything kept is seen.
    pub(crate) fn see_all(&mut self) {
        self.unseen = 0;
    }

    /// The toasts to show at `now`: at most [`MAX_TOASTS`], oldest first,
    /// so that the newest sits at the bottom.
    pub(crate) fn toasts(&self, now: Instant) -> Vec<&Posted> {
        let mut shown: Vec<&Posted> = self
            .posted
            .iter()
            .filter(|posted| posted.toast && now < posted.toast_until())
            .take(MAX_TOASTS)
            .collect();
        shown.reverse();
        shown
    }

    /// When the next toast shown at `now` goes, if one is shown.
    pub(crate) fn next_expiry(&self, now: Instant) -> Option<Instant> {
        self.toasts(now).iter().map(|p| p.toast_until()).min()
    }

    /// Close the toast of notification `id`; it stays in the centre.
    pub(crate) fn close_toast(&mut self, id: u64) {
        if let Some(posted) = self.posted.iter_mut().find(|p| p.id == id) {
            posted.toast = false;
        }
    }

    /// Remove notification `id`.
    pub(crate) fn dismiss(&mut self, id: u64) {
        self.posted.retain(|posted| posted.id != id);
        self.unseen = self.unseen.min(self.posted.len());
    }

    /// Remove every notification.
    pub(crate) fn clear(&mut self) {
        self.posted.clear();
        self.unseen = 0;
    }

    /// The details of notification `id`, marked as copied, if it has
    /// some.
    pub(crate) fn take_details(&mut self, id: u64) -> Option<String> {
        let posted = self.posted.iter_mut().find(|p| p.id == id)?;
        let details = posted.notification.details.clone()?;
        posted.copied = true;
        Some(details)
    }
}

/// Where code on other threads posts notifications; the centre takes them
/// on the UI thread. Cheap to share.
#[derive(Debug, Default)]
pub struct NotificationInbox {
    waiting: Mutex<Vec<Waiting>>,
    /// Whether something was posted since the window last looked, and
    /// what wakes the window that waits for it.
    wake: Mutex<Wake>,
    /// How many times the window looked in.
    #[cfg(test)]
    looks: std::sync::atomic::AtomicU64,
}

/// What tells the window that something was posted.
#[derive(Debug, Default)]
struct Wake {
    posted: bool,
    waker: Option<Waker>,
}

/// Over once something is posted to the inbox, at once if something was
/// since the last one was over. Many posts before a look are one wake.
struct Woken(Arc<NotificationInbox>);

impl Future for Woken {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        let mut wake = self.0.wake.lock().unwrap_or_else(PoisonError::into_inner);
        if wake.posted {
            wake.posted = false;
            wake.waker = None;
            return Poll::Ready(());
        }
        wake.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// What waits in the inbox.
#[derive(Debug, PartialEq, Eq)]
enum Waiting {
    /// A notification, as posted.
    Notification(Notification),
    /// An event, said in the window's language when it is taken.
    Event(BackgroundEvent),
    /// A channel whose title was not set, said the same way.
    Title(TitleNotSet),
    /// An input whose device is missing or back, said the same way.
    Input(InputNews),
}

impl NotificationInbox {
    /// Post `notification`; the window shows it at once. Never blocks on
    /// the UI.
    pub fn post(&self, notification: Notification) {
        self.push(Waiting::Notification(notification));
    }

    /// Post `event`, such as a recording the disk space guard stopped:
    /// the window shows it in its language at once, and
    /// tells the system too while it is not in front (ADR-0247). Never
    /// blocks on the UI.
    pub fn post_event(&self, event: BackgroundEvent) {
        self.push(Waiting::Event(event));
    }

    /// [`Self::post_event`], unless the same event waits already: several
    /// files of the settings may have one thing to say.
    pub fn post_event_once(&self, event: BackgroundEvent) {
        let waits = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&Waiting::Event(event));
        if !waits {
            self.post_event(event);
        }
    }

    /// Post that the title of a channel was not set (ADR-0348), as
    /// [`Self::post_event`] posts an event: the window names the channel,
    /// the system does not.
    pub fn post_title_not_set(&self, title: TitleNotSet) {
        self.push(Waiting::Title(title));
    }

    /// Post that the device of an input is missing, or back, while the
    /// user records or streams, as [`Self::post_event`] posts an event:
    /// the window names the input, the system does not.
    pub fn post_input_news(&self, news: InputNews) {
        self.push(Waiting::Input(news));
    }

    fn push(&self, waiting: Waiting) {
        let mut queue = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        // Bounded like the centre: a flood never grows memory.
        if queue.len() >= CAPACITY {
            queue.remove(0);
        }
        queue.push(waiting);
        drop(queue);
        let waker = {
            let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
            wake.posted = true;
            wake.waker.take()
        };
        // Woken outside the lock; a window that already knows is not.
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Everything posted since the last call, oldest first.
    fn take(&self) -> Vec<Waiting> {
        #[cfg(test)]
        self.looks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// How many times the window looked in.
    #[cfg(test)]
    pub(crate) fn looks(&self) -> u64 {
        self.looks.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The window's notifications: the centre, the toasts and whether the
/// centre's panel is open.
pub(crate) struct Notifications {
    centre: Centre,
    open: bool,
    /// The system notifications of background events (ADR-0247).
    outside: Outside,
    /// Redraws when the next toast goes.
    expiry: Option<Task<()>>,
    /// Empties the inbox as something is posted.
    _inbox: Option<Task<()>>,
    /// Reads the stream's statuses for channels that drop.
    stream_watch: Option<Task<()>>,
    /// Where the focus was when the panel opened, given back as it
    /// closes; none when it was on the notifications themselves.
    return_focus: Option<FocusHandle>,
    /// The centre's button, which takes the focus only from a click.
    pub(crate) bell: FocusHandle,
    /// The Tab stops: the panel's Close and Clear all, and each card's
    /// Copy details and Dismiss or Hide, by the card's place (toasts,
    /// then the panel's list). Made once, so that the views that keep
    /// the focus to themselves can be told about every one
    /// ([`Notifications::focus_stops`]).
    pub(crate) close_stop: FocusHandle,
    clear_stop: FocusHandle,
    toast_stops: Vec<CardStops>,
    card_stops: Vec<CardStops>,
}

/// A card's Tab stops: Copy details, then Dismiss or Hide.
#[derive(Clone)]
pub(crate) struct CardStops {
    pub copy: FocusHandle,
    pub close: FocusHandle,
}

/// The window's notifications, for [`post`].
struct NotificationsHandle(Entity<Notifications>);

impl Global for NotificationsHandle {}

impl Notifications {
    /// The notifications of a window, taking what other threads post to
    /// `inbox`, if any. Registered as the global [`post`] reaches.
    pub(crate) fn new(inbox: Option<Arc<NotificationInbox>>, cx: &mut Context<'_, Self>) -> Self {
        cx.set_global(NotificationsHandle(cx.entity()));
        let poll = inbox.map(|inbox| {
            cx.spawn(async move |this, cx| loop {
                // Asleep until something is posted, and awake at once for
                // what was posted before the window: nothing is polled.
                Woken(Arc::clone(&inbox)).await;
                let waiting = inbox.take();
                if waiting.is_empty() {
                    continue;
                }
                let alive = this.update(cx, |notifications, cx| {
                    let language = locale::language(cx);
                    for waiting in waiting {
                        let notification = match waiting {
                            Waiting::Notification(notification) => notification,
                            Waiting::Event(event) => event.notification(language),
                            Waiting::Title(title) => title.notification(language),
                            Waiting::Input(news) => news.notification(language),
                        };
                        notifications.add(notification, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            })
        });
        let stop = || cx.focus_handle().tab_stop(true);
        let card = || CardStops {
            copy: stop(),
            close: stop(),
        };
        Self {
            centre: Centre::default(),
            open: false,
            outside: Outside::default(),
            expiry: None,
            _inbox: poll,
            stream_watch: None,
            return_focus: None,
            bell: cx.focus_handle(),
            close_stop: stop(),
            clear_stop: stop(),
            toast_stops: (0..MAX_TOASTS).map(|_| card()).collect(),
            card_stops: (0..CAPACITY).map(|_| card()).collect(),
        }
    }

    /// The window's notifications, over the inbox, the stream status,
    /// the plugin catalog's events and the system notifier of the
    /// [`UiServices`] the composition root set, when it set them, with
    /// the user's switch for system notifications as saved.
    pub(crate) fn from_services(cx: &mut Context<'_, Self>) -> Self {
        let services = cx.try_global::<UiServices>();
        let inbox = services.and_then(|services| services.notifications.clone());
        let stream = services.map(|services| Arc::clone(&services.stream_status));
        let plugins = services.and_then(|services| services.plugins.clone());
        let outside = services.map(|services| {
            // Read once, at the window's start; the switch keeps it since.
            let enabled = services.preferences.system_notifications().unwrap_or(true);
            Outside::new(services.system_notifier.clone(), enabled)
        });
        let mut notifications = Self::new(inbox, cx);
        if let Some(outside) = outside {
            notifications.outside = outside;
        }
        if let Some(stream) = stream {
            notifications.watch_stream(stream, cx);
        }
        // Ends with the notifications (ADR-0256).
        if let Some(plugins) = plugins {
            super::plugin_watch::watch(plugins, cx).detach();
        }
        notifications
    }

    /// Tell the system of background events through `outside` from now
    /// on.
    #[cfg(test)]
    pub(crate) fn set_outside(&mut self, outside: Outside) {
        self.outside = outside;
    }

    /// The window came to the front or went from it.
    pub(crate) fn set_in_front(&mut self, in_front: bool) {
        self.outside.set_in_front(in_front);
    }

    /// Follow whether `window` is in front: what is told to the system
    /// while it is not is withdrawn from there when it comes back.
    pub(crate) fn follow_window(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.set_in_front(window.is_window_active());
        cx.observe_window_activation(window, |notifications, window, _| {
            notifications.set_in_front(window.is_window_active());
        })
        .detach();
    }

    /// Whether a system notifier stands behind the window, then whether
    /// the user's switch is on.
    pub(crate) fn system_notices(&self) -> (bool, bool) {
        (self.outside.available(), self.outside.enabled())
    }

    /// Turn system notifications on or off for the rest of the run; the
    /// caller saves the choice.
    pub(crate) fn set_system_notices(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        self.outside.set_enabled(on);
        cx.notify();
    }

    /// Post a notification when a channel of `stream` drops, whichever
    /// tab is shown (ADR-0206).
    pub(crate) fn watch_stream(
        &mut self,
        stream: Arc<dyn StreamStatusPort>,
        cx: &mut Context<'_, Self>,
    ) {
        self.stream_watch = Some(super::stream_watch::watch(stream, cx));
    }

    /// The Tab stops of the panel and the toasts, for a view that takes
    /// the focus back when it is elsewhere. A stop that is no longer
    /// drawn lets the focus go ([`Notifications::release_hidden_focus`]),
    /// so that such a view takes it back.
    pub(crate) fn focus_stops(&self) -> impl Iterator<Item = FocusHandle> + '_ {
        [&self.close_stop, &self.clear_stop]
            .into_iter()
            .chain(
                self.toast_stops
                    .iter()
                    .chain(&self.card_stops)
                    .flat_map(|stops| [&stops.copy, &stops.close]),
            )
            .cloned()
    }

    /// The notifications kept.
    #[cfg(test)]
    pub(crate) fn centre(&self) -> &Centre {
        &self.centre
    }

    /// The titles of the notifications kept.
    #[cfg(test)]
    pub(crate) fn titles(&self) -> Vec<String> {
        self.centre
            .all()
            .map(|posted| posted.notification.title.to_string())
            .collect()
    }

    /// Whether the centre's panel is open.
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Show `notification`, and tell the system of its event while the
    /// window is not in front.
    pub(crate) fn add(&mut self, notification: Notification, cx: &mut Context<'_, Self>) -> u64 {
        if let Some(event) = notification.outside {
            cx.emit(event);
            let told = self.outside.tell(event, locale::language(cx));
            if told == Told::Posted {
                tracing::debug!(topic = event.topic().tag(), "background event told outside");
            }
        }
        let id = self
            .centre
            .post(notification, cx.background_executor().now());
        if self.open {
            self.centre.see_all();
        }
        self.schedule_expiry(cx);
        cx.notify();
        id
    }

    /// Open or close the centre's panel; opening it sees everything and
    /// takes the focus to its Close, so that the keyboard is in it.
    pub(crate) fn toggle(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open {
            self.close(window, cx);
            return;
        }
        self.open = true;
        self.centre.see_all();
        self.return_focus = window
            .focused(cx)
            .filter(|focus| *focus != self.bell && !self.focus_stops().any(|own| own == *focus));
        self.close_stop.focus(window, cx);
        cx.notify();
    }

    /// Close the centre's panel and give the focus back to where it was
    /// when it opened; let it go when that was the notifications.
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open {
            self.open = false;
            match self.return_focus.take() {
                Some(focus) => focus.focus(window, cx),
                None => window.blur(cx),
            }
            cx.notify();
        }
    }

    /// Let the focus go when it is on a stop this draw leaves out (a
    /// toast that went or was hidden, a card that was dismissed): a view
    /// that keeps the focus to itself, told about every stop, would not
    /// take it back from one, and its shortcuts would stop. `toasts` is
    /// the number of toasts drawn.
    fn release_hidden_focus(
        &mut self,
        toasts: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let cards = self.centre.all().count();
        let shown = |at: usize, of: usize, stops: &CardStops| {
            at < of || !(stops.copy.is_focused(window) || stops.close.is_focused(window))
        };
        let toasts_shown = self
            .toast_stops
            .iter()
            .enumerate()
            .all(|(at, stops)| shown(at, toasts, stops));
        let panel = if self.open { cards } else { 0 };
        let cards_shown = self
            .card_stops
            .iter()
            .enumerate()
            .all(|(at, stops)| shown(at, panel, stops));
        let header_shown = self.open
            || !(self.close_stop.is_focused(window) || self.clear_stop.is_focused(window));
        let clear_shown = cards > 0 || !self.clear_stop.is_focused(window);
        if toasts_shown && cards_shown && header_shown && clear_shown {
            return;
        }
        if self.open {
            // A card went from the open panel: its Close keeps the focus.
            let close = self.close_stop.clone();
            window.defer(cx, move |window, cx| close.focus(window, cx));
        } else {
            window.defer(cx, Window::blur);
        }
    }

    /// Remove notification `id`; the focus goes to the panel's Close.
    pub(crate) fn dismiss(&mut self, id: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.centre.dismiss(id);
        self.close_stop.focus(window, cx);
        cx.notify();
    }

    /// Remove every notification; the focus goes to the panel's Close.
    pub(crate) fn clear(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.centre.clear();
        self.close_stop.focus(window, cx);
        cx.notify();
    }

    /// Close the toast of `id`.
    pub(crate) fn close_toast(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        self.centre.close_toast(id);
        cx.notify();
    }

    /// Put the details of `id` on the clipboard.
    pub(crate) fn copy_details(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        if let Some(details) = self.centre.take_details(id) {
            copy_text(details, cx);
            cx.notify();
        }
    }

    /// Redraw when the next toast goes, so that it leaves on time.
    fn schedule_expiry(&mut self, cx: &mut Context<'_, Self>) {
        let now = cx.background_executor().now();
        let Some(until) = self.centre.next_expiry(now) else {
            self.expiry = None;
            return;
        };
        let wait = until.saturating_duration_since(now) + Duration::from_millis(50);
        self.expiry = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |notifications, cx| {
                notifications.schedule_expiry(cx);
                cx.notify();
            });
        }));
    }
}

/// Each background event the window is told, once its notification is
/// shown: a view that lists files reads them again.
impl EventEmitter<BackgroundEvent> for Notifications {}

/// The window's notifications, once they exist: what a view follows for
/// the events told there.
pub(crate) fn of_window(cx: &App) -> Option<Entity<Notifications>> {
    cx.try_global::<NotificationsHandle>()
        .map(|handle| handle.0.clone())
}

/// Show `notification` in the window's toasts and centre. Does nothing
/// before the window's notifications exist, as in tests of a view alone.
pub(crate) fn post(notification: Notification, cx: &mut App) {
    let Some(handle) = cx.try_global::<NotificationsHandle>() else {
        return;
    };
    let entity = handle.0.clone();
    entity.update(cx, |notifications, cx| {
        notifications.add(notification, cx);
    });
}

/// What the window's notifications say, newest first.
#[cfg(test)]
pub(crate) fn said(cx: &App) -> Vec<String> {
    let title = |posted: &Posted| posted.notification.title.to_string();
    cx.try_global::<NotificationsHandle>()
        .map_or_default(|handle| handle.0.read(cx).centre.all().map(title).collect())
}

/// Whether the window's notifications can tell the system, then whether
/// the user's switch is on; `None` before they exist.
pub(crate) fn system_notices(cx: &App) -> Option<(bool, bool)> {
    let handle = cx.try_global::<NotificationsHandle>()?;
    Some(handle.0.read(cx).system_notices())
}

/// Turn the system notifications of the window's notifications on or
/// off. Does nothing before they exist.
pub(crate) fn set_system_notices(on: bool, cx: &mut App) {
    let Some(handle) = cx.try_global::<NotificationsHandle>() else {
        return;
    };
    let entity = handle.0.clone();
    entity.update(cx, |notifications, cx| {
        notifications.set_system_notices(on, cx);
    });
}

/// The centre's button for the title bar: a bell-like Info icon with the
/// count of notifications not seen yet, which opens and closes the
/// centre.
pub(crate) fn centre_button(
    notifications: &Entity<Notifications>,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let state = notifications.read(cx);
    let (unseen, open, bell) = (state.centre.unseen(), state.open, state.bell.clone());
    let language = locale::language(cx);
    let label: SharedString = match unseen {
        0 => text(Key::NoticeCentre, language).into(),
        1 => text(Key::NoticeCentreOneNew, language).into(),
        n => fill(
            Key::NoticeCentreManyNew,
            language,
            &[("count", &n.to_string())],
        )
        .into(),
    };
    let description: SharedString = fill(
        Key::NoticeCentreOpens,
        language,
        &[("keys", &shortcut_label_in(SHORTCUT, language))],
    )
    .into();
    // The name, with the shortcut that does the same.
    let hint = format!("{label} ({})", shortcut_label_in(SHORTCUT, language));
    let entity = notifications.clone();
    let button = reachable(
        icon_button("notifications", IconName::Info, open, palette)
            .aria_label(label)
            .aria_description(description)
            .debug_selector(|| "notifications".to_owned())
            .occlude(),
        &bell,
        palette,
        window,
    )
    .on_click(move |_, window, cx| {
        entity.update(cx, |notifications, cx| notifications.toggle(window, cx));
    });
    // The open centre starts where the tooltip would be, with its own
    // buttons, and says its name itself.
    let button = if open {
        button
    } else {
        tooltip(
            button,
            "notifications-tooltip",
            hint,
            &bell,
            palette,
            window,
            cx,
        )
    };
    div()
        .relative()
        .flex_none()
        .child(button)
        .when(unseen > 0, |this| {
            this.child(
                div()
                    .absolute()
                    .top(px(-2.0))
                    .right(px(-2.0))
                    .min_w(px(14.0))
                    .h(px(14.0))
                    .px(px(3.0))
                    .rounded_full()
                    .bg(palette.shared.accent)
                    .text_color(palette.shared.on_accent)
                    .text_size(px(font_size::CAPTION))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if unseen > 9 {
                        SharedString::from("9+")
                    } else {
                        SharedString::from(unseen.to_string())
                    }),
            )
        })
}

/// Open or close the centre of `notifications` when `event` is
/// [`SHORTCUT`]. Returns whether it was. Called by the window's root view.
pub(crate) fn on_shortcut(
    notifications: &Entity<Notifications>,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Ok(wanted) = gpui::Keystroke::parse(SHORTCUT) else {
        return false;
    };
    let keystroke = &event.keystroke;
    if keystroke.modifiers != wanted.modifiers || !keystroke.key.eq_ignore_ascii_case(&wanted.key) {
        return false;
    }
    notifications.update(cx, |notifications, cx| notifications.toggle(window, cx));
    true
}

/// Move the focus on with Tab and back with Shift+Tab, as the tab bar
/// does: the notifications sit outside the views that move it.
fn tab_moves(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let keystroke = &event.keystroke;
    let modifiers = keystroke.modifiers;
    if keystroke.key == "tab" && !(modifiers.control || modifiers.alt || modifiers.platform) {
        cx.stop_propagation();
        if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    }
}

/// `element` as a Tab stop on `focus`, ringed while the keyboard is on
/// it.
pub(crate) fn reachable(
    element: Stateful<gpui::Div>,
    focus: &FocusHandle,
    palette: &Palette,
    window: &Window,
) -> Stateful<gpui::Div> {
    let element = element.relative().track_focus(focus).on_key_down(tab_moves);
    if focus.is_focused(window) && window.last_input_was_keyboard() {
        element.child(focus_ring(radius::SM, 1.0, palette))
    } else {
        element
    }
}

fn tone_icon(tone: NotificationTone) -> IconName {
    match tone {
        NotificationTone::Done => IconName::Check,
        NotificationTone::Info => IconName::Info,
        NotificationTone::Warning | NotificationTone::Failure => IconName::Warning,
    }
}

/// One notification as a card: its icon, title, body and actions.
fn card(
    posted: &Posted,
    toast: bool,
    stops: &CardStops,
    palette: &Palette,
    window: &Window,
    cx: &mut Context<'_, Notifications>,
) -> impl IntoElement {
    let id = posted.id;
    let tone = posted.notification.tone;
    let tint = match tone {
        NotificationTone::Done | NotificationTone::Info => palette.accent_text,
        NotificationTone::Warning => palette.shared.meter_warn,
        NotificationTone::Failure => palette.error_text,
    };
    let language = locale::language(cx);
    let close_label = if toast {
        Key::NoticeHide
    } else {
        Key::NoticeDismiss
    };
    let close = reachable(
        icon_button(
            (if toast { "toast-close" } else { "note-dismiss" }, id),
            IconName::Close,
            false,
            palette,
        )
        .aria_label(text(close_label, language))
        .debug_selector(move || if toast { "toast-close" } else { "note-dismiss" }.to_owned()),
        &stops.close,
        palette,
        window,
    )
    .on_click(cx.listener(move |this, _, window, cx| {
        if toast {
            this.close_toast(id, cx);
        } else {
            this.dismiss(id, window, cx);
        }
    }));
    let copy = posted.notification.details.as_ref().map(|_| {
        let label = if posted.copied {
            Key::NoticeCopied
        } else {
            Key::NoticeCopyDetails
        };
        reachable(
            button(
                (if toast { "toast-copy" } else { "note-copy" }, id),
                text(label, language),
                ButtonKind::Quiet,
                false,
                palette,
            )
            .debug_selector(move || if toast { "toast-copy" } else { "note-copy" }.to_owned()),
            &stops.copy,
            palette,
            window,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.copy_details(id, cx)))
    });
    div()
        .id((if toast { "toast" } else { "note" }, id))
        .role(Role::Group)
        .flex()
        .gap(px(spacing::S))
        .items_start()
        .p(px(spacing::S))
        .rounded(px(radius::MD))
        .bg(palette.panel_strong)
        .border_1()
        .border_color(palette.border)
        .child(div().pt(px(2.0)).child(icon(tone_icon(tone), 16.0, tint)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_color(palette.text)
                        .child(posted.notification.title.clone()),
                )
                .children(posted.notification.body.clone().map(|body| {
                    div()
                        .text_size(px(font_size::CAPTION))
                        .text_color(palette.text_muted)
                        .child(body)
                }))
                .children(copy),
        )
        .child(close)
}

impl Notifications {
    /// The centre's panel: its header with Clear all and Close, then
    /// every notification kept, newest first.
    fn panel(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<gpui::Div> {
        let posted: Vec<Posted> = self.centre.all().cloned().collect();
        let mut cards = Vec::with_capacity(posted.len());
        for (posted, stops) in posted.iter().zip(self.card_stops.clone()) {
            let card = card(posted, false, &stops, palette, window, cx);
            cards.push(card.into_any_element());
        }
        let empty = cards.is_empty();
        let language = locale::language(cx);
        let title = text(Key::NoticeCentre, language);
        glass_panel(palette)
            .id("notification-centre")
            .debug_selector(|| "notification-centre".to_owned())
            .role(Role::Dialog)
            .aria_label(title)
            .occlude()
            // Escape anywhere in the panel closes it.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                    cx.stop_propagation();
                }
            }))
            .absolute()
            .top(px(spacing::S))
            .right(px(spacing::L))
            .w(px(360.0))
            .max_h(px(480.0))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(font_size::TITLE)).child(title))
                    .child(
                        div()
                            .flex()
                            .gap(px(spacing::XS))
                            .when(!empty, |this| {
                                this.child(
                                    reachable(
                                        button(
                                            "notifications-clear",
                                            text(Key::NoticeClearAll, language),
                                            ButtonKind::Quiet,
                                            false,
                                            palette,
                                        ),
                                        &self.clear_stop,
                                        palette,
                                        window,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.clear(window, cx);
                                        },
                                    )),
                                )
                            })
                            .child(
                                reachable(
                                    icon_button(
                                        "notifications-close",
                                        IconName::Close,
                                        false,
                                        palette,
                                    )
                                    .aria_label(text(Key::NoticeCentreClose, language))
                                    .debug_selector(|| "notifications-close".to_owned()),
                                    &self.close_stop,
                                    palette,
                                    window,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.close(window, cx);
                                    },
                                )),
                            ),
                    ),
            )
            .when(empty, |this| {
                this.child(
                    div()
                        .text_color(palette.text_muted)
                        .child(text(Key::NoticeCentreEmpty, language)),
                )
            })
            .children(cards)
    }
}

impl Render for Notifications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = cx.try_global::<Appearance>().map_or_else(
            || crate::theme::ThemeSettings::default().palette(),
            |appearance| appearance.settings.palette(),
        );
        // The executor's clock: the test clock in tests.
        let now = cx.background_executor().now();
        // Toasts give way to the open centre, which lists them.
        let toasts: Vec<Posted> = if self.open {
            Vec::new()
        } else {
            self.centre.toasts(now).into_iter().cloned().collect()
        };
        self.release_hidden_focus(toasts.len(), window, cx);
        let mut toast_cards = Vec::with_capacity(toasts.len());
        for (posted, stops) in toasts.iter().zip(self.toast_stops.clone()) {
            let card = card(posted, true, &stops, &palette, window, cx);
            toast_cards.push(card.into_any_element());
        }
        let panel = self.open.then(|| self.panel(&palette, window, cx));
        div()
            .absolute()
            .inset_0()
            .children(panel)
            .when(!toast_cards.is_empty(), |this| {
                this.child(
                    div()
                        .id("toasts")
                        .debug_selector(|| "toasts".to_owned())
                        .role(Role::Status)
                        .absolute()
                        .bottom(px(spacing::L))
                        .right(px(spacing::L))
                        .w(px(340.0))
                        .flex()
                        .flex_col()
                        .gap(px(spacing::S))
                        .occlude()
                        .children(toast_cards),
                )
            })
    }
}

#[cfg(test)]
#[path = "notifications_tests.rs"]
mod tests;
