//! Import and export of scene collections (ADR-0026, "Files").
//!
//! The system file dialogs pick the file; reading and writing it run on
//! the background executor. An import adds the file's scenes to the
//! collection as one undoable edit; an export writes the whole
//! collection. Paths are never logged.

use std::sync::Arc;

use gpui::{Context, PathPromptOptions};

use super::scene_list::plain_error;
use super::{Pane, ScenesRail};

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
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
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
                        format!(
                            "Could not import scenes: {}.",
                            plain_error(&error.to_string())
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
        let picked = cx.prompt_for_new_path(&directory, Some(EXPORT_NAME));
        let document = self.service().document();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let written = cx
                .background_executor()
                .spawn(async move { files.write(&path, &document) })
                .await;
            this.update(cx, |rail, cx| {
                rail.notice = written.err().map(|error| {
                    (
                        Pane::Scenes,
                        format!(
                            "Could not export scenes: {}.",
                            plain_error(&error.to_string())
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_errors_lose_the_adapter_prefix() {
        assert_eq!(
            plain_error("adapter failure: the file is not JSON"),
            "the file is not JSON"
        );
        assert_eq!(plain_error("operation cancelled"), "operation cancelled");
    }
}
