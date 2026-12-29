//! Copies of made-up clips, in temporary folders laid out as Medal's help
//! page describes its own.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use openrecord_application::cancellation::{cancellation_pair, Canceller};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::clip_import::{ClipImporter, ClipsBrought};
use openrecord_application::ports::recorder::{LocalTime, RecordingFolder};
use openrecord_application::ports::volume_space::VolumeSpace;
use openrecord_application::services::clip_import::ClipImport;
use openrecord_application::stand_ins::InMemoryVolumeSpace;

use super::*;
use crate::test_support::TempDir;

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Every file below `folder`, with its content.
fn tree(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(top: &Path, folder: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                walk(top, &entry.path(), found);
            } else if entry.file_type().unwrap().is_file() {
                let path = entry.path();
                let name = path.strip_prefix(top).unwrap().to_string_lossy();
                found.insert(name.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    if folder.exists() {
        walk(folder, folder, &mut found);
    }
    found
}

fn names(tree: &BTreeMap<String, Vec<u8>>) -> Vec<&str> {
    tree.keys().map(String::as_str).collect()
}

struct Folder(PathBuf);

impl RecordingFolder for Folder {
    fn directory(&self) -> Result<PathBuf, String> {
        fs::create_dir_all(&self.0).unwrap();
        Ok(self.0.clone())
    }

    fn local_time(&self) -> LocalTime {
        unreachable!("no copy is named after the time")
    }
}

fn import(into: &Path) -> ClipImport {
    ClipImport::new(
        Arc::new(FsOtherProgramClips::in_places(Vec::new())),
        Arc::new(Folder(into.to_path_buf())),
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available: 1 << 40,
            total: 1 << 41,
        }))),
        Arc::new(InMemoryPreferencesStore::default()),
    )
}

fn bring(import: &ClipImport, folder: &Path) -> ClipsBrought {
    let (_keep, cancel) = cancellation_pair();
    import.bring(folder, &|_, _| {}, &cancel).unwrap()
}

#[test]
fn the_clips_are_copied_by_game_and_the_originals_stay() {
    let dir = TempDir::new("clips-copied");
    let medal = dir.path().join("Medal");
    let into = dir.path().join("Videos/Replay");
    put(&medal.join("Clips/Hades II/first.mp4"), b"one");
    put(&medal.join("Clips/Hades II/2026/deep.MOV"), b"deep");
    put(&medal.join("Clips/loose.mkv"), b"loose");
    // Not clips: a picture, an empty file, thumbnails, a project's video.
    put(&medal.join("Clips/Hades II/first.jpg"), b"picture");
    put(&medal.join("Clips/empty.mp4"), b"");
    put(&medal.join("Clips/.thumbnails/small.mp4"), b"small");
    put(&medal.join("editor/project.mp4"), b"project");
    let old = SystemTime::now() - Duration::from_hours(1_000);
    File::options()
        .write(true)
        .open(medal.join("Clips/loose.mkv"))
        .and_then(|file| file.set_modified(old))
        .unwrap();
    let before = tree(&medal);

    let import = import(&into);
    let found = import.look(&medal).unwrap();
    assert_eq!((found.count, found.bytes, found.already), (3, 12, 0));
    let brought = bring(&import, &medal);
    assert_eq!(
        (brought.copied, brought.failed, brought.stopped),
        (3, 0, None)
    );
    let copies = tree(&into);
    assert_eq!(
        names(&copies),
        ["Hades II/deep.MOV", "Hades II/first.mp4", "loose.mkv"]
    );
    assert_eq!(copies["Hades II/first.mp4"], b"one");
    assert_eq!(tree(&medal), before, "the originals are only read");
    let modified = fs::metadata(into.join("loose.mkv"))
        .and_then(|metadata| metadata.modified())
        .unwrap();
    let apart = modified
        .duration_since(old)
        .unwrap_or_else(|e| e.duration());
    assert!(apart < Duration::from_secs(3), "{apart:?}");

    let again = bring(&import, &medal);
    assert_eq!((again.copied, again.already), (0, 3));
    assert_eq!(tree(&into), copies);
}

