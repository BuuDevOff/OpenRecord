//! Import and export of scene collections (ADR-0026, "Files").
//!
//! The system file dialogs pick the file; reading and writing it run on
//! the background executor. An import adds the file's scenes to the
//! collection as one undoable edit; an export writes the whole
//! collection. Paths are never logged.

use std::sync::Arc;

use gpui::Context;
use openrecord_application::errors::ApplicationError;
use openrecord_application::services::scene::sources_missing_files;

use super::scene_list::plain_error;
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, say, say_with, text, Key, Language};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};

/// Name offered for an export.
const EXPORT_NAME: &str = "scenes.json";

/// Most sources an import names; the others are counted.
const MOST_NAMED: usize = 4;

/// What an import says of the sources whose files this computer does not
/// have, and what to do; `None` when it has them all.
pub(super) fn missing_files(sources: &[String]) -> Option<String> {
    let names = sources[..sources.len().min(MOST_NAMED)].join(", ");
    let others = sources.len().saturating_sub(MOST_NAMED);
    match (sources.is_empty(), others) {
        (true, _) => None,
        (false, 0) => Some(say_with(Key::ScenesFilesMissing, &[("names", &names)])),
        (false, others) => Some(say_with(
            Key::ScenesFilesMissingMore,
            &[("names", &names), ("count", &others.to_string())],
        )),
    }
}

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
                .spawn(async move {
                    let document = files.read(&path)?;
                    let missing =
                        sources_missing_files(&document.collection, |file| files.is_there(file));
                    Ok::<_, ApplicationError>((document, missing))
                })
                .await;
            this.update(cx, |rail, cx| match read {
                Ok((document, missing)) => {
                    rail.pane = Pane::Scenes;
                    let result = rail.service().import(&document);
                    if let Some(added) = rail.apply(result, cx) {
                        if let Some(first) = added.first() {
                            let result = rail.service().set_active(*first);
                            rail.apply(result, cx);
                        }
                        let count = added.len().to_string();
                        let said = if added.len() == 1 {
                            say(Key::ScenesImportedOne).to_owned()
                        } else {
                            say_with(Key::ScenesImportedMany, &[("count", &count)])
                        };
                        rail.told = Some((Pane::Scenes, said.into()));
                        rail.notice =
                            missing_files(&missing).map(|said| (Pane::Scenes, said.into()));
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
            let file = path
                .file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned());
            let written = cx
                .background_executor()
                .spawn(async move { files.write(&path, &document) })
                .await;
            this.update(cx, |rail, cx| {
                rail.told = written.is_ok().then(|| {
                    let said = say_with(Key::ScenesExported, &[("file", &file)]);
                    (Pane::Scenes, said.into())
                });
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

    /// Who comes from OBS tries its scene collection first.
    #[test]
    fn a_scene_collection_of_obs_is_refused_with_what_to_do() {
        let error = "adapter failure: the file is a scene collection of OBS Studio, which Open \
                     Record cannot import; add your scenes and their sources here instead";
        let said = |language| {
            let reason = plain_error(error, language);
            fill(Key::ScenesImportFailed, language, &[("reason", reason)])
        };
        assert_eq!(
            said(Language::English),
            "Could not import scenes: the file is a scene collection of OBS Studio, which Open \
             Record cannot import; add your scenes and their sources here instead."
        );
        assert_eq!(
            said(Language::French),
            "Impossible d’importer les scènes\u{a0}: le fichier est une collection de scènes \
             d’OBS Studio, qu’Open Record ne sait pas importer\u{a0}; ajoutez plutôt vos scènes \
             et leurs sources ici."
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
