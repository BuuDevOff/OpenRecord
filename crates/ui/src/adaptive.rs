//! The adaptive resource policy's steps in the window (ADR-0220,
//! ADR-0266).
//!
//! The policy runs off the UI thread, in the composition root's
//! [`AdaptiveService`](openrecord_application::services::adaptive_policy::AdaptiveService),
//! and leaves its steps on a board. Every [`PERIOD`] the window reads the
//! board: the preview level becomes the cap of the preview quality
//! ([`PreviewQuality::cap`]), which the preview stage and the studio's
//! Program view draw at, never the user's own choice; each step taken
//! since is told as a notification in the window's language. Without a
//! policy in the services nothing is read.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context};
use openrecord_application::services::adaptive_policy::{AdaptiveChange, PreviewLevel};

use crate::locale::{self, fill, text, Key, Language};
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::preview_quality::PreviewQuality;
use crate::services::UiServices;

/// How often the window reads the policy's board: twice for each reading
/// of the load, so a step shows within about half a second.
pub(crate) const PERIOD: Duration = Duration::from_millis(500);

/// Follow the policy of the [`UiServices`] for as long as the entity of
/// `cx` lives. Does nothing when the services run no policy.
pub(crate) fn follow<V: 'static>(cx: &mut Context<'_, V>) {
    let Some(service) = cx
        .try_global::<UiServices>()
        .and_then(|services| services.adaptive.clone())
    else {
        return;
    };
    let board = Arc::clone(service.board());
    cx.spawn(async move |this, cx| loop {
        cx.background_executor().timer(PERIOD).await;
        let level = board.preview_level();
        let steps = board.take();
        if this.update(cx, |_, cx| apply(level, &steps, cx)).is_err() {
            break;
        }
    })
    .detach();
}

/// Cap the preview at `level` and tell each of `steps`.
fn apply(level: PreviewLevel, steps: &[AdaptiveChange], cx: &mut App) {
    PreviewQuality::cap(PreviewQuality::for_level(level), cx);
    let language = locale::language(cx);
    for step in steps {
        notifications::post(notice(*step, language), cx);
    }
}

/// The notification that tells `step`, in `language`: a warning when it
/// lowers a recording, which only happens with the user's leave.
pub(crate) fn notice(step: AdaptiveChange, language: Language) -> Notification {
    match step {
        AdaptiveChange::Preview { to, .. } => {
            let key = match to {
                PreviewLevel::Full => Key::AdaptivePreviewFull,
                PreviewLevel::Reduced => Key::AdaptivePreviewReduced,
                PreviewLevel::Lowest => Key::AdaptivePreviewLowest,
            };
            Notification::new(NotificationTone::Info, text(key, language))
        }
        AdaptiveChange::StreamBitrate {
            to_percent,
            recording_shares,
            ..
        } => {
            let title = if to_percent >= 100 {
                text(Key::AdaptiveStreamFull, language).to_owned()
            } else {
                fill(
                    Key::AdaptiveStreamLowered,
                    language,
                    &[("percent", &to_percent.to_string())],
                )
            };
            let tone = if recording_shares && step.lowers() {
                NotificationTone::Warning
            } else {
                NotificationTone::Info
            };
            let notification = Notification::new(tone, title);
            if recording_shares {
                notification.with_body(text(Key::AdaptiveRecordingFollows, language))
            } else {
                notification
            }
        }
    }
}

/// Also the policy the Settings section's tests run.
#[cfg(test)]
#[path = "adaptive_tests.rs"]
pub(crate) mod tests;
