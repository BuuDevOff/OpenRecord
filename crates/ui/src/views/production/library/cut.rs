//! Saving one part of a file of the Library tab (`TASK.md` 18.4b,
//! ADR-0390): the step, and what is said of it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::Context;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::remux::{RemuxError, Remuxed};
use openrecord_application::services::remux::RemuxFailure;

use super::model::{name_of, Allowed, Outcome};
use super::LibraryView;
use crate::locale::Language;
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;

/// What the library says of a cut of `path`, and the notification when it
/// did not happen.
fn cut_said(
    path: &Path,
    result: Result<Remuxed, RemuxFailure>,
    language: Language,
) -> (Outcome, Option<Notification>) {
    match result {
        Ok(cut) => {
            let name = name_of(&cut.output);
            (Outcome::PartSaved { name }, None)
        }
        Err(RemuxFailure::Remux(RemuxError::Cancelled)) => (Outcome::PartCancelled, None),
        Err(failure) => {
            let outcome = Outcome::PartNotSaved {
                name: name_of(path),
                failure: failure.to_string(),
            };
            let told = Notification::new(NotificationTone::Failure, outcome.say(language))
                .with_details(failure.to_string());
            (outcome, Some(told))
        }
    }
}

impl LibraryView {
    /// Whether a part of the file at `path` can be saved now; `None` when it
    /// is not a file to cut.
    pub(in crate::views) fn cut(&self, path: &Path) -> Option<Allowed> {
        self.model.cut(path)
    }

    /// Whether a part of `path` is being saved.
    pub(in crate::views) fn is_cutting(&self, path: &Path) -> bool {
        self.model.is_cutting(path)
    }

    /// Save the part of `path` between the two times as a new file.
    pub(in crate::views) fn save_part(
        &mut self,
        path: PathBuf,
        part: (Duration, Duration),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(remux) = cx.global::<UiServices>().media.remux.clone() else {
            return;
        };
        if !self.model.begin_cut(&path) {
            return;
        }
        let (canceller, token) = cancellation_pair();
        self.canceller = Some(canceller);
        cx.notify();
        let language = crate::locale::language(cx);
        cx.spawn(async move |this, cx| {
            let (message, told) = cx
                .background_executor()
                .spawn(async move {
                    let result = remux.cut(&path, part, &token);
                    cut_said(&path, result, language)
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(told) = told {
                    notifications::post(told, cx);
                }
                view.canceller = None;
                view.model.finish(message);
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }
}
