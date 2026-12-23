//! Tests of the audio buffer sizes file, in temporary folders.

use super::*;
use crate::test_support::TempDir;

fn size(frames: u32, sample_rate: u32) -> BufferSize {
    BufferSize {
        frames,
        sample_rate,
    }
}

fn sizes() -> ChosenBufferSizes {
    ChosenBufferSizes::from([
        (SourceKey(3), size(144, 48_000)),
        (SourceKey(9), size(882, 44_100)),
    ])
}

#[test]
fn a_missing_file_keeps_no_size_and_creates_nothing() {
    let dir = TempDir::new("buffers-missing");
    let path = dir.path().join("sub").join(AUDIO_BUFFERS_FILE);
    let store = JsonBufferSizeStore::new(&path);
    assert!(store.load().unwrap().is_empty());
    assert!(!path.parent().unwrap().exists());
}

#[test]
fn saved_sizes_read_back_the_same_from_a_new_store() {
    let dir = TempDir::new("buffers-round-trip");
    let path = dir.path().join("sub").join(AUDIO_BUFFERS_FILE);
    JsonBufferSizeStore::new(&path).save(&sizes()).unwrap();
    assert_eq!(JsonBufferSizeStore::new(&path).load().unwrap(), sizes());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"format\": \"openrecord.audio-buffers\""));
    assert!(text.ends_with('\n'));
    JsonBufferSizeStore::new(&path)
        .save(&ChosenBufferSizes::new())
        .unwrap();
    assert!(JsonBufferSizeStore::new(&path).load().unwrap().is_empty());
}

#[test]
fn a_refused_file_is_left_as_it_was_and_says_why_without_its_path() {
    let dir = TempDir::new("buffers-refused");
    let path = dir.path().join(AUDIO_BUFFERS_FILE);
    let refused = [
        "not json",
        r#"{"format":"openrecord.studio","version":1,"inputs":[]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":3,"frames":0,"sample_rate":48000}]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":0,"frames":96,"sample_rate":48000}]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":3,"frames":96,"sample_rate":48000},{"input":3,"frames":192,"sample_rate":48000}]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":3,"frames":96000,"sample_rate":48000}]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":3,"frames":96,"sample_rate":0}]}"#,
        r#"{"format":"openrecord.audio-buffers","version":1,"inputs":[{"input":3,"frames":96}]}"#,
    ];
    for text in refused {
        fs::write(&path, text).unwrap();
        let error = JsonBufferSizeStore::new(&path).load().unwrap_err();
        assert!(!error.to_string().contains(&*dir.path().to_string_lossy()));
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "left as it was");
    }
    fs::write(
        &path,
        r#"{"format":"openrecord.audio-buffers","version":2,"inputs":[]}"#,
    )
    .unwrap();
    let error = JsonBufferSizeStore::new(&path).load().unwrap_err();
    assert!(error.to_string().contains("version 2"), "{error}");
    // A save keeps it beside the file it replaces it with.
    let newer = fs::read(&path).unwrap();
    let store = JsonBufferSizeStore::new(&path);
    store.save(&ChosenBufferSizes::new()).unwrap();
    assert_eq!(fs::read(path.with_extension("json.v2")).unwrap(), newer);
    assert!(store.load().unwrap().is_empty());
}

#[test]
fn a_file_past_the_size_limit_is_refused() {
    let dir = TempDir::new("buffers-large");
    let path = dir.path().join(AUDIO_BUFFERS_FILE);
    let large = vec![b' '; usize::try_from(MAX_BYTES).unwrap() + 1];
    fs::write(&path, large).unwrap();
    assert!(JsonBufferSizeStore::new(&path).load().is_err());
}
