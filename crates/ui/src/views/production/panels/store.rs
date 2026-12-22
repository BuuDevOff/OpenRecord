//! Where the panels' windows are, kept through the workspace store: saved
//! once they rest, as the layout is, and at once as the app closes.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Context, Task};
use openrecord_application::ports::panel_windows::{PanelKind, PanelWindows};
use openrecord_application::ports::preferences::WindowPlacement;

use super::{placement, say, ProductionView};
use crate::locale::Key;
use crate::services::UiServices;

/// How long the windows must rest before where they are gets saved.
pub(super) const SAVE_DELAY: Duration = placement::SAVE_DELAY;

/// The windows, as the workspace store keeps them, and their save.
#[derive(Default)]
pub(super) struct Kept {
    windows: PanelWindows,
    edits: u64,
    saved_edits: u64,
    /// The delayed save of the latest change; a new change replaces it.
    save_task: Option<Task<()>>,
    /// The last save failed, and the user was told.
    save_failed: bool,
}

impl Kept {
    /// What the store holds, read from memory.
    pub(super) fn read(cx: &App) -> Self {
        let windows = cx
            .try_global::<UiServices>()
            .and_then(|services| services.workspace.panel_windows().ok())
            .unwrap_or_default();
        Self {
            windows,
            ..Self::default()
        }
    }

    pub(super) fn windows(&self) -> &PanelWindows {
        &self.windows
    }

    /// `panel` is in a window at `placement`. Returns whether that is a
    /// change, to save.
    pub(super) fn place(&mut self, panel: PanelKind, placement: WindowPlacement) -> bool {
        let changed = self.windows.place(panel, placement);
        self.edits += u64::from(changed);
        changed
    }

    /// `panel` is back in the main window. Returns whether that is a
    /// change, to save.
    pub(super) fn close(&mut self, panel: PanelKind) -> bool {
        let changed = self.windows.close(panel);
        self.edits += u64::from(changed);
        changed
    }

    /// Save on this thread a change whose delayed save has not finished,
    /// as the main window closes or the app quits.
    pub(super) fn save_now(&mut self, cx: &App) {
        if self.saved_edits == self.edits {
            return;
        }
        self.save_task = None;
        if let Some(services) = cx.try_global::<UiServices>() {
            if let Err(error) = services.workspace.save_panel_windows(&self.windows) {
                tracing::warn!(%error, "the panels' windows were not saved");
            }
        }
        self.saved_edits = self.edits;
    }
}

impl ProductionView {
    /// [`Kept::save_now`], as the view goes away.
    pub(in crate::views::production) fn save_panels_now(&mut self, cx: &App) {
        self.panels.kept.save_now(cx);
    }

    /// Save where the windows are once nothing changes for [`SAVE_DELAY`],
    /// on the background executor: the store syncs the disk.
    pub(super) fn save_panels_soon(&mut self, cx: &mut Context<'_, Self>) {
        let Some(store) = cx
            .try_global::<UiServices>()
            .map(|services| Arc::clone(&services.workspace))
        else {
            return;
        };
        self.panels.kept.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok((edit, windows)) = this.update(cx, |view, _| {
                (view.panels.kept.edits, view.panels.kept.windows.clone())
            }) else {
                return;
            };
            let saved = cx
                .background_executor()
                .spawn(async move { store.save_panel_windows(&windows) })
                .await;
            let _ = this.update(cx, |view, cx| {
                let kept = &mut view.panels.kept;
                match saved {
                    Ok(()) => {
                        kept.saved_edits = kept.saved_edits.max(edit);
                        kept.save_failed = false;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "the panels' windows were not saved");
                        // Said once, until a save succeeds: every change
                        // tries again.
                        if !std::mem::replace(&mut kept.save_failed, true) {
                            say(Key::PanelWindowNotSaved, "reason", &error.to_string(), cx);
                        }
                    }
                }
            });
        }));
    }
}
