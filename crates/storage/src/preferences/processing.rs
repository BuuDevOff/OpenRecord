//! What the preferences file keeps about the graphics card and the threads
//! (ADR-0345): the field `processing`, added in version 30.

use openrecord_application::ports::graphics_cards::GraphicsCardId;
use openrecord_application::ports::preferences::ProcessingPreferences;
use serde::{Deserialize, Serialize};

use super::DecodeError;

/// [`ProcessingPreferences`] as stored.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredProcessing {
    #[serde(default)]
    graphics_card: Option<StoredCard>,
    #[serde(default)]
    software_threads: Option<u8>,
}

/// [`GraphicsCardId`] as stored.
#[derive(Debug, Serialize, Deserialize)]
struct StoredCard {
    vendor_id: u32,
    device_id: u32,
    copy: u8,
}

/// `processing` as stored, `None` while both are automatic.
pub(super) fn encode_processing(processing: ProcessingPreferences) -> Option<StoredProcessing> {
    (processing != ProcessingPreferences::default()).then(|| StoredProcessing {
        graphics_card: processing.graphics_card.map(|card| StoredCard {
            vendor_id: card.vendor_id,
            device_id: card.device_id,
            copy: card.copy,
        }),
        software_threads: processing.software_threads.map(std::num::NonZeroU8::get),
    })
}

/// What `stored` holds. No thread, or more than are given, or a card no
/// list holds makes the file corrupt, like every other field.
pub(super) fn decode_processing(
    stored: Option<StoredProcessing>,
) -> Result<ProcessingPreferences, DecodeError> {
    let Some(stored) = stored else {
        return Ok(ProcessingPreferences::default());
    };
    let software_threads = stored
        .software_threads
        .map(|threads| std::num::NonZeroU8::new(threads).ok_or(DecodeError::Corrupt))
        .transpose()?;
    let processing = ProcessingPreferences {
        graphics_card: stored.graphics_card.map(|card| GraphicsCardId {
            vendor_id: card.vendor_id,
            device_id: card.device_id,
            copy: card.copy,
        }),
        software_threads,
    };
    if processing.is_valid() {
        Ok(processing)
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::num::NonZeroU8;
    use std::path::Path;

    use openrecord_application::ports::preferences::PreferencesStore;

    use super::super::{decode, JsonPreferencesStore, VERSION};
    use super::*;
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_version_29_file_loads_and_keeps_the_graphics_card_and_the_threads() {
        let dir = TempDir::new("prefs-v29");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":29,"check_for_updates":false,"upkeep":{"keep_days":30}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(
            store.processing().unwrap(),
            ProcessingPreferences::default()
        );

        let chosen = ProcessingPreferences {
            graphics_card: Some(GraphicsCardId {
                vendor_id: 0x10DE,
                device_id: 0x2684,
                copy: 1,
            }),
            software_threads: NonZeroU8::new(4),
        };
        store.save_processing(chosen).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.processing().unwrap(), chosen);
        assert_eq!(store.keep_days().unwrap(), Some(30));
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");

        // What is not valid is refused and changes nothing.
        let refused = ProcessingPreferences {
            software_threads: NonZeroU8::new(65),
            ..chosen
        };
        assert!(store.save_processing(refused).is_err());
        assert_eq!(store.processing().unwrap(), chosen);

        // Back to automatic, nothing is left in the file.
        store
            .save_processing(ProcessingPreferences::default())
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"processing\": null"), "{text}");
    }

    #[test]
    fn a_card_or_threads_that_are_not_valid_make_the_file_corrupt() {
        let read = |processing: &str| {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":30,"processing":{processing}}}"#
            );
            decode(text.as_bytes()).map(|saved| saved.processing)
        };
        for processing in [
            r#"{"software_threads":0}"#,
            r#"{"software_threads":65}"#,
            r#"{"software_threads":-1}"#,
            r#"{"graphics_card":{"vendor_id":1,"device_id":2,"copy":16}}"#,
            r#"{"graphics_card":{"vendor_id":1,"device_id":2}}"#,
        ] {
            assert_eq!(
                read(processing).err(),
                Some(DecodeError::Corrupt),
                "{processing}"
            );
        }
        let threads = read(r#"{"software_threads":64}"#).unwrap();
        assert_eq!(threads.software_threads, NonZeroU8::new(64));
        assert_eq!(threads.graphics_card, None);
    }
}
