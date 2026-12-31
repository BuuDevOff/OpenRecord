//! Import and export of scene collections (ADR-0026, "Files").
//!
//! The system file dialogs pick the file; reading and writing it run on
//! the background executor. An import adds the file's scenes to the
//! collection as one undoable edit; an export writes the whole
//! collection. Paths are never logged.

use std::sync::Arc;

use gpui::Context;
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scene_import::{ImportLoss, ImportNote};
use openrecord_application::services::scene::sources_missing_files;

use super::scene_list::plain_error;
use super::{Pane, ScenesRail};
use crate::locale::{current, fill, say, say_with, text, Key, Language};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};
use crate::views::import_report;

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

/// What an import leaves the user to do: what of another program's scenes
/// was not brought, then the files this computer does not have. `None` when
/// all of it is there.
pub(super) fn left_to_do(
    notes: &[ImportNote],
    missing: &[String],
    language: Language,
) -> Option<String> {
    let mut said = Vec::new();
    for loss in ImportLoss::ALL {
        let names: Vec<&str> = notes
            .iter()
            .filter(|note| note.loss == loss)
            .map(|note| note.name.as_str())
            .collect();
        if names.is_empty() {
            continue;
        }
        let mut list = names[..names.len().min(MOST_NAMED)].join(", ");
        if names.len() > MOST_NAMED {
            let others = (names.len() - MOST_NAMED).to_string();
            let more = [("names", list.as_str()), ("count", others.as_str())];
            list = fill(Key::ScenesImportMore, language, &more);
        }
        let key = match loss {
            ImportLoss::Target => Key::ScenesImportTarget,
            ImportLoss::Content => Key::ScenesImportContent,
            ImportLoss::Sound => Key::ScenesImportSound,
            ImportLoss::Unknown => Key::ScenesImportUnknown,
            ImportLoss::Filters => Key::ScenesImportFilters,
            ImportLoss::Look => Key::ScenesImportLook,
        };
        said.push(fill(key, language, &[("names", &list)]));
    }
    said.extend(missing_files(missing));
    (!said.is_empty()).then(|| said.join(" "))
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
                    let read = files.read_import(&path)?;
                    let missing = sources_missing_files(&read.document.collection, |file| {
                        files.is_there(file)
                    });
                    Ok::<_, ApplicationError>((read, missing))
                })
                .await;
            this.update(cx, |rail, cx| match read {
                Ok((read, missing)) => {
                    rail.pane = Pane::Scenes;
                    let result = rail.service().import(&read.document);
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
                        rail.notice = left_to_do(&read.notes, &missing, current())
                            .map(|said| (Pane::Scenes, said.into()));
                        import_report::show(read.lines, cx);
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

    #[test]
    fn an_import_says_once_what_is_left_to_do_and_to_which_sources() {
        let note = |name: &str, loss| ImportNote {
            name: name.to_owned(),
            loss,
        };
        assert_eq!(left_to_do(&[], &[], Language::English), None);
        let notes = [
            note("Microphone", ImportLoss::Sound),
            note("Screen", ImportLoss::Target),
            note("Webcam", ImportLoss::Target),
        ];
        assert_eq!(
            left_to_do(&notes, &[], Language::English).as_deref(),
            Some(
                "Not found here, choose what they capture: Screen, Webcam. Sounds are set in \
                 the mixer, so these were left out: Microphone."
            )
        );
        let many: Vec<ImportNote> = (1..=6)
            .map(|index| note(&format!("S{index}"), ImportLoss::Look))
            .collect();
        assert_eq!(
            left_to_do(&many, &[], Language::French).as_deref(),
            Some("Leur aspect peut changer\u{a0}: S1, S2, S3, S4 et 2 de plus.")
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
