//! Which clips go when they take more than the limit, and which never do.

use std::time::Duration;

use super::*;
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::preferences::ClipPreferences;
use crate::ports::recycle_bin::RecycleError;
use crate::ports::startup_recovery::{ActiveOutputs, OutputsInProgress};
use crate::stand_ins::{InMemoryClipBook, InMemoryClipFiles, InMemoryRecycleBin};

struct Nothing;

impl ActiveOutputs for Nothing {
    fn in_progress(&self) -> OutputsInProgress {
        OutputsInProgress::default()
    }
}

struct Shelf {
    book: Arc<InMemoryClipBook>,
    files: Arc<InMemoryClipFiles>,
    bin: Arc<InMemoryRecycleBin>,
    preferences: Arc<InMemoryPreferencesStore>,
    space: ClipSpace,
}

fn shelf_on(bin: InMemoryRecycleBin, gib: Option<u32>) -> Shelf {
    let book = Arc::new(InMemoryClipBook::default());
    let files = Arc::new(InMemoryClipFiles::default());
    let bin = Arc::new(bin);
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let trash = RecordingTrash::new(Arc::clone(&bin) as _, Arc::new(Nothing))
        .with_companions(&["orjournal"]);
    let shelf = Shelf {
        space: ClipSpace::new(
            Arc::clone(&book) as _,
            Arc::clone(&files) as _,
            Arc::new(trash),
            Arc::clone(&preferences) as _,
        ),
        book,
        files,
        bin,
        preferences,
    };
    shelf.limit(gib);
    shelf
}

fn shelf(gib: Option<u32>) -> Shelf {
    shelf_on(InMemoryRecycleBin::new(), gib)
}

fn clip(n: u64) -> PathBuf {
    PathBuf::from(format!("Replay {n}.mp4"))
}

impl Shelf {
    fn limit(&self, max_gib: Option<u32>) {
        self.preferences
            .save_clip_preferences(&ClipPreferences {
                max_gib,
                ..ClipPreferences::default()
            })
            .unwrap();
    }

    /// Clip `n`, of `gib`, was saved `n` seconds after 1970.
    fn save(&self, n: u64, gib: u64) -> Option<ClipSpaceNews> {
        self.files.put(&clip(n), ClipFile::There(gib * GIB));
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(n);
        let news = self.space.saved(&clip(n), at);
        for files in self.bin.recycled() {
            self.files.put(&files[0], ClipFile::Gone);
        }
        news
    }

    fn removed(&self) -> Vec<PathBuf> {
        let files = self.bin.recycled();
        files.into_iter().map(|files| files[0].clone()).collect()
    }
}

#[test]
fn nothing_goes_without_a_limit() {
    let shelf = shelf(None);
    for n in 1..6 {
        assert_eq!(shelf.save(n, 500), None);
    }
    assert_eq!(shelf.removed().len(), 0);
    assert_eq!(shelf.book.clips().len(), 5, "they are known all the same");
}

#[test]
fn the_oldest_go_after_a_warning_and_only_as_many_as_it_takes() {
    let shelf = shelf(Some(10));
    assert_eq!(shelf.save(1, 4), None);
    assert_eq!(shelf.save(2, 3), None);
    assert_eq!(shelf.save(3, 8), Some(ClipSpaceNews::NearLimit));
    assert_eq!(shelf.removed().len(), 0, "past it, but warned first");
    // 16 GiB: the first two and the third go, the last is within.
    assert_eq!(shelf.save(4, 1), Some(ClipSpaceNews::Removed(2)));
    assert_eq!(shelf.removed(), [clip(1), clip(2)]);
    let journal = PathBuf::from("Replay 1.mp4.orjournal");
    assert_eq!(shelf.bin.recycled()[0][1], journal, "with its journal");
    assert_eq!(shelf.book.clips().len(), 2);
    // At the limit: no word of it, once warned.
    assert_eq!(shelf.save(5, 1), None);
}

#[test]
fn a_new_limit_and_room_made_warn_again() {
    let shelf = shelf(Some(10));
    assert_eq!(shelf.save(1, 9), Some(ClipSpaceNews::NearLimit));
    shelf.limit(Some(5));
    assert_eq!(shelf.save(2, 1), Some(ClipSpaceNews::NearLimit));
    assert_eq!(shelf.removed().len(), 0);
    // The user made room.
    shelf.files.put(&clip(1), ClipFile::Gone);
    assert_eq!(shelf.save(3, 1), None);
    assert_eq!(shelf.save(4, 4), Some(ClipSpaceNews::NearLimit));
    assert_eq!(shelf.removed().len(), 0);
}

#[test]
fn favourites_changed_files_and_the_newest_stay() {
    let shelf = shelf(Some(10));
    shelf.save(1, 50);
    shelf.book.set_favourite(&clip(1), true).unwrap();
    assert_eq!(shelf.save(2, 4), None, "a favourite does not count");
    shelf.save(3, 4);
    // Edited in place since, or its drive was unplugged.
    shelf.files.put(&clip(2), ClipFile::There(5 * GIB));
    shelf.save(4, 4);
    shelf.files.put(&clip(4), ClipFile::Unknown);
    assert_eq!(shelf.save(5, 6), Some(ClipSpaceNews::NearLimit));
    assert_eq!(shelf.save(6, 30), Some(ClipSpaceNews::Removed(2)));
    assert_eq!(shelf.removed(), [clip(3), clip(5)]);
    // The newest alone is past the limit: nothing else is left to go.
    assert_eq!(shelf.save(7, 30), Some(ClipSpaceNews::Removed(1)));
    assert_eq!(shelf.removed(), [clip(3), clip(5), clip(6)]);
}

#[test]
fn a_file_the_bin_refuses_stays_and_is_said() {
    let shelf = shelf(Some(10));
    shelf.save(1, 9);
    shelf.bin.set(Err(RecycleError::NoRecycleBin));
    assert_eq!(shelf.save(2, 9), Some(ClipSpaceNews::NotRemoved));
    assert_eq!(shelf.book.clips().len(), 2);

    let shelf = shelf_on(InMemoryRecycleBin::unsupported("Linux"), Some(1));
    assert_eq!(shelf.save(1, 9), None);
    assert_eq!(shelf.save(2, 9), None);
}
