//! Which delay each destination plays and the Competitive Protection
//! minimum, as the preferences file stores them (ADR-0282): the field
//! `delay_plan`, added in version 24.

use openrecord_application::ports::preferences::{DelayPlanPreferences, DestinationDelaySetting};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::StreamDelay;
use serde::{Deserialize, Serialize};

use super::DecodeError;

/// The plan as stored: delays in whole seconds, destinations by id.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredDelayPlan {
    per_destination: bool,
    minimum_seconds: u32,
    destinations: Vec<StoredDestinationDelay>,
}

/// What the user set for one destination.
#[derive(Debug, Serialize, Deserialize)]
struct StoredDestinationDelay {
    id: u64,
    seconds: u32,
    below_minimum_allowed: bool,
    /// Whether Competitive Protection covers it, `null` as its platform
    /// says. Missing before version 26.
    #[serde(default)]
    protected: Option<bool>,
}

/// `plan` as stored.
pub(super) fn encode_delay_plan(plan: &DelayPlanPreferences) -> StoredDelayPlan {
    StoredDelayPlan {
        per_destination: plan.per_destination,
        minimum_seconds: plan.minimum.seconds(),
        destinations: plan
            .destinations
            .iter()
            .map(|setting| StoredDestinationDelay {
                id: setting.destination.get(),
                seconds: setting.delay.seconds(),
                below_minimum_allowed: setting.below_minimum_allowed,
                protected: setting.protected,
            })
            .collect(),
    }
}

/// The plan `stored` holds, `None` when nothing is stored. A delay outside
/// 0 to 1200 seconds, or a plan that is not
/// [valid](DelayPlanPreferences::is_valid), makes the file corrupt, like
/// every other field.
pub(super) fn decode_delay_plan(
    stored: Option<&StoredDelayPlan>,
) -> Result<Option<DelayPlanPreferences>, DecodeError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let delay = |seconds| StreamDelay::from_seconds(seconds).map_err(|_| DecodeError::Corrupt);
    let plan = DelayPlanPreferences {
        per_destination: stored.per_destination,
        minimum: delay(stored.minimum_seconds)?,
        destinations: stored
            .destinations
            .iter()
            .map(|setting| {
                Ok(DestinationDelaySetting {
                    destination: DestinationId::from_raw(setting.id),
                    delay: delay(setting.seconds)?,
                    below_minimum_allowed: setting.below_minimum_allowed,
                    protected: setting.protected,
                })
            })
            .collect::<Result<_, DecodeError>>()?,
    };
    if plan.is_valid() {
        Ok(Some(plan))
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use openrecord_application::ports::preferences::{
        DelayPlanPreferences, DestinationDelaySetting, PreferencesStore,
    };
    use openrecord_domain::ids::DestinationId;
    use openrecord_domain::stream::delay::StreamDelay;

    use super::super::{decode, DecodeError, JsonPreferencesStore};
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &std::path::Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    fn plan() -> DelayPlanPreferences {
        DelayPlanPreferences {
            per_destination: true,
            minimum: StreamDelay::from_seconds(120).unwrap(),
            destinations: vec![
                DestinationDelaySetting {
                    destination: DestinationId::from_raw(3),
                    delay: StreamDelay::from_seconds(300).unwrap(),
                    below_minimum_allowed: false,
                    protected: Some(false),
                },
                DestinationDelaySetting {
                    destination: DestinationId::from_raw(7),
                    delay: StreamDelay::OFF,
                    below_minimum_allowed: true,
                    protected: None,
                },
            ],
        }
    }

    #[test]
    fn a_version_23_file_reads_with_no_plan_and_keeps_one_once_saved() {
        let dir = TempDir::new("prefs-v23");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":23,"check_for_updates":false,"system_notifications":false}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.delay_plan().unwrap(), None);
        store.save_delay_plan(&plan()).unwrap();
        let mut twice = plan();
        twice.destinations.push(twice.destinations[0]);
        assert!(store.save_delay_plan(&twice).is_err());
        assert_eq!(store.delay_plan().unwrap(), Some(plan()), "unchanged");
        drop(store);
        let store = open(&path);
        assert_eq!(store.delay_plan().unwrap(), Some(plan()));
        assert!(!store.system_notifications().unwrap());
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains(&format!("\"version\": {}", super::super::VERSION)),
            "{text}"
        );
        assert!(text.contains("\"minimum_seconds\": 120"), "{text}");
        assert!(text.contains("\"below_minimum_allowed\": true"), "{text}");
        assert!(text.contains("\"protected\": false"), "{text}");
        assert!(text.contains("\"protected\": null"), "{text}");
    }

    #[test]
    fn a_file_larger_than_any_this_build_writes_is_set_aside_unread() {
        let dir = TempDir::new("prefs-too-large");
        let path = dir.path().join(PREFERENCES_FILE);
        let mut text = br#"{"format":"openrecord.preferences","version":24,"language":""#.to_vec();
        text.resize(usize::try_from(super::super::MAX_FILE_BYTES).unwrap(), b'a');
        text.extend_from_slice(br#""}"#);
        fs::write(&path, &text).unwrap();
        let opened = JsonPreferencesStore::open(&path).unwrap();
        assert!(opened.set_aside.is_some(), "read as corrupt");
        assert_eq!(opened.store.delay_plan().unwrap(), None);
    }

    #[test]
    fn a_plan_that_is_not_valid_makes_the_file_corrupt() {
        for delay_plan in [
            r#"{"per_destination":true,"minimum_seconds":1201,"destinations":[]}"#,
            r#"{"per_destination":true,"minimum_seconds":0,"destinations":[{"id":1,"seconds":1201,"below_minimum_allowed":false}]}"#,
            r#"{"per_destination":true,"minimum_seconds":0,"destinations":[{"id":1,"seconds":5,"below_minimum_allowed":false},{"id":1,"seconds":6,"below_minimum_allowed":false}]}"#,
            r#"{"per_destination":true,"minimum_seconds":-1,"destinations":[]}"#,
            "30",
        ] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":24,"delay_plan":{delay_plan}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{delay_plan}"
            );
        }
        // Version 25 did not say who is covered: as the platform says.
        let earlier = r#"{"format":"openrecord.preferences","version":25,"delay_plan":{"per_destination":false,"minimum_seconds":60,"destinations":[{"id":1,"seconds":5,"below_minimum_allowed":true}]}}"#;
        let earlier = decode(earlier.as_bytes()).unwrap().delay_plan.unwrap();
        assert_eq!(earlier.destinations[0].protected, None);
        assert!(earlier.destinations[0].below_minimum_allowed);
        let valid = r#"{"format":"openrecord.preferences","version":24,"delay_plan":{"per_destination":false,"minimum_seconds":1200,"destinations":[]}}"#;
        let saved = decode(valid.as_bytes()).unwrap();
        assert_eq!(
            saved.delay_plan.map(|plan| plan.minimum),
            Some(StreamDelay::MAX)
        );
    }
}
