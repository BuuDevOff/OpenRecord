//! The sources kept live past Instant Delay, as the preferences file
//! stores the user's choice (ADR-0243, ADR-0302): the field `delay_live`.

use openrecord_application::ports::preferences::{DelayLivePreferences, WarnedInput};
use openrecord_application::services::delay_live_audio::KeptLive;
use openrecord_domain::audio_routing::{BusId, InputId};
use openrecord_domain::ids::DestinationId;
use serde::{Deserialize, Serialize};

use super::DecodeError;

/// The choice as stored: inputs, buses and channels by identifier.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredDelayLive {
    kept: Vec<StoredKept>,
    channels: Option<Vec<u64>>,
    warned: Vec<StoredWarned>,
}

/// One source kept live.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredKept {
    Input(u64),
    Bus(u64),
}

/// One input of the warning the user answered.
#[derive(Debug, Serialize, Deserialize)]
struct StoredWarned {
    input: u64,
    name: String,
}

/// `live` as stored.
pub(super) fn encode_delay_live(live: &DelayLivePreferences) -> StoredDelayLive {
    StoredDelayLive {
        kept: live
            .kept
            .iter()
            .map(|kept| match kept {
                KeptLive::Input(id) => StoredKept::Input(id.get()),
                KeptLive::Bus(id) => StoredKept::Bus(id.get()),
            })
            .collect(),
        channels: live
            .channels
            .as_ref()
            .map(|channels| channels.iter().map(|id| id.get()).collect()),
        warned: live
            .warned
            .iter()
            .map(|warned| StoredWarned {
                input: warned.input.get(),
                name: warned.name.clone(),
            })
            .collect(),
    }
}

/// The choice `stored` holds, `None` when nothing is stored. Lists that are
/// not [valid](DelayLivePreferences::is_valid) make the file corrupt, like
/// every other field.
pub(super) fn decode_delay_live(
    stored: Option<StoredDelayLive>,
) -> Result<Option<DelayLivePreferences>, DecodeError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let live = DelayLivePreferences {
        kept: stored
            .kept
            .iter()
            .map(|kept| match kept {
                StoredKept::Input(id) => KeptLive::Input(InputId::from_raw(*id)),
                StoredKept::Bus(id) => KeptLive::Bus(BusId::from_raw(*id)),
            })
            .collect(),
        channels: stored
            .channels
            .map(|channels| channels.into_iter().map(DestinationId::from_raw).collect()),
        warned: stored
            .warned
            .into_iter()
            .map(|warned| WarnedInput {
                input: InputId::from_raw(warned.input),
                name: warned.name,
            })
            .collect(),
    };
    if live.is_valid() {
        Ok(Some(live))
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use openrecord_application::ports::preferences::PreferencesStore;

    use super::super::{decode, JsonPreferencesStore, VERSION};
    use super::*;
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    #[test]
    fn the_choice_is_kept_and_an_older_file_has_none() {
        let dir = TempDir::new("prefs-delay-live");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":25,"check_for_updates":false}"#,
        )
        .unwrap();
        let open = || {
            let opened = JsonPreferencesStore::open(&path).unwrap();
            assert_eq!(opened.set_aside, None);
            opened.store
        };
        let store = open();
        assert_eq!(store.delay_live().unwrap(), None);
        let live = DelayLivePreferences {
            kept: vec![
                KeptLive::Input(InputId::from_raw(2)),
                KeptLive::Bus(BusId::from_raw(5)),
            ],
            channels: Some(vec![DestinationId::from_raw(3)]),
            warned: vec![WarnedInput {
                input: InputId::from_raw(2),
                name: "Headset".into(),
            }],
        };
        store.save_delay_live(&live).unwrap();
        let mut twice = live.clone();
        twice.kept.push(twice.kept[0]);
        assert!(store.save_delay_live(&twice).is_err());
        drop(store);
        let store = open();
        assert_eq!(store.delay_live().unwrap(), Some(live));
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");
    }

    #[test]
    fn lists_that_repeat_themselves_make_the_file_corrupt() {
        for live in [
            r#"{"kept":[{"input":1},{"input":1}],"channels":null,"warned":[]}"#,
            r#"{"kept":[{"output":1}],"channels":null,"warned":[]}"#,
            r#"{"kept":[],"channels":[4,4],"warned":[]}"#,
            r#"{"kept":[]}"#,
        ] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":{VERSION},"delay_live":{live}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{live}"
            );
        }
    }
}
