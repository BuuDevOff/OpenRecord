//! What the preferences file keeps of the video codec of recordings
//! (ADR-0343): the field `recording_codec`, added in version 31, which may
//! be AV1 since version 32 (ADR-0360) and the usual one by name since
//! version 37 (ADR-0435).

use openrecord_application::ports::recorder::RecordingCodec;

use super::DecodeError;

/// What the usual codec is stored as.
const USUAL: &str = "usual";

/// What AV1 is stored as.
const AV1: &str = "av1";

/// What VP9 is stored as.
const VP9: &str = "vp9";

/// `codec` as stored, `None` for the automatic choice.
pub(super) fn encode_recording_codec(codec: RecordingCodec) -> Option<String> {
    match codec {
        RecordingCodec::Automatic => None,
        RecordingCodec::Usual => Some(USUAL.to_owned()),
        RecordingCodec::Av1 => Some(AV1.to_owned()),
        RecordingCodec::Vp9 => Some(VP9.to_owned()),
    }
}

/// What `stored` names; an unknown codec makes the file corrupt, like
/// every other field.
pub(super) fn decode_recording_codec(stored: Option<&str>) -> Result<RecordingCodec, DecodeError> {
    match stored {
        None => Ok(RecordingCodec::Automatic),
        Some(USUAL) => Ok(RecordingCodec::Usual),
        Some(AV1) => Ok(RecordingCodec::Av1),
        Some(VP9) => Ok(RecordingCodec::Vp9),
        Some(_) => Err(DecodeError::Corrupt),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use openrecord_application::ports::preferences::PreferencesStore;
    use openrecord_application::ports::recorder::{RecordingCodec, RecordingContainer};

    use super::super::{decode, DecodeError, JsonPreferencesStore, VERSION};
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_version_30_file_loads_and_keeps_the_codec_of_recordings() {
        let dir = TempDir::new("prefs-v30");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":30,"check_for_updates":false,"recording_container":"webm"}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.recording_codec().unwrap(), RecordingCodec::Automatic);

        store.save_recording_codec(RecordingCodec::Vp9).unwrap();
        // Another format keeps the choice for when WebM comes back.
        store.save_recording_container(None).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_codec().unwrap(), RecordingCodec::Vp9);
        assert!(!store.checks_for_updates().unwrap());
        store
            .save_recording_container(Some(RecordingContainer::Matroska))
            .unwrap();
        assert_eq!(store.recording_codec().unwrap(), RecordingCodec::Vp9);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");
        assert!(text.contains("\"recording_codec\": \"vp9\""), "{text}");

        store.save_recording_codec(RecordingCodec::Av1).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_codec().unwrap(), RecordingCodec::Av1);

        store.save_recording_codec(RecordingCodec::Usual).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recording_codec().unwrap(), RecordingCodec::Usual);

        // The automatic choice is kept as none.
        store
            .save_recording_codec(RecordingCodec::Automatic)
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"recording_codec\": null"), "{text}");
    }

    #[test]
    fn a_codec_of_recordings_that_is_not_known_makes_the_file_corrupt() {
        for codec in [r#""vp8""#, r#""VP9""#, r#""hevc""#, "9"] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":31,"recording_codec":{codec}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{codec}"
            );
        }
    }
}
