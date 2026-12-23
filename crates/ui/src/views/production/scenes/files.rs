//! Import and export of scene collections (ADR-0026, "Files").
//!
//! The system file dialogs pick the file; reading and writing it run on
//! the background executor. An import adds the file's scenes to the
//! collection as one undoable edit; an export writes the whole
//! collection. Paths are never logged.

use std::sync::Arc;

use gpui::Context;

use super::scene_list::plain_error;
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, text, Key, Language};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};

/// Name offered for an export.
const EXPORT_NAME: &str = "scenes.json";

impl ScenesRail {
    /// Ask for a file and add its scenes to the collection.
    pub(super) fn import(&mut self, cx: &mut Context<'_, Self>) {
        let files = Arc::clone(&self.scenes.files);
        if let Some(reason) = files.unavailable_reason() {
            self.notice = Some((Pane::Scenes, reason.into()));
            cx.notify();
            return;
        }
        let picked = pick_path(
            OpenRequest::file(text(Key::CollectionImportPrompt, current())),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.dialog_failed(Key::ScenesImportNoDialog, cx);
                    })
                    .ok();
                    return;
                }
            };
            let read = cx
                .background_executor()
                .spawn(async move { files.read(&path) })
                .await;
            this.update(cx, |rail, cx| match read {
                Ok(document) => {
                    rail.pane = Pane::Scenes;
                    let result = rail.service().import(&document);
                    if let Some(added) = rail.apply(result, cx) {
                        if let Some(first) = added.first() {
                            let result = rail.service().set_active(*first);
                            rail.apply(result, cx);
                        }
                    }
                }
                Err(error) => {
                    rail.notice = Some((
                        Pane::Scenes,
                        fill(
                            Key::ScenesImportFailed,
                            current(),
                            &[("reason", plain_error(&error.to_string(), current()))],
                        )
                        .into(),
                    ));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Ask where to write the collection, and write it there.
    pub(super) fn export(&mut self, cx: &mut Context<'_, Self>) {
        let files = Arc::clone(&self.scenes.files);
        if let Some(reason) = files.unavailable_reason() {
            self.notice = Some((Pane::Scenes, reason.into()));
            cx.notify();
            return;
        }
        // An empty folder lets the system dialog pick its own.
        let directory = files.suggested_directory().unwrap_or_default();
        let picked = pick_new_path(&directory, Some(EXPORT_NAME), cx);
        let document = self.service().document();
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Picked::Chosen(path) => path,
                Picked::Cancelled => return,
                Picked::Failed => {
                    this.update(cx, |rail, cx| {
                        rail.dialog_failed(Key::ScenesExportNoDialog, cx);
                    })
                    .ok();
                    return;
                }
            };
            let written = cx
                .background_executor()
                .spawn(async move { files.write(&path, &document) })
                .await;
            this.update(cx, |rail, cx| {
                rail.notice = written.err().map(|error| {
                    (
                        Pane::Scenes,
                        fill(
                            Key::ScenesExportFailed,
                            current(),
                            &[("reason", plain_error(&error.to_string(), current()))],
                        )
                        .into(),
                    )
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The system file dialog could not be shown (on Linux, a missing
    /// desktop portal, say). Its error is not repeated: it may hold a
    /// path.
    fn dialog_failed(&mut self, failure: Key, cx: &mut Context<'_, Self>) {
        self.notice = Some((Pane::Scenes, dialog_failure(failure, current()).into()));
        cx.notify();
    }
}

/// What the rail says, in `language`, when a file dialog could not be
/// shown: `failure` names which.
fn dialog_failure(failure: Key, language: Language) -> &'static str {
    text(failure, language)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_errors_lose_the_adapter_prefix() {
        assert_eq!(
            plain_error("adapter failure: the file is not JSON", Language::English),
            "the file is not JSON"
        );
        assert_eq!(
            plain_error("operation cancelled", Language::English),
            "operation cancelled"
        );
    }

    /// What no page knows of a file comes down to a French sentence, not
    /// to the adapter's English inside one.
    #[test]
    fn a_file_error_nobody_knows_is_still_said_in_french() {
        let error = "adapter failure: the file is not JSON";
        let said = fill(
            Key::ScenesImportFailed,
            Language::French,
            &[("reason", plain_error(error, Language::French))],
        );
        assert!(
            !said.contains("JSON") && !said.contains("adapter"),
            "{said}"
        );
    }

    #[test]
    fn a_dialog_that_did_not_open_is_said_plainly() {
        assert_eq!(
            dialog_failure(Key::ScenesImportNoDialog, Language::English),
            "Could not import scenes: the file dialog did not open."
        );
        assert_eq!(
            dialog_failure(Key::ScenesExportNoDialog, Language::French),
            "Impossible d’exporter les scènes\u{a0}: la boîte de dialogue des fichiers ne s’est \
             pas ouverte."
        );
    }
}
