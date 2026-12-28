//! The Instant Delay profile, where the delayed content waits and its
//! budgets, as the preferences file stores them (ADR-0302): the field
//! `delay_policy`, added in version 25.

use openrecord_application::ports::preferences::{
    DelayFailure, DelayPolicyPreferences, DelayProfile, DelayStorageMode,
};
use serde::{Deserialize, Serialize};

use super::{name_of, value_of, DecodeError};

/// The policy as stored.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredDelayPolicy {
    profile: String,
    storage: String,
    memory_mib: u32,
    disk_gib: Option<u32>,
    /// The three below are missing before version 28: a lower delay at
    /// once, nothing saved, a fault filled.
    #[serde(default)]
    gradual: bool,
    #[serde(default)]
    save_skipped: bool,
    #[serde(default)]
    failure: Option<String>,
    /// Missing before version 36: on, as every version before wrote.
    #[serde(default)]
    performance: Option<bool>,
}

const FAILURES: [(DelayFailure, &str); 2] =
    [(DelayFailure::Fill, "fill"), (DelayFailure::Stop, "stop")];

const PROFILES: [(DelayProfile, &str); 3] = [
    (DelayProfile::Competitive, "competitive"),
    (DelayProfile::Balanced, "balanced"),
    (DelayProfile::Cinematic, "cinematic"),
];

const STORAGE: [(DelayStorageMode, &str); 3] = [
    (DelayStorageMode::Disk, "disk"),
    (DelayStorageMode::Hybrid, "hybrid"),
    (DelayStorageMode::Memory, "memory"),
];

/// `policy` as stored.
pub(super) fn encode_delay_policy(policy: DelayPolicyPreferences) -> StoredDelayPolicy {
    StoredDelayPolicy {
        profile: name_of(&PROFILES, policy.profile).to_owned(),
        storage: name_of(&STORAGE, policy.storage).to_owned(),
        memory_mib: policy.memory_mib,
        disk_gib: policy.disk_gib,
        gradual: policy.gradual,
        save_skipped: policy.save_skipped,
        failure: Some(name_of(&FAILURES, policy.failure).to_owned()),
        performance: Some(policy.performance),
    }
}

/// The policy `stored` holds, `None` when nothing is stored. An unknown
/// name or a budget out of bounds makes the file corrupt, like every other
/// field.
pub(super) fn decode_delay_policy(
    stored: Option<&StoredDelayPolicy>,
) -> Result<Option<DelayPolicyPreferences>, DecodeError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let policy = DelayPolicyPreferences {
        profile: value_of(&PROFILES, &stored.profile)?,
        storage: value_of(&STORAGE, &stored.storage)?,
        memory_mib: stored.memory_mib,
        disk_gib: stored.disk_gib,
        gradual: stored.gradual,
        save_skipped: stored.save_skipped,
        failure: match &stored.failure {
            None => DelayFailure::Fill,
            Some(name) => value_of(&FAILURES, name)?,
        },
        performance: stored.performance.unwrap_or(true),
    };
    if policy.is_valid() {
        Ok(Some(policy))
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use openrecord_application::ports::preferences::{
        DelayFailure, DelayPolicyPreferences, DelayPreferences, DelayProfile, DelayStorageMode,
        PreferencesStore,
    };
    use openrecord_domain::stream::delay::StreamDelay;

    use super::super::{decode, DecodeError, JsonPreferencesStore, VERSION};
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &std::path::Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    const POLICY: DelayPolicyPreferences = DelayPolicyPreferences {
        profile: DelayProfile::Balanced,
        storage: DelayStorageMode::Hybrid,
        memory_mib: 512,
        disk_gib: Some(4),
        gradual: true,
        save_skipped: true,
        failure: DelayFailure::Stop,
        performance: false,
    };

    #[test]
    fn a_version_24_file_gains_the_policy_and_the_shortcut_of_a_preset() {
        let dir = TempDir::new("prefs-v24");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":24,"check_for_updates":false,"instant_delay":{"seconds":90,"unit":"seconds","confirm_large_drop":false,"presets":[{"name":"Ranked","seconds":120}]}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.delay_policy().unwrap(), None);
        let mut settings = store.delay_preferences().unwrap().unwrap();
        assert_eq!(settings.presets[0].keys, None, "no shortcut in version 24");
        settings.set_preset_keys(0, Some("ctrl-alt-1")).unwrap();
        store.save_delay_preferences(&settings).unwrap();
        store.save_delay_policy(POLICY).unwrap();
        assert!(store
            .save_delay_policy(DelayPolicyPreferences {
                memory_mib: 0,
                ..POLICY
            })
            .is_err());
        assert_eq!(store.delay_policy().unwrap(), Some(POLICY), "unchanged");
        drop(store);
        let store = open(&path);
        assert_eq!(store.delay_policy().unwrap(), Some(POLICY));
        assert_eq!(store.delay_preferences().unwrap(), Some(settings));
        assert!(!store.checks_for_updates().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");
        assert!(text.contains("\"storage\": \"hybrid\""), "{text}");
        assert!(text.contains("\"keys\": \"ctrl-alt-1\""), "{text}");
    }

    #[test]
    fn a_version_25_policy_reads_with_a_fault_filled_and_a_lowering_at_once() {
        let text = r#"{"format":"openrecord.preferences","version":25,"delay_policy":{"profile":"balanced","storage":"memory","memory_mib":64,"disk_gib":null}}"#;
        assert_eq!(
            decode(text.as_bytes()).unwrap().delay_policy,
            Some(DelayPolicyPreferences {
                profile: DelayProfile::Balanced,
                storage: DelayStorageMode::Memory,
                memory_mib: 64,
                ..DelayPolicyPreferences::DEFAULT
            })
        );
    }

    #[test]
    fn a_policy_or_a_preset_shortcut_that_is_not_valid_makes_the_file_corrupt() {
        for policy in [
            r#"{"profile":"fast","storage":"disk","memory_mib":256,"disk_gib":null}"#,
            r#"{"profile":"balanced","storage":"tape","memory_mib":256,"disk_gib":null}"#,
            r#"{"profile":"balanced","storage":"disk","memory_mib":1,"disk_gib":null}"#,
            r#"{"profile":"balanced","storage":"disk","memory_mib":256,"disk_gib":0}"#,
            r#"{"profile":"balanced","storage":"disk"}"#,
            r#"{"profile":"balanced","storage":"disk","memory_mib":256,"disk_gib":null,"failure":"live"}"#,
        ] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":25,"delay_policy":{policy}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{policy}"
            );
        }
        for presets in [
            r#"[{"name":"A","seconds":1,"keys":""}]"#,
            r#"[{"name":"A","seconds":1,"keys":"f5"},{"name":"B","seconds":2,"keys":"f5"}]"#,
        ] {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":25,"instant_delay":{{"seconds":0,"unit":"seconds","confirm_large_drop":true,"presets":{presets}}}}}"#
            );
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{presets}"
            );
        }
        let kept = DelayPreferences {
            target: StreamDelay::OFF,
            ..DelayPreferences::DEFAULT
        };
        let valid = r#"{"format":"openrecord.preferences","version":25,"instant_delay":{"seconds":0,"unit":"seconds","confirm_large_drop":true,"presets":[]}}"#;
        assert_eq!(decode(valid.as_bytes()).unwrap().delay, Some(kept));
    }
}
