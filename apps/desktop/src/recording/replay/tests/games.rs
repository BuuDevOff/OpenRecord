//! Clips named after the game they show, and sorted by it (ADR-0389),
//! listed again by the real library.

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::stand_ins::{InMemoryClipBook, InMemoryFrontPrograms};

use super::*;

fn saver_of(
    dir: &Path,
) -> (
    ReplaySaver,
    Arc<InMemoryFrontPrograms>,
    Arc<InMemoryPreferencesStore>,
) {
    let front = Arc::new(InMemoryFrontPrograms::default());
    let games = GameWatch::new(
        Arc::clone(&front) as _,
        Arc::new(InMemoryClipBook::default()),
    );
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let saver = ReplaySaver::new(
        outputs_with(Some(real_clip())),
        folder(dir, RecordingContainer::Matroska),
        space(PLENTY),
        Arc::new(openrecord_muxing::Muxer::default()),
    )
    .with_clip_choices(Arc::clone(&preferences) as _)
    .with_games(Some(Arc::new(games)));
    (saver, front, preferences)
}

#[test]
fn a_clip_takes_the_name_of_the_game_in_front() {
    let dir = Scratch::new("game-name");
    let (saver, front, _) = saver_of(&dir.0);
    let names = |saved: SavedReplay| {
        assert_eq!(saved.path.parent(), Some(dir.0.as_path()));
        saved
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    front.show("bg3.exe");
    assert_eq!(
        names(saver.save().unwrap()),
        "Replay 2026-12-22 14-03-05 Baldur's Gate 3.mkv"
    );
    assert_eq!(
        names(saver.save().unwrap()),
        "Replay 2026-12-22 14-03-05-2 Baldur's Gate 3.mkv"
    );
    // A browser is no game, but the clip still holds the last one.
    front.show("chrome.exe");
    assert!(names(saver.save().unwrap()).ends_with("-3 Baldur's Gate 3.mkv"));

    let listed = FileRecordingLibrary::default().list(&dir.0, &[]).unwrap();
    assert_eq!(listed.entries.len(), 3);
    for entry in listed.entries {
        assert_eq!(entry.game(), Some("Baldur's Gate 3"));
    }
}

#[test]
fn each_game_has_its_folder_when_asked_and_a_clip_without_one_stays() {
    let dir = Scratch::new("game-folder");
    let (saver, front, preferences) = saver_of(&dir.0);
    preferences
        .save_clip_preferences(&ClipPreferences {
            game_folders: true,
            ..ClipPreferences::default()
        })
        .unwrap();
    let plain = saver.save().unwrap();
    assert_eq!(plain.path.parent(), Some(dir.0.as_path()));
    front.show("hades2.exe");
    let sorted = saver.save().unwrap();
    assert_eq!(sorted.path.parent(), Some(dir.0.join("Hades2").as_path()));
    assert_eq!(
        FileRecordingLibrary::default()
            .list(&dir.0, &[])
            .unwrap()
            .entries
            .len(),
        2,
        "the library looks into it"
    );

    // Something in the way of the folder costs no clip.
    front.show("ori.exe");
    fs::write(dir.0.join("Ori"), b"in the way").unwrap();
    let unsorted = saver.save().unwrap();
    assert_eq!(unsorted.path.parent(), Some(dir.0.as_path()));
}
