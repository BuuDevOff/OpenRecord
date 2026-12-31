//! The shortcuts of the recordings of sources (ADR-0465), kept with each
//! recording as those of the delay presets are (ADR-0302): one starts and
//! stops its recording. They meet the rules of every shortcut of the tab, and
//! none takes the keys of another.
//!
//! Each is also registered with the system, while its keys can be, so that
//! it works with a game in front: choosing one asks for that.

use std::sync::Arc;

use gpui::App;
use openrecord_application::services::source_recordings::SourceRecordings;
use openrecord_domain::source_recording::{SourceRecordingId, MAX_SOURCE_RECORDINGS};

use super::custom::{canonical, meets_the_rules, parse, Refusal, ShortcutTable};
use super::parts::Part;
use crate::services::UiServices;

/// The names their shortcuts are registered under, by their place among
/// those that work.
pub(super) const PLACES: [&str; MAX_SOURCE_RECORDINGS] = [
    "source-recording-1",
    "source-recording-2",
    "source-recording-3",
    "source-recording-4",
    "source-recording-5",
    "source-recording-6",
    "source-recording-7",
    "source-recording-8",
];

/// The shortcut of one recording of a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceShortcut {
    /// The recording it starts and stops.
    pub id: SourceRecordingId,
    /// What the user called it.
    pub name: String,
    /// Its keys, in GPUI syntax.
    pub keys: String,
}

/// The recordings of sources, where this build records some.
pub(super) fn recordings(cx: &App) -> Option<Arc<SourceRecordings>> {
    cx.try_global::<UiServices>()?.source_recordings.clone()
}

/// The shortcuts the user gave them, as they are kept.
pub(super) fn kept(cx: &App) -> Vec<SourceShortcut> {
    let kept = recordings(cx).map_or_else(Vec::new, |sources| sources.recordings());
    kept.into_iter()
        .filter_map(|recording| {
            Some(SourceShortcut {
                id: recording.id,
                name: recording.name,
                keys: recording.shortcut?,
            })
        })
        .collect()
}

/// Start or stop the recording `id`, off the UI thread. What comes of it is
/// said in its state.
pub fn toggle(id: SourceRecordingId, cx: &App) {
    if let Some(sources) = recordings(cx) {
        cx.background_executor()
            .spawn(async move {
                let _ = sources.toggle(id);
            })
            .detach();
    }
}

/// The recording whose shortcut is registered as `name`.
pub(super) fn at(table: &ShortcutTable, name: &str) -> Option<SourceRecordingId> {
    let place = PLACES.iter().position(|place| *place == name)?;
    table.sources.get(place).map(|source| source.id)
}

impl ShortcutTable {
    /// The table with the shortcuts of `sources` that pass the checks, in
    /// place of those it had: a shortcut of the tab or of a delay preset wins
    /// over one of theirs.
    #[must_use]
    pub fn with_sources(mut self, sources: &[SourceShortcut]) -> Self {
        self.sources.clear();
        for source in sources {
            if let Ok(keys) = self.check_source(Some(source.id), &source.keys) {
                self.sources.push(SourceShortcut {
                    keys,
                    ..source.clone()
                });
            }
        }
        self
    }

    /// Whether `keys` may become the shortcut of the recording `id`, a new
    /// one when `None`, and how they are kept.
    ///
    /// # Errors
    ///
    /// The reason they may not.
    pub fn check_source(
        &self,
        id: Option<SourceRecordingId>,
        keys: &str,
    ) -> Result<String, Refusal> {
        let keystroke = parse(keys).ok_or(Refusal::Unreadable)?;
        let keys = canonical(&keystroke);
        if let Some(row) = self.held_by(&keys) {
            return Err(Refusal::Taken(row));
        }
        let own = |source: &SourceShortcut| Some(source.id) == id && source.keys == keys;
        if !self.sources.iter().any(own) {
            self.free_of_presets(&keys, None)?;
            self.free_of_plugins(&keys, None)?;
        }
        meets_the_rules(&keystroke, &keys, Part::Tab, true)?;
        Ok(keys)
    }
}
