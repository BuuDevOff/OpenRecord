//! Saving one part of a file of the Library tab (`TASK.md` 18.4b,
//! ADR-0390, ADR-0405): the step, and what is said of it. When a part
//! cannot start on its exact frame, the one a keyframe starts is offered.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::Context;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::remux::edit::TallFrame;
use openrecord_application::ports::remux::{RemuxError, Remuxed};
use openrecord_application::services::remux::RemuxFailure;

use super::model::{name_of, Allowed, Outcome};
use super::LibraryView;
use crate::locale::Language;
use crate::native::notifications::{self, Notification, NotificationTone};
use crate::services::UiServices;

/// How a part is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::views) enum Keep {
    /// From the keyframe before its start: nothing is encoded.
    FromKeyframe,
    /// From its exact frame: what that needs is encoded again.
    Exactly,
    /// Every picture encoded again, cut to this frame: a vertical version
    /// (`TASK.md` 18.4c, ADR-0406).
    Tall(TallFrame),
}

/// A part that could not start on its exact frame, and can still be saved
/// from a keyframe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Offer {
    path: PathBuf,
    part: (Duration, Duration),
}

/// What the library says of a cut of `path`, and the notification when it
/// did not happen.
fn cut_said(
    path: &Path,
    result: Result<Remuxed, RemuxFailure>,
    keep: Keep,
    language: Language,
) -> (Outcome, Option<Notification>) {
    let tall = matches!(keep, Keep::Tall(_));
    match result {
        Ok(cut) => {
            let name = name_of(&cut.output);
            (Outcome::PartSaved { name, tall }, None)
        }
        Err(RemuxFailure::Remux(RemuxError::Cancelled)) => (Outcome::PartCancelled { tall }, None),
        Err(failure) => {
            let outcome = Outcome::PartNotSaved {
                name: name_of(path),
                failure: failure.to_string(),
                tall,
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

    /// Whether the pictures of a video can be encoded again here.
    pub(in crate::views) fn encodes_again(cx: &gpui::App) -> bool {
        cx.try_global::<UiServices>()
            .and_then(|services| services.media.remux.as_ref())
            .is_some_and(|remux| remux.edits())
    }

    /// The part of `path` that can be saved from a keyframe, after it could
    /// not be exactly.
    pub(in crate::views) fn offered(&self, path: &Path) -> Option<(Duration, Duration)> {
        let offer = self.offer.as_ref()?;
        (offer.path == path && self.model.cut(path).is_some()).then_some(offer.part)
    }

    /// Another part is chosen: the one offered no longer stands.
    pub(in crate::views) fn drop_offer(&mut self) {
        self.offer = None;
    }

    /// Save the part of `path` between the two times as a new file, as
    /// `keep` says.
    pub(in crate::views) fn save_part(
        &mut self,
        path: PathBuf,
        part: (Duration, Duration),
        keep: Keep,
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
        self.offer = None;
        cx.notify();
        let language = crate::locale::language(cx);
        cx.spawn(async move |this, cx| {
            let (message, told, offer) = cx
                .background_executor()
                .spawn(async move {
                    let result = match keep {
                        Keep::FromKeyframe => remux.cut(&path, part, &token),
                        Keep::Exactly => remux.cut_exact(&path, part, &token),
                        Keep::Tall(frame) => remux.tall(&path, part, frame, &token),
                    };
                    let offer = matches!(&result, Err(failure) if keep == Keep::Exactly
                        && failure.leaves_keyframes());
                    let (message, told) = cut_said(&path, result, keep, language);
                    (message, told, offer.then_some(Offer { path, part }))
                })
                .await;
            this.update(cx, |view, cx| {
                if let Some(told) = told {
                    notifications::post(told, cx);
                }
                view.canceller = None;
                view.offer = offer;
                view.model.finish(message);
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }
}
