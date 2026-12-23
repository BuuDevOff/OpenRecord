//! What Instant Delay plays beside the delayed content, as the preferences
//! file stores it (ADR-0301): the field `delay_effects`.

use std::path::PathBuf;

use openrecord_application::ports::preferences::{DelayEffectsPreferences, DelayFiller};
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_domain::ids::SceneId;
use serde::{Deserialize, Serialize};

use super::DecodeError;

/// The filler as stored: its kind, and what the kind names.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StoredFiller {
    Replay,
    Media {
        file: String,
    },
    Scene {
        id: u64,
        /// The key of its collection. Without it, the scene is not played
        /// while a collection of the library is open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        collection: Option<String>,
    },
}

/// The effects as stored.
#[derive(Debug, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // the user's own switches, each apart
pub(super) struct StoredDelayEffects {
    filler: StoredFiller,
    smart_replays: bool,
    broadcast_only: bool,
    max_replays: u8,
    replay_sign: bool,
    slow_motion_percent: Option<u16>,
    catch_up_percent: Option<u16>,
    skip_marked: bool,
}

/// `effects` as stored; `None` when the filler's path is not UTF-8, which
/// JSON cannot hold.
pub(super) fn encode_delay_effects(
    effects: &DelayEffectsPreferences,
) -> Option<StoredDelayEffects> {
    let filler = match &effects.filler {
        DelayFiller::Replay => StoredFiller::Replay,
        DelayFiller::Media(path) => StoredFiller::Media {
            file: path.to_str()?.to_owned(),
        },
        DelayFiller::Scene { scene, collection } => StoredFiller::Scene {
            id: scene.get(),
            collection: collection.as_ref().map(|key| key.as_str().to_owned()),
        },
    };
    Some(StoredDelayEffects {
        filler,
        smart_replays: effects.smart_replays,
        broadcast_only: effects.broadcast_only,
        max_replays: effects.max_replays,
        replay_sign: effects.replay_sign,
        slow_motion_percent: effects.slow_motion,
        catch_up_percent: effects.catch_up,
        skip_marked: effects.skip_marked,
    })
}

/// The effects `stored` holds, `None` when nothing is stored. A value out
/// of bounds or a relative path makes the file corrupt, like every other
/// field.
pub(super) fn decode_delay_effects(
    stored: Option<&StoredDelayEffects>,
) -> Result<Option<DelayEffectsPreferences>, DecodeError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    let effects = DelayEffectsPreferences {
        filler: match &stored.filler {
            StoredFiller::Replay => DelayFiller::Replay,
            StoredFiller::Media { file } => DelayFiller::Media(PathBuf::from(file)),
            StoredFiller::Scene { id, collection } => DelayFiller::Scene {
                scene: SceneId::from_raw(*id),
                collection: collection.as_ref().map(CollectionKey::new),
            },
        },
        smart_replays: stored.smart_replays,
        broadcast_only: stored.broadcast_only,
        max_replays: stored.max_replays,
        replay_sign: stored.replay_sign,
        slow_motion: stored.slow_motion_percent,
        catch_up: stored.catch_up_percent,
        skip_marked: stored.skip_marked,
    };
    if effects.is_valid() {
        Ok(Some(effects))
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

    fn open(path: &std::path::Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    /// A full path of this system.
    fn file() -> PathBuf {
        std::env::temp_dir().join("brb.mp4")
    }

    fn effects(filler: DelayFiller) -> DelayEffectsPreferences {
        DelayEffectsPreferences {
            filler,
            broadcast_only: false,
            max_replays: 4,
            replay_sign: true,
            slow_motion: Some(50),
            catch_up: Some(125),
            ..DelayEffectsPreferences::DEFAULT
        }
    }

    #[test]
    fn the_effects_are_kept_with_every_filler_and_read_as_none_before() {
        let dir = TempDir::new("prefs-delay-effects");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":25,"check_for_updates":false}"#,
        )
        .unwrap();
        assert_eq!(open(&path).delay_effects().unwrap(), None);
        for filler in [
            DelayFiller::Replay,
            DelayFiller::Media(file()),
            DelayFiller::Scene {
                scene: SceneId::from_raw(7),
                collection: None,
            },
            DelayFiller::Scene {
                scene: SceneId::from_raw(7),
                collection: Some(CollectionKey::new("stream-0001")),
            },
        ] {
            let chosen = effects(filler);
            open(&path).save_delay_effects(&chosen).unwrap();
            let store = open(&path);
            assert_eq!(store.delay_effects().unwrap(), Some(chosen.clone()));
            assert!(!store.checks_for_updates().unwrap(), "the rest is kept");
            let refused = DelayEffectsPreferences {
                catch_up: Some(1_000),
                ..chosen.clone()
            };
            assert!(store.save_delay_effects(&refused).is_err());
            assert_eq!(store.delay_effects().unwrap(), Some(chosen), "unchanged");
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");
        assert!(text.contains("\"kind\": \"scene\""), "{text}");
        assert!(text.contains("\"collection\": \"stream-0001\""), "{text}");
    }

    #[test]
    fn effects_that_are_not_valid_make_the_file_corrupt() {
        let valid = r#"{"filler":{"kind":"replay"},"smart_replays":true,"broadcast_only":true,"max_replays":2,"replay_sign":false,"slow_motion_percent":null,"catch_up_percent":null,"skip_marked":true}"#;
        let with = |effects: &str| {
            let text = format!(
                r#"{{"format":"openrecord.preferences","version":{VERSION},"delay_effects":{effects}}}"#
            );
            decode(text.as_bytes()).map(|saved| saved.delay_effects)
        };
        assert_eq!(with(valid), Ok(Some(DelayEffectsPreferences::DEFAULT)));
        // As written before the collection was kept with the scene.
        let old = valid.replace(r#""kind":"replay""#, r#""kind":"scene","id":5"#);
        assert_eq!(
            with(&old).unwrap().unwrap().filler,
            DelayFiller::Scene {
                scene: SceneId::from_raw(5),
                collection: None,
            }
        );
        for (from, to) in [
            (r#""kind":"replay""#, r#""kind":"advert""#),
            (r#""kind":"replay""#, r#""kind":"media","file":"brb.png""#),
            (r#""kind":"replay""#, r#""kind":"scene""#),
            (r#""max_replays":2"#, r#""max_replays":200"#),
            (
                r#""slow_motion_percent":null"#,
                r#""slow_motion_percent":150"#,
            ),
            (r#""catch_up_percent":null"#, r#""catch_up_percent":50"#),
            (r#""skip_marked":true"#, r#""skip_marks":true"#),
        ] {
            let changed = valid.replace(from, to);
            assert_ne!(changed, valid);
            assert_eq!(with(&changed).err(), Some(DecodeError::Corrupt), "{to}");
        }
    }
}
