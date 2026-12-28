//! What the preferences file keeps about clips (ADR-0364): the field
//! `clips`, added in version 34. Version 35 added `with_games`,
//! `game_folders`, `in_background`, `on_disk` and `max_gib`, which read as off before
//! it, and `canvases`, which reads as the program's.

use openrecord_application::ports::preferences::{ClipCanvases, ClipPreferences, CLIP_LENGTHS};
use openrecord_application::ports::recorder::RecordedTracks;
use openrecord_domain::ids::AudioTrackId;
use serde::{Deserialize, Serialize};

use super::DecodeError;

/// [`ClipCanvases`] as stored.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredCanvases {
    #[default]
    Program,
    Mobile,
    Both,
}

/// [`ClipPreferences`] as stored.
#[allow(clippy::struct_excessive_bools)] // One switch each.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct StoredClips {
    #[serde(default)]
    canvases: StoredCanvases,
    /// The tracks a clip holds, `null` for every recorded one.
    tracks: Option<Vec<u64>>,
    lengths: [u32; CLIP_LENGTHS],
    game: bool,
    notice: bool,
    sound: bool,
    #[serde(default)]
    with_games: bool,
    #[serde(default)]
    game_folders: bool,
    #[serde(default)]
    in_background: bool,
    #[serde(default)]
    on_disk: bool,
    #[serde(default)]
    max_gib: Option<u32>,
}

/// `clips` as stored, `None` while nothing was changed.
pub(super) fn encode_clips(clips: &ClipPreferences) -> Option<StoredClips> {
    (*clips != ClipPreferences::default()).then(|| StoredClips {
        canvases: match clips.canvases {
            ClipCanvases::Program => StoredCanvases::Program,
            ClipCanvases::Mobile => StoredCanvases::Mobile,
            ClipCanvases::Both => StoredCanvases::Both,
        },
        tracks: match &clips.tracks {
            RecordedTracks::All => None,
            RecordedTracks::Only(ids) => Some(ids.iter().map(|id| id.get()).collect()),
        },
        lengths: clips.lengths,
        game: clips.game,
        notice: clips.notice,
        sound: clips.sound,
        with_games: clips.with_games,
        game_folders: clips.game_folders,
        in_background: clips.in_background,
        on_disk: clips.on_disk,
        max_gib: clips.max_gib,
    })
}

/// What `stored` holds; invalid tracks or a length out of bounds make the
/// file corrupt, like every other field.
pub(super) fn decode_clips(stored: Option<StoredClips>) -> Result<ClipPreferences, DecodeError> {
    let Some(stored) = stored else {
        return Ok(ClipPreferences::default());
    };
    let clips = ClipPreferences {
        canvases: match stored.canvases {
            StoredCanvases::Program => ClipCanvases::Program,
            StoredCanvases::Mobile => ClipCanvases::Mobile,
            StoredCanvases::Both => ClipCanvases::Both,
        },
        tracks: stored.tracks.map_or(RecordedTracks::All, |ids| {
            RecordedTracks::Only(ids.into_iter().map(AudioTrackId::from_raw).collect())
        }),
        lengths: stored.lengths,
        game: stored.game,
        notice: stored.notice,
        sound: stored.sound,
        with_games: stored.with_games,
        game_folders: stored.game_folders,
        in_background: stored.in_background,
        on_disk: stored.on_disk,
        max_gib: stored.max_gib,
    };
    if clips.is_valid() {
        Ok(clips)
    } else {
        Err(DecodeError::Corrupt)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use openrecord_application::ports::preferences::{
        ClipCanvases, ClipPreferences, PreferencesStore,
    };
    use openrecord_application::ports::recorder::RecordedTracks;
    use openrecord_domain::ids::AudioTrackId;

    use super::super::{decode, DecodeError, JsonPreferencesStore, VERSION};
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_version_33_file_keeps_its_switch_and_takes_the_choices() {
        let dir = TempDir::new("prefs-v33");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":33,"check_for_updates":false,"clipping":true}"#,
        )
        .unwrap();
        let store = open(&path);
        assert!(store.clipping().unwrap(), "the clips stay on");
        assert_eq!(
            store.clip_preferences().unwrap(),
            ClipPreferences::default()
        );

        let chosen = ClipPreferences {
            canvases: ClipCanvases::Both,
            tracks: RecordedTracks::only([AudioTrackId::from_raw(3), AudioTrackId::from_raw(1)]),
            lengths: [10, 45, 300],
            game: false,
            notice: true,
            sound: false,
            with_games: true,
            game_folders: true,
            in_background: true,
            on_disk: true,
            max_gib: Some(20),
        };
        store.save_clip_preferences(&chosen).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.clip_preferences().unwrap(), chosen);
        assert!(store.clipping().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("\"version\": {VERSION}")), "{text}");

        // Refused, changing nothing.
        let refused = ClipPreferences {
            lengths: [0, 30, 60],
            ..chosen.clone()
        };
        assert!(store.save_clip_preferences(&refused).is_err());
        assert_eq!(store.clip_preferences().unwrap(), chosen);

        // The defaults are kept as nothing chosen.
        store
            .save_clip_preferences(&ClipPreferences::default())
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"clips\": null"), "{text}");
    }

    #[test]
    fn a_version_34_file_starts_no_clip_with_a_game_and_removes_none() {
        let text = r#"{"format":"openrecord.preferences","version":34,"clips":{"tracks":null,"lengths":[10,30,60],"game":true,"notice":true,"sound":true}}"#;
        let clips = decode(text.as_bytes()).unwrap().clips;
        let expected = ClipPreferences {
            lengths: [10, 30, 60],
            ..ClipPreferences::default()
        };
        assert_eq!(clips, expected);
        assert!(!clips.with_games && !clips.game_folders && !clips.in_background);
        assert!(clips.max_gib.is_none());
    }

    #[test]
    fn choices_out_of_bounds_make_the_file_corrupt() {
        for clips in [
            r#"{"tracks":null,"lengths":[0,30,60],"game":true,"notice":true,"sound":true}"#,
            r#"{"tracks":null,"lengths":[15,30,1201],"game":true,"notice":true,"sound":true}"#,
            r#"{"tracks":null,"lengths":[15,30],"game":true,"notice":true,"sound":true}"#,
            r#"{"tracks":[2,1],"lengths":[15,30,60],"game":true,"notice":true,"sound":true}"#,
            r#"{"tracks":null,"lengths":[15,30,60],"game":true,"notice":true,"sound":true,"max_gib":0}"#,
            r#"{"tracks":[1,1],"lengths":[15,30,60],"game":true,"notice":true,"sound":true}"#,
        ] {
            let text =
                format!(r#"{{"format":"openrecord.preferences","version":34,"clips":{clips}}}"#);
            assert_eq!(
                decode(text.as_bytes()).err(),
                Some(DecodeError::Corrupt),
                "{clips}"
            );
        }
    }
}
