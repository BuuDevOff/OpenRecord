//! The library shown follows what Open Record writes: the Production view
//! reads the folder again when a recording starts, changes file or ends,
//! when the window is told that a replay, a converted copy or the content
//! of a delayed stream was saved, and when the tab is shown again, after
//! the folder was perhaps changed in Settings. While neither the dock nor
//! the window of the library is open nothing is read: opening it reads.

use std::path::PathBuf;

use gpui::Context;
use openrecord_application::ports::panel_windows::PanelKind;
use openrecord_application::ports::recorder::RecorderStatus;

use super::super::record::RecordState;
use super::super::surfaces::Drawer;
use super::super::ProductionView;
use super::LibraryView;
use crate::native::{notifications, BackgroundEvent};

/// Whether `event` says that a file came to the recordings folder, or
/// stopped being written there.
fn changes_the_folder(event: BackgroundEvent) -> bool {
    matches!(
        event,
        BackgroundEvent::ReplaySaved
            | BackgroundEvent::RemuxFinished
            | BackgroundEvent::LowSpaceStop
            | BackgroundEvent::RecordingEnded(_)
            | BackgroundEvent::DelayClipSaved
    )
}

/// The file `record` says is being written.
fn file_written(record: &RecordState) -> Option<PathBuf> {
    match &record.status {
        Some(RecorderStatus::Recording { path, .. } | RecorderStatus::Stopping { path }) => {
            Some(path.clone())
        }
        _ => None,
    }
}

impl ProductionView {
    /// The recordings folder holds something else, or is another one: read
    /// it again while the library is shown.
    pub(in super::super) fn recordings_changed(&mut self, cx: &mut Context<'_, Self>) {
        if self.surfaces.is_open(Drawer::Library) || self.panels.is_out(PanelKind::Recordings) {
            self.library.update(cx, LibraryView::reload);
        }
    }

    /// Take the recorder's `status`, read when the count was `actions`, as
    /// [`RecordState::apply_refresh`] does, and follow the file it writes.
    pub(in super::super) fn apply_record(
        &mut self,
        actions: u64,
        status: RecorderStatus,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let before = file_written(&self.record);
        let changed = self.record.apply_refresh(actions, status);
        if changed && file_written(&self.record) != before {
            self.recordings_changed(cx);
        }
        changed
    }

    /// Follow what the window is told from now on.
    pub(in super::super) fn follow_recordings(&mut self, cx: &mut Context<'_, Self>) {
        let Some(window) = notifications::of_window(cx) else {
            return;
        };
        let told = cx.subscribe(&window, |view, _, event: &BackgroundEvent, cx| {
            if changes_the_folder(*event) {
                view.recordings_changed(cx);
            }
        });
        self.subscriptions.push(told);
    }
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
