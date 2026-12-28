//! Another start of Open Record while this one runs (ADR-0314): the
//! window comes forward and the other start, told so, quits.
//!
//! The answer is given from the window's own thread, after the window was
//! brought forward: while that thread hangs nothing is answered, and the
//! other start goes on instead of leaving the user without a window. The
//! watch waits on the port, without polling.

use gpui::{App, Window};
use openrecord_application::ports::second_start::SecondStart;

use super::background;
use super::notifications::{self, Notification, NotificationTone};
use crate::locale::{language, text, Key};
use crate::services::UiServices;

/// Answer the starts the composition root's guard hears, in `window`, as
/// long as it is open. Does nothing without a guard.
pub(crate) fn watch(window: &mut Window, cx: &mut App) {
    let starts = cx
        .try_global::<UiServices>()
        .and_then(|services| services.startup.second_starts.as_ref()?.take());
    let Some(mut starts) = starts else { return };
    window
        .spawn(cx, async move |cx| {
            while let Some(start) = starts.next().await {
                if cx
                    .update(|window, cx| come_forward(start, window, cx))
                    .is_err()
                {
                    // The window is closed.
                    break;
                }
            }
        })
        .detach();
}

/// Bring `window` forward for `start`, then answer it. One that asked for
/// safe mode is told here how to get it: the application that runs cannot
/// turn into a safe start.
fn come_forward(start: SecondStart, window: &mut Window, cx: &mut App) {
    background::come_forward(window, cx);
    if start.asked_for_safe_mode() {
        let language = language(cx);
        notifications::post(
            Notification::new(
                NotificationTone::Info,
                text(Key::SafeModeAlreadyOpen, language),
            )
            .with_body(text(Key::SafeModeAlreadyOpenBody, language)),
            cx,
        );
    }
    start.answer();
}
