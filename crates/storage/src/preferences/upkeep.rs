//! What the preferences file keeps about Open Record's own files
//! (ADR-0344): the field `upkeep`, added in version 29.

use std::path::PathBuf;

use openrecord_application::ports::preferences::{is_valid_keep_days, is_valid_reserve_mib};
use serde::{Deserialize, Serialize};

use super::{decode_folder, encode_folder, DecodeError};

/// The folder of repaired copies, the reserve and the retention, once
/// read. `None` for what the user did not choose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Upkeep {
    pub(super) copies_folder: Option<PathBuf>,
    pub(super) reserve_mib: Option<u32>,
    pub(super) keep_days: Option<u32>,
}

/// [`Upkeep`] as stored.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredUpkeep {
    #[serde(default)]
    repaired_copies_folder: Option<String>,
    #[serde(default)]
    emergency_reserve_mib: Option<u32>,
    #[serde(default)]
    keep_days: Option<u32>,
}

/// `upkeep` as stored, `None` while nothing was chosen.
pub(super) fn encode_upkeep(upkeep: &Upkeep) -> serde_json::Result<Option<StoredUpkeep>> {
    if *upkeep == Upkeep::default() {
        return Ok(None);
    }
    Ok(Some(StoredUpkeep {
        repaired_copies_folder: encode_folder(upkeep.copies_folder.as_ref())?,
        emergency_reserve_mib: upkeep.reserve_mib,
        keep_days: upkeep.keep_days,
    }))
}

/// What `stored` holds. A relative folder, a reserve or a time out of
/// bounds makes the file corrupt, like every other field.
pub(super) fn decode_upkeep(stored: Option<StoredUpkeep>) -> Result<Upkeep, DecodeError> {
    let Some(stored) = stored else {
        return Ok(Upkeep::default());
    };
    if stored
        .emergency_reserve_mib
        .is_some_and(|mib| !is_valid_reserve_mib(mib))
        || stored
            .keep_days
            .is_some_and(|days| !is_valid_keep_days(days))
    {
        return Err(DecodeError::Corrupt);
    }
    Ok(Upkeep {
        copies_folder: decode_folder(stored.repaired_copies_folder)?,
        reserve_mib: stored.emergency_reserve_mib,
        keep_days: stored.keep_days,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use openrecord_application::ports::preferences::PreferencesStore;

    use super::super::{decode, DecodeError, JsonPreferencesStore, VERSION};
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_version_28_file_loads_and_keeps_the_choices_about_open_records_files() {
        let dir = TempDir::new("prefs-v28");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":28,"check_for_updates":false,"recovery":{"scan_at_start":false}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.repaired_copies_folder().unwrap(), None);
        assert_eq!(store.emergency_reserve_mib().unwrap(), None);
        assert_eq!(store.keep_days().unwrap(), None);

        // Each is saved alone and keeps the others.
        let copies = dir.path().join("Repaired");
        store.save_repaired_copies_folder(Some(&copies)).unwrap();
        store.save_emergency_reserve_mib(Some(512)).unwrap();
        store.save_keep_days(Some(30)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.repaired_copies_folder().unwrap(), Some(copies));
        assert_eq!(store.emergency_reserve_mib().unwrap(), Some(512));
        assert_eq!(store.keep_days().unwrap(), Some(30));
        assert!(!store.checks_for_updates().unwrap());
        assert!(!store.recovery_preferences().unwrap().unwrap().scan_at_start);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");
        assert!(text.contains("\"emergency_reserve_mib\": 512"), "{text}");

        // What is not valid is refused and changes nothing.
        assert!(store
            .save_repaired_copies_folder(Some(Path::new("Repaired")))
            .is_err());
        assert!(store.save_emergency_reserve_mib(Some(1)).is_err());
        assert!(store.save_keep_days(Some(0)).is_err());
        assert_eq!(store.emergency_reserve_mib().unwrap(), Some(512));
        assert_eq!(store.keep_days().unwrap(), Some(30));

        // Back to the defaults, nothing is left in the file.
        store.save_repaired_copies_folder(None).unwrap();
        store.save_emergency_reserve_mib(None).unwrap();
        store.save_keep_days(None).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"upkeep\": null"), "{text}");
    }

    #[test]
    fn choices_about_open_records_files_that_are_not_valid_make_the_file_corrupt() {
        for upkeep in [
            r#"{"repaired_copies_folder":"Repaired"}"#,
            r#"{"emergency_reserve_mib":63}"#,
            r#"{"emergency_reserve_mib":4097}"#,
            r#"{"keep_days":0}"#,
            r#"{"keep_days":366}"#,
            r#"{"keep_days":-1}"#,
        ] {
            let text =
                format!(r#"{{"format":"openrecord.preferences","version":29,"upkeep":{upkeep}}}"#);
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{upkeep}"
            );
        }
        let valid =
            r#"{"format":"openrecord.preferences","version":29,"upkeep":{"keep_days":365}}"#;
        assert_eq!(
            decode(valid.as_bytes()).unwrap().upkeep.keep_days,
            Some(365)
        );
    }
}
