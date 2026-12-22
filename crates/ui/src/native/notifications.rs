//! In-app notifications for what happens in the background (`TASK.md`
//! 3.3, ADR-0206): a remux finished, a replay saved, a channel dropped.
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
//! [`NotificationInbox`], which the centre empties every
//! [`INBOX_PERIOD`]. [`Centre`] is pure, so its rules are tested without
//! a window. Nothing here logs what a notification says.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gpui::{
    div, prelude::*, App, Context, Entity, Global, Render, Role, SharedString, Task, Window,
};

use super::clipboard::copy_text;
use crate::components::{button, glass_panel, icon, icon_button, ButtonKind, IconName};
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
/// How often the centre takes what other threads posted.
pub(crate) const INBOX_PERIOD: Duration = Duration::from_millis(500);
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
}

impl Notification {
    /// A notification saying `title`.
    pub fn new(tone: NotificationTone, title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            body: None,
            tone,
            details: None,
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
    waiting: Mutex<Vec<Notification>>,
}

impl NotificationInbox {
    /// Post `notification`; the window shows it within [`INBOX_PERIOD`].
    /// Never blocks on the UI.
    pub fn post(&self, notification: Notification) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        // Bounded like the centre: a flood never grows memory.
        if waiting.len() >= CAPACITY {
            waiting.remove(0);
        }
        waiting.push(notification);
    }

    /// Everything posted since the last call, oldest first.
    fn take(&self) -> Vec<Notification> {
        std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// The window's notifications: the centre, the toasts and whether the
/// centre's panel is open.
pub(crate) struct Notifications {
    centre: Centre,
    open: bool,
    /// Redraws when the next toast goes.
    expiry: Option<Task<()>>,
    /// Empties the inbox now and then.
    _inbox: Option<Task<()>>,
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
                cx.background_executor().timer(INBOX_PERIOD).await;
                let waiting = inbox.take();
                if waiting.is_empty() {
                    continue;
                }
                let alive = this.update(cx, |notifications, cx| {
                    for notification in waiting {
                        notifications.add(notification, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            })
        });
        Self {
            centre: Centre::default(),
            open: false,
            expiry: None,
            _inbox: poll,
        }
    }

    /// The notifications kept.
    #[cfg(test)]
    pub(crate) fn centre(&self) -> &Centre {
        &self.centre
    }

    /// Whether the centre's panel is open.
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Show `notification`.
    pub(crate) fn add(&mut self, notification: Notification, cx: &mut Context<'_, Self>) -> u64 {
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

    /// Open or close the centre's panel; opening it sees everything.
    pub(crate) fn toggle(&mut self, cx: &mut Context<'_, Self>) {
        self.open = !self.open;
        if self.open {
            self.centre.see_all();
        }
        cx.notify();
    }

    /// Close the centre's panel.
    pub(crate) fn close(&mut self, cx: &mut Context<'_, Self>) {
        if self.open {
            self.open = false;
            cx.notify();
        }
    }

    /// Remove notification `id`.
    pub(crate) fn dismiss(&mut self, id: u64, cx: &mut Context<'_, Self>) {
        self.centre.dismiss(id);
        cx.notify();
    }

    /// Remove every notification.
    pub(crate) fn clear(&mut self, cx: &mut Context<'_, Self>) {
        self.centre.clear();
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

/// The centre's button for the title bar: a bell-like Info icon with the
/// count of notifications not seen yet, which opens and closes the
/// centre.
pub(crate) fn centre_button(
    notifications: &Entity<Notifications>,
    palette: &Palette,
    cx: &App,
) -> impl IntoElement {
    let state = notifications.read(cx);
    let unseen = state.centre.unseen();
    let label: SharedString = match unseen {
        0 => "Notifications".into(),
        1 => "Notifications, 1 new".into(),
        n => format!("Notifications, {n} new").into(),
    };
    let entity = notifications.clone();
    div()
        .relative()
        .flex_none()
        .child(
            icon_button("notifications", IconName::Info, state.open, palette)
                .aria_label(label)
                .debug_selector(|| "notifications".to_owned())
                .occlude()
                .on_click(move |_, _, cx| entity.update(cx, Notifications::toggle)),
        )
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
    palette: &Palette,
    cx: &mut Context<'_, Notifications>,
) -> impl IntoElement {
    let id = posted.id;
    let tone = posted.notification.tone;
    let tint = match tone {
        NotificationTone::Done | NotificationTone::Info => palette.accent_text,
        NotificationTone::Warning => palette.shared.meter_warn,
        NotificationTone::Failure => palette.error_text,
    };
    let close_label: SharedString = if toast { "Hide" } else { "Dismiss" }.into();
    let close = icon_button(
        (if toast { "toast-close" } else { "note-dismiss" }, id),
        IconName::Close,
        false,
        palette,
    )
    .aria_label(close_label)
    .debug_selector(move || if toast { "toast-close" } else { "note-dismiss" }.to_owned())
    .on_click(cx.listener(move |this, _, _, cx| {
        if toast {
            this.close_toast(id, cx);
        } else {
            this.dismiss(id, cx);
        }
    }));
    let copy = posted.notification.details.as_ref().map(|_| {
        let label = if posted.copied {
            "Copied"
        } else {
            "Copy details"
        };
        button(
            (if toast { "toast-copy" } else { "note-copy" }, id),
            label,
            ButtonKind::Quiet,
            false,
            palette,
        )
        .debug_selector(move || if toast { "toast-copy" } else { "note-copy" }.to_owned())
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

impl Render for Notifications {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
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
        let toast_cards: Vec<_> = toasts
            .iter()
            .map(|posted| card(posted, true, &palette, cx).into_any_element())
            .collect();
        let panel = self.open.then(|| {
            let posted: Vec<Posted> = self.centre.all().cloned().collect();
            let cards: Vec<_> = posted
                .iter()
                .map(|posted| card(posted, false, &palette, cx).into_any_element())
                .collect();
            let empty = cards.is_empty();
            glass_panel(&palette)
                .id("notification-centre")
                .debug_selector(|| "notification-centre".to_owned())
                .role(Role::Dialog)
                .aria_label("Notifications")
                .occlude()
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
                        .child(div().text_size(px(font_size::TITLE)).child("Notifications"))
                        .child(
                            div()
                                .flex()
                                .gap(px(spacing::XS))
                                .when(!empty, |this| {
                                    this.child(
                                        button(
                                            "notifications-clear",
                                            "Clear all",
                                            ButtonKind::Quiet,
                                            false,
                                            &palette,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| this.clear(cx))),
                                    )
                                })
                                .child(
                                    icon_button(
                                        "notifications-close",
                                        IconName::Close,
                                        false,
                                        &palette,
                                    )
                                    .aria_label("Close notifications")
                                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                                ),
                        ),
                )
                .when(empty, |this| {
                    this.child(
                        div()
                            .text_color(palette.text_muted)
                            .child("Nothing new. What happens in the background shows here."),
                    )
                })
                .children(cards)
        });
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
