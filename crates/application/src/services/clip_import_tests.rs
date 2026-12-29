//! What is copied, what is left and when it stops, over files that are
//! only names. The copies themselves are tested on a disk, in the storage
//! crate.

use std::sync::{Mutex, PoisonError};

use super::*;
use crate::cancellation::{cancellation_pair, Canceller};
use crate::in_memory::InMemoryPreferencesStore;
use crate::ports::clip_import::OtherClips;
use crate::ports::recorder::LocalTime;
use crate::ports::volume_space::{VolumeSpace, VolumeSpaceError};
use crate::stand_ins::InMemoryVolumeSpace;

/// Copies that only take a name, one clip of which cannot be read, and
/// which may cancel once so many are made.
#[derive(Default)]
struct Names {
    clips: Vec<OtherClip>,
    copies: Mutex<Vec<PathBuf>>,
    broken: Option<PathBuf>,
    cancel_after: Mutex<Option<(usize, Canceller)>>,
}

fn clip(path: &str, game: Option<&str>, bytes: u64) -> OtherClip {
    OtherClip {
        path: PathBuf::from(path),
        game: game.map(str::to_owned),
        bytes,
    }
}

impl OtherProgramClips for Names {
    fn found(&self) -> Option<PathBuf> {
        Some(PathBuf::from("medal"))
    }

    fn list(&self, _: &Path) -> Result<OtherClips, ClipImportError> {
        Ok(OtherClips {
            clips: self.clips.clone(),
            more: false,
        })
    }

    fn overlap(&self, one: &Path, other: &Path) -> bool {
        one == other
    }

    fn copy_of(&self, clip: &OtherClip, into: &Path, taken: &HashSet<PathBuf>) -> Option<PathBuf> {
        let copy = into.join(clip.path.file_name()?);
        let copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        (copies.contains(&copy) && !taken.contains(&copy)).then_some(copy)
    }

    fn copy(
        &self,
        clip: &OtherClip,
        into: &Path,
        progress: &mut dyn FnMut(u64),
        _: &CancellationToken,
    ) -> Result<PathBuf, ClipImportError> {
        if self.broken.as_ref() == Some(&clip.path) {
            return Err(ClipImportError::ClipUnreadable);
        }
        progress(clip.bytes);
        let copy = into.join(clip.path.file_name().unwrap());
        let mut copies = self.copies.lock().unwrap();
        copies.push(copy.clone());
        let mut after = self.cancel_after.lock().unwrap();
        if after
            .as_ref()
            .is_some_and(|(count, _)| *count == copies.len())
        {
            after.take().unwrap().1.cancel();
        }
        Ok(copy)
    }
}

struct Folder(Result<PathBuf, String>);

impl RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        self.0.clone()
    }

    fn local_time(&self) -> LocalTime {
        unreachable!("no copy is named after the time")
    }
}

const GIB: u64 = 1024 * 1024 * 1024;

fn free(available: u64) -> Arc<InMemoryVolumeSpace> {
    Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
        available,
        total: 100 * GIB,
    })))
}

fn import(files: &Arc<Names>, space: Arc<InMemoryVolumeSpace>) -> ClipImport {
    ClipImport::new(
        Arc::clone(files) as _,
        Arc::new(Folder(Ok(PathBuf::from("Replay")))),
        space,
        Arc::new(InMemoryPreferencesStore::default()),
    )
}

fn three() -> Vec<OtherClip> {
    vec![
        clip("medal/Clips/Hades/a.mp4", Some("Hades"), 10),
        clip("medal/Clips/Hades/b.mp4", Some("Hades"), 20),
        clip("medal/Clips/c.mp4", None, 30),
    ]
}

#[test]
fn a_second_import_copies_only_what_is_new() {
    let files = Arc::new(Names {
        clips: three(),
        broken: Some(PathBuf::from("medal/Clips/Hades/b.mp4")),
        ..Names::default()
    });
    let import = import(&files, free(50 * GIB));
    let folder = Path::new("medal");
    let found = import.look(folder).unwrap();
    assert_eq!((found.count, found.bytes, found.already), (3, 60, 0));
    assert!(
        files.copies.lock().unwrap().is_empty(),
        "a look copies nothing"
    );

    let told = Mutex::new(Vec::new());
    let (_keep, cancel) = cancellation_pair();
    let brought = import
        .bring(
            folder,
            &|done, all| told.lock().unwrap().push((done, all)),
            &cancel,
        )
        .unwrap();
    assert_eq!((brought.copied, brought.failed), (2, 1));
    assert_eq!(brought.stopped, None);
    assert_eq!(
        *files.copies.lock().unwrap(),
        [Path::new("Replay/Hades/a.mp4"), Path::new("Replay/c.mp4")]
    );
    let told = told.into_inner().unwrap();
    assert!(told.is_sorted(), "{told:?}");
    assert_eq!((told[0], told[told.len() - 1]), ((0, 60), (60, 60)));

    let again = import.look(folder).unwrap();
    assert_eq!((again.count, again.bytes, again.already), (1, 20, 2));
}

#[test]
fn an_import_keeps_the_space_recordings_need() {
    let files = Arc::new(Names {
        clips: three(),
        ..Names::default()
    });
    let folder = Path::new("medal");
    // The reserve of the default settings is 1 GiB.
    for space in [free(GIB + 59), free(0)] {
        assert_eq!(
            import(&files, space).look(folder),
            Err(ClipImportError::NoSpace)
        );
    }
    let unknown = Arc::new(InMemoryVolumeSpace::new(Err(VolumeSpaceError::Unreadable)));
    assert_eq!(
        import(&files, unknown).look(folder),
        Err(ClipImportError::NoSpace)
    );
    assert!(import(&files, free(GIB + 60)).look(folder).is_ok());
}

#[test]
fn a_cancelled_import_says_what_it_copied() {
    let (canceller, cancel) = cancellation_pair();
    let files = Arc::new(Names {
        clips: three(),
        cancel_after: Mutex::new(Some((1, canceller))),
        ..Names::default()
    });
    let brought = import(&files, free(50 * GIB))
        .bring(Path::new("medal"), &|_, _| {}, &cancel)
        .unwrap();
    assert_eq!(brought.copied, 1);
    assert_eq!(brought.stopped, Some(ClipImportError::Cancelled));
}

#[test]
fn our_own_folder_and_a_missing_one_are_refused() {
    let files = Arc::new(Names::default());
    assert_eq!(
        import(&files, free(50 * GIB)).look(Path::new("Replay")),
        Err(ClipImportError::OwnFolder)
    );
    let nowhere = ClipImport::new(
        files,
        Arc::new(Folder(Err("no folder".to_owned()))),
        free(50 * GIB),
        Arc::new(InMemoryPreferencesStore::default()),
    );
    assert_eq!(
        nowhere.look(Path::new("medal")),
        Err(ClipImportError::NoRecordingsFolder)
    );
}
