//! Effect presets exported to and imported from files (TASK.md 6.7g,
//! ADR-0071).
//!
//! The system file dialogs pick the file; reading and writing it run on
//! the background executor through the `EffectPresetFiles` port, which
//! checks every file it reads. An imported preset joins the list under
//! its own name, through the routing like a saved one. Paths are never
//! logged.

use std::sync::Arc;

use gpui::{Context, PathPromptOptions};
use openrecord_domain::audio_routing::EffectPreset;

use super::effects::Job;
use super::panel::MixerPanel;

/// Characters a file name may not hold on the systems Open Record runs
/// on, replaced in the name a dialog offers.
const NOT_IN_FILE_NAMES: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// The file name a dialog offers for preset `name`.
pub(super) fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if NOT_IN_FILE_NAMES.contains(&c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim().trim_end_matches('.');
    if safe.is_empty() {
        "Effect preset.json".to_owned()
    } else {
        format!("{safe}.json")
    }
}

impl MixerPanel {
    /// Ask for a preset file and add the preset it holds.
    pub(super) fn import_preset(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(reason) = self.preset_files.unavailable_reason() {
            self.error = Some(reason.into());
            cx.notify();
            return;
        }
        let files = Arc::clone(&self.preset_files);
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => path,
                    None => return,
                },
                // Cancelled, or the dialog went away with the window.
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(_)) => {
                    this.update(cx, |panel, cx| {
                        panel.error = Some("The file dialog could not be opened.".into());
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let read = cx
                .background_executor()
                .spawn(async move { files.read(&path) })
                .await;
            this.update(cx, |panel, cx| match read {
                Ok(preset) => panel.queue_effect_job(Job::Import(Box::new(preset)), None, cx),
                Err(error) => {
                    panel.error = Some(format!("The preset was not imported: {error}.").into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Ask where to write preset `index` of the open editor's list, and
    /// write it there.
    pub(super) fn export_preset(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(row) = self
            .effects
            .as_ref()
            .and_then(|editor| editor.presets.as_ref())
            .and_then(|presets| presets.get(index))
            .cloned()
        else {
            return;
        };
        if let Some(reason) = self.preset_files.unavailable_reason() {
            self.error = Some(reason.into());
            cx.notify();
            return;
        }
        let files = Arc::clone(&self.preset_files);
        let preset = EffectPreset {
            id: row.id,
            name: row.name.to_string(),
            chain: row.chain,
        };
        // An empty folder lets the system dialog pick its own.
        let directory = files.suggested_directory().unwrap_or_default();
        let picked = cx.prompt_for_new_path(&directory, Some(&file_name(&preset.name)));
        cx.spawn(async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(_)) => {
                    this.update(cx, |panel, cx| {
                        panel.error = Some("The file dialog could not be opened.".into());
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            let written = cx
                .background_executor()
                .spawn(async move { files.write(&path, &preset) })
                .await;
            this.update(cx, |panel, cx| {
                panel.error = written
                    .err()
                    .map(|error| format!("The preset was not exported: {error}.").into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn the_file_name_offered_is_the_preset_name_made_safe() {
        assert_eq!(file_name("Voice"), "Voice.json");
        assert_eq!(file_name("Mic: loud/quiet?"), "Mic- loud-quiet-.json");
        assert_eq!(file_name("  ..  "), "Effect preset.json");
        assert_eq!(file_name("Show."), "Show.json");
    }
}
