use super::*;
use crate::test_support::TempDir;

fn absolute(name: &str) -> PathBuf {
    std::path::absolute(name).expect("an absolute path")
}

/// One recording of each kind of target, each with other settings.
fn sample() -> SavedSourceRecordings {
    let (scene, item) = (SceneId::from_raw(3), SceneItemId::from_raw(12));
    let targets = [
        SourceTarget::Canvas(CanvasId::from_raw(1)),
        SourceTarget::Scene(scene),
        SourceTarget::Group { scene, item },
        SourceTarget::Source(SourceId::from_raw(7)),
        SourceTarget::FilteredSource { scene, item },
    ];
    let key = || Some(CollectionKey::new("collection-000001"));
    let mut recordings: Vec<SourceRecording> = targets
        .into_iter()
        .zip(1..)
        .map(|(target, id)| {
            let id = SourceRecordingId::from_raw(id);
            let collection = target.is_of_a_collection().then(key).flatten();
            SourceRecording::new(id, format!("Nº {}", id.get()), target, collection)
        })
        .collect();
    recordings[1].video = SourceVideo {
        size: Size::new(720, 1280),
        frame_rate: FrameRate {
            num: 30_000,
            den: 1001,
        },
        codec: StreamCodec::Av1,
        encoder: EncoderPlace::Processor,
        rate: SourceRate::Kbps(4_000),
    };
    recordings[1].container = RecordingContainer::WebM;
    recordings[1].tracks = RecordedTracks::only([]);
    recordings[2].tracks = RecordedTracks::only([AudioTrackId::from_raw(2)]);
    recordings[3].folder = Some(absolute("cameras"));
    recordings[3].shortcut = Some("ctrl-alt-1".to_owned());
    recordings[4].with_main = true;
    SavedSourceRecordings {
        recordings,
        past_folders: vec![absolute("before")],
    }
}

fn open(path: &Path) -> OpenedSourceRecordings {
    JsonSourceRecordings::open(path).expect("it opens")
}

#[test]
fn everything_comes_back_after_a_restart() {
    let dir = TempDir::new("source-recordings");
    let path = dir.path().join("sub").join(SOURCE_RECORDINGS_FILE);
    let opened = open(&path);
    assert_eq!(opened.unread, None);
    assert_eq!(
        opened.store.load().unwrap(),
        SavedSourceRecordings::default()
    );
    assert!(!path.exists(), "opening writes nothing");
    opened.store.save(&sample()).unwrap();
    let again = open(&path);
    assert_eq!(again.unread, None);
    assert_eq!(again.store.load().unwrap(), sample());
}

#[test]
fn a_file_that_is_not_read_is_kept_beside_the_next_save() {
    let newer = format!(r#"{{"format":"{FORMAT}","version":9,"recordings":[]}}"#);
    for (text, unread) in [
        ("not json", Unread::Corrupt),
        (r#"{"format":"other","version":1}"#, Unread::Corrupt),
        (newer.as_str(), Unread::OtherVersion(9)),
    ] {
        let dir = TempDir::new("source-recordings-unread");
        let path = dir.path().join(SOURCE_RECORDINGS_FILE);
        fs::write(&path, text).unwrap();
        let opened = open(&path);
        assert_eq!(opened.unread, Some(unread), "{text}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "left as it was");
        opened.store.save(&sample()).unwrap();
        let copies = fs::read_dir(dir.path())
            .unwrap()
            .filter(|entry| {
                let path = entry.as_ref().unwrap().path();
                fs::read_to_string(path).unwrap() == text
            })
            .count();
        assert_eq!(copies, 1, "{text}");
    }
}

#[test]
fn what_is_not_valid_is_neither_saved_nor_read() {
    let dir = TempDir::new("source-recordings-invalid");
    let path = dir.path().join(SOURCE_RECORDINGS_FILE);
    let opened = open(&path);
    let mut twice = sample();
    twice.recordings[1].id = twice.recordings[0].id;
    assert!(opened.store.save(&twice).is_err());
    assert!(!path.exists());
    fs::write(&path, encode(&twice).unwrap()).unwrap();
    assert_eq!(open(&path).unread, Some(Unread::Corrupt));
}
