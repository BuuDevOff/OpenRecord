//! What the app remembers of clips (`TASK.md` 18.3 and 18.4, ADR-0389):
//! the book of the favourites and of the programs seen in full screen, the
//! game that is played, and the space the clips may take.
//!
//! The book is a file of the data directory when the settings are saved,
//! and in memory otherwise. Which program is in front is known on Windows
//! only; elsewhere clips carry no game and none starts them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use openrecord_application::ports::clip_book::ClipBook;
use openrecord_application::ports::front_program::FrontPrograms;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::clip_games::GameWatch;
use openrecord_application::services::clip_space::{ClipSpace, ClipSpaceNews};
use openrecord_application::services::recording_library::RecordingTrash;
use openrecord_application::stand_ins::InMemoryClipBook;
use openrecord_storage::paths::data_dir;
use openrecord_storage::{FsClipBook, FsClipFiles, CLIP_BOOK_FILE};
use openrecord_ui::{BackgroundEvent, NotificationInbox, Persistence};

/// The clips of a run.
pub struct ClipShelf {
    book: Arc<dyn ClipBook>,
    games: Option<Arc<GameWatch>>,
    inbox: Arc<NotificationInbox>,
}

impl ClipShelf {
    /// The shelf of a run whose settings are kept as `settings` says; what
    /// happens to clips on their own is said in `inbox`. Reads nothing.
    #[must_use]
    pub fn at_run(settings: Persistence, inbox: &Arc<NotificationInbox>) -> Self {
        let book: Arc<dyn ClipBook> = match data_dir().filter(|_| settings == Persistence::Saved) {
            Some(data) => Arc::new(FsClipBook::new(data.join(CLIP_BOOK_FILE))),
            None => Arc::new(InMemoryClipBook::default()),
        };
        Self::over(book, front_programs(), inbox)
    }

    /// The shelf over `book`, with the games `front` tells.
    fn over(
        book: Arc<dyn ClipBook>,
        front: Option<Arc<dyn FrontPrograms>>,
        inbox: &Arc<NotificationInbox>,
    ) -> Self {
        let games = front.map(|front| Arc::new(GameWatch::new(front, Arc::clone(&book))));
        Self {
            book,
            games,
            inbox: Arc::clone(inbox),
        }
    }

    /// The favourites and the programs, for the window.
    #[must_use]
    pub fn book(&self) -> Arc<dyn ClipBook> {
        Arc::clone(&self.book)
    }

    /// The game that is played, where this system tells it.
    #[must_use]
    pub fn games(&self) -> Option<Arc<GameWatch>> {
        self.games.clone()
    }

    /// What to do with each clip saved: remember it, then move the oldest
    /// to `trash` when the clips take more than `preferences` allow.
    /// Returns its file. Blocks on the disk.
    pub fn kept(
        &self,
        trash: Arc<RecordingTrash>,
        preferences: Arc<dyn PreferencesStore>,
    ) -> impl Fn(PathBuf) -> PathBuf + Send + Sync + 'static {
        let space = ClipSpace::new(self.book(), Arc::new(FsClipFiles), trash, preferences);
        let inbox = Arc::clone(&self.inbox);
        move |path| {
            if let Some(news) = space.saved(&path, SystemTime::now()) {
                inbox.post_event(match news {
                    ClipSpaceNews::NearLimit => BackgroundEvent::ClipsNearLimit,
                    ClipSpaceNews::Removed(_) => BackgroundEvent::ClipsRemoved,
                    ClipSpaceNews::NotRemoved => BackgroundEvent::ClipsNotRemoved,
                });
            }
            path
        }
    }
}

/// Which program is in full screen, where the system tells it.
#[cfg(windows)]
#[allow(clippy::unnecessary_wraps)] // `None` elsewhere.
fn front_programs() -> Option<Arc<dyn FrontPrograms>> {
    Some(Arc::new(openrecord_capture::windows::WindowsFrontPrograms))
}

/// Not told outside Windows yet.
#[cfg(not(windows))]
fn front_programs() -> Option<Arc<dyn FrontPrograms>> {
    None
}

#[cfg(test)]
mod tests {
    use std::fs;

    use openrecord_application::in_memory::InMemoryPreferencesStore;
    use openrecord_application::ports::preferences::ClipPreferences;
    use openrecord_application::stand_ins::{InMemoryFrontPrograms, InMemoryRecycleBin};

    use super::*;
    use crate::recovery::OutputsInUse;

    #[test]
    fn a_clip_is_remembered_and_a_book_lost_with_the_run_keeps_no_file() {
        let inbox = Arc::<NotificationInbox>::default();
        let shelf = ClipShelf::over(
            Arc::new(InMemoryClipBook::default()),
            Some(Arc::new(InMemoryFrontPrograms::default())),
            &inbox,
        );
        assert!(shelf.games().is_some());
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        preferences
            .save_clip_preferences(&ClipPreferences {
                max_gib: Some(1),
                ..ClipPreferences::default()
            })
            .unwrap();
        let bin = Arc::new(InMemoryRecycleBin::new());
        let trash = crate::media::trash(Arc::clone(&bin) as _, Arc::new(OutputsInUse::default()));
        let kept = shelf.kept(Arc::new(trash), preferences);

        let path =
            std::env::temp_dir().join(format!("openrecord-shelf-{}.mp4", std::process::id()));
        fs::write(&path, b"a clip").unwrap();
        assert_eq!(kept(path.clone()), path);
        let clips = shelf.book().clips();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].saved.map(|saved| saved.bytes), Some(6));
        assert_eq!(bin.recycled().len(), 0);
        fs::remove_file(&path).unwrap();
    }
}