#[test]
fn a_name_already_there_gets_a_number_and_nothing_is_written_over() {
    let dir = TempDir::new("clips-collide");
    let medal = dir.path().join("Medal/Clips");
    let into = dir.path().join("Replay");
    // Two clips of one game with the same name, and even the same length.
    put(&medal.join("Game/a/clip.mp4"), b"from a");
    put(&medal.join("Game/b/clip.mp4"), b"from b");
    put(&into.join("Game/clip.mp4"), b"mine, before");
    let import = import(&into);
    assert_eq!(bring(&import, &medal).copied, 2);
    let copies = tree(&into);
    assert_eq!(
        names(&copies),
        ["Game/clip (2).mp4", "Game/clip (3).mp4", "Game/clip.mp4"]
    );
    assert_eq!(copies["Game/clip.mp4"], b"mine, before");
    assert_eq!(copies["Game/clip (2).mp4"], b"from a");
    assert_eq!(copies["Game/clip (3).mp4"], b"from b");
    let again = bring(&import, &medal);
    assert_eq!((again.copied, again.already), (0, 2));
}

/// Cancels once the first bytes are written.
#[test]
fn a_copy_cancelled_midway_leaves_nothing() {
    let dir = TempDir::new("clips-cancelled");
    let clip = dir.path().join("long.mp4");
    put(&clip, &vec![7; 3 * CHUNK]);
    let into = dir.path().join("Replay/Game");
    fs::create_dir_all(into.parent().unwrap()).unwrap();
    let (canceller, cancel) = cancellation_pair();
    let mut canceller: Option<Canceller> = Some(canceller);
    let mut told = 0;
    let result = FsOtherProgramClips::default().copy(
        &OtherClip {
            path: clip.clone(),
            game: None,
            bytes: 3 * CHUNK as u64,
        },
        &into,
        &mut |bytes| {
            told += bytes;
            drop(canceller.take());
        },
        &cancel,
    );
    assert_eq!(result, Err(ClipImportError::Cancelled));
    assert_eq!(told, CHUNK as u64);
    assert!(!into.exists(), "the folder made for it goes too");
    assert!(clip.exists());
}

#[test]
fn a_clip_that_changed_is_not_copied_and_a_stale_part_is_replaced() {
    let dir = TempDir::new("clips-changed");
    let clip = dir.path().join("clip.mp4");
    put(&clip, b"whole");
    let into = dir.path().join("Replay");
    put(
        &into.join("clip.mp4.copying"),
        b"left by a power cut, longer",
    );
    let copy = |bytes| {
        let (_keep, cancel) = cancellation_pair();
        let listed = OtherClip {
            path: clip.clone(),
            game: None,
            bytes,
        };
        FsOtherProgramClips::default().copy(&listed, &into, &mut |_| {}, &cancel)
    };
    assert_eq!(copy(4), Err(ClipImportError::ClipUnreadable));
    assert_eq!(copy(5), Ok(into.join("clip.mp4")));
    assert_eq!(names(&tree(&into)), ["clip.mp4"]);
    fs::remove_file(&clip).unwrap();
    assert_eq!(copy(5), Err(ClipImportError::ClipUnreadable));
}

/// A link to `target` at `link`: a junction on Windows, which needs no
/// privilege.
fn link_folder(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            // Its own separators only: `/` starts an option.
            .arg(link.components().collect::<PathBuf>())
            .arg(target.components().collect::<PathBuf>())
            .output()
            .is_ok_and(|output| output.status.success())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
}

#[test]
fn a_link_out_of_the_folder_is_not_followed() {
    let dir = TempDir::new("clips-links");
    let outside = dir.path().join("private");
    put(&outside.join("secret.mp4"), b"secret");
    let medal = dir.path().join("Medal");
    put(&medal.join("Clips/mine.mp4"), b"mine");
    let link = medal.join("Clips/Game");
    assert!(link_folder(&outside, &link));
    let files = FsOtherProgramClips::in_places(vec![link.clone(), medal.clone()]);
    let found = files.list(&medal).unwrap();
    assert_eq!(found.clips.len(), 1, "{found:?}");
    assert_eq!(files.found(), Some(medal), "a link is no usual place");
    // The link goes, never what it leads to.
    fs::remove_dir(&link)
        .or_else(|_| fs::remove_file(&link))
        .unwrap();
}

#[test]
fn the_folder_of_our_clips_is_never_its_own_source() {
    let dir = TempDir::new("clips-own");
    let into = dir.path().join("Videos/Replay");
    put(&into.join("Game/clip.mp4"), b"clip");
    let import = import(&into);
    for folder in [&into, &into.join("Game"), &dir.path().join("Videos")] {
        assert_eq!(import.look(folder), Err(ClipImportError::OwnFolder));
    }
    assert_eq!(
        import.look(&dir.path().join("missing")),
        Err(ClipImportError::Unreadable)
    );
}
