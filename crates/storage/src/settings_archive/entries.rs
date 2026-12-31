//! The files an archive may hold, by name, and reading them from the
//! settings folder.
//!
//! A name is a path relative to the settings folder, with `/` between its
//! parts. Only the names [`kind_of`] knows are ever read, written or turned
//! into a path, so an archive cannot reach outside the settings folder or
//! name a file this mechanism must not touch (the plugin trust store and
//! the plugin state of ADR-0064, the recovery journals, the recordings).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use openrecord_application::ports::settings_archive::SettingsFile;

use crate::audio_buffers::AUDIO_BUFFERS_FILE;
use crate::audio_routing::AUDIO_ROUTING_FILE;
use crate::automation::AUTOMATION_FILE;
use crate::browser_switch::BROWSER_SWITCH_FILE;
use crate::paths::{DESTINATIONS_FILE, PREFERENCES_FILE, SCENES_FILE, SCENE_COLLECTIONS_DIR};
use crate::scenes::CURRENT_FILE;
use crate::source_recordings::SOURCE_RECORDINGS_FILE;
use crate::studio_state::STUDIO_STATE_FILE;
use crate::upload_settings::UPLOAD_SETTINGS_FILE;
use crate::workspace::WORKSPACE_FILE;

/// Largest settings file read, in bytes: the cap of ADR-0063.
pub(super) const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Most scene collections an archive holds.
pub(super) const MAX_COLLECTIONS: usize = 1000;

/// Longest scene collection key, as the scene library reads them.
const MAX_KEY_CHARS: usize = 32;

/// Fewest digits of a scene collection key.
const KEY_DIGITS: usize = 6;

/// One file of an archive.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Entry {
    /// Its name, one [`kind_of`] knows.
    pub name: String,
    /// Its contents, exactly as saved.
    pub text: String,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The contents hold image paths, window titles and channel names.
        f.debug_struct("Entry")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The files saved beside each of these kinds that only mean something
/// with it, and go where it goes: the studio mode names scenes of the
/// collections (ADR-0273), the buffer sizes inputs of the routing
/// (ADR-0285), and the relay forwards to the destinations (ADR-0179). The
/// switch of the browser sources (ADR-0313) is a preference in a file of
/// its own. The rules of Advanced Automation (ADR-0466) and the
/// recordings of sources (ADR-0465) name scenes of the collections too.
const COMPANIONS: [(SettingsFile, &str); 6] = [
    (SettingsFile::Preferences, BROWSER_SWITCH_FILE),
    (SettingsFile::SceneCollections, STUDIO_STATE_FILE),
    (SettingsFile::SceneCollections, AUTOMATION_FILE),
    (SettingsFile::SceneCollections, SOURCE_RECORDINGS_FILE),
    (SettingsFile::AudioRouting, AUDIO_BUFFERS_FILE),
    (SettingsFile::Destinations, UPLOAD_SETTINGS_FILE),
];

/// Whether `name` is a file kept with another kind's files
/// ([`COMPANIONS`]).
pub(super) fn is_companion(name: &str) -> bool {
    COMPANIONS.iter().any(|(_, file)| *file == name)
}

/// The companions of `kind` saved in `dir`.
pub(super) fn companions_in(dir: &Path, kind: SettingsFile) -> io::Result<Vec<&'static str>> {
    let mut found = Vec::new();
    for (of, name) in COMPANIONS {
        if of == kind && is_file(&dir.join(name))? {
            found.push(name);
        }
    }
    Ok(found)
}

/// The kind of settings the file `name` holds, if an archive may hold it.
pub(super) fn kind_of(name: &str) -> Option<SettingsFile> {
    if let Some((kind, _)) = COMPANIONS.iter().find(|(_, file)| *file == name) {
        return Some(*kind);
    }
    match name {
        PREFERENCES_FILE => Some(SettingsFile::Preferences),
        WORKSPACE_FILE => Some(SettingsFile::Workspace),
        SCENES_FILE => Some(SettingsFile::Scenes),
        AUDIO_ROUTING_FILE => Some(SettingsFile::AudioRouting),
        DESTINATIONS_FILE => Some(SettingsFile::Destinations),
        _ => {
            let inner = name
                .strip_prefix(SCENE_COLLECTIONS_DIR)?
                .strip_prefix('/')?;
            (inner == CURRENT_FILE || is_collection_file(inner))
                .then_some(SettingsFile::SceneCollections)
        }
    }
}

/// The file names of the kinds held in one file each.
const SINGLE_FILES: [(SettingsFile, &str); 5] = [
    (SettingsFile::Preferences, PREFERENCES_FILE),
    (SettingsFile::Workspace, WORKSPACE_FILE),
    (SettingsFile::Scenes, SCENES_FILE),
    (SettingsFile::AudioRouting, AUDIO_ROUTING_FILE),
    (SettingsFile::Destinations, DESTINATIONS_FILE),
];

/// Whether `name` is a collection file the scene library reads:
/// `collection-` and six or more digits, then `.json`.
fn is_collection_file(name: &str) -> bool {
    let Some(key) = name.strip_suffix(".json") else {
        return false;
    };
    is_collection_key(key)
}

/// Whether `key` is a scene collection key.
pub(super) fn is_collection_key(key: &str) -> bool {
    key.strip_prefix("collection-").is_some_and(|digits| {
        key.len() <= MAX_KEY_CHARS
            && digits.len() >= KEY_DIGITS
            && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Whether the file `name` is a scene collection's `current` file.
pub(super) fn is_current_file(name: &str) -> bool {
    name.strip_prefix(SCENE_COLLECTIONS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        == Some(CURRENT_FILE)
}

/// The path of the file `name` inside `dir`. Call it only with a name
/// [`kind_of`] knows.
pub(super) fn path_of(dir: &Path, name: &str) -> PathBuf {
    debug_assert!(kind_of(name).is_some(), "not an archive name");
    name.split('/')
        .fold(dir.to_path_buf(), |path, part| path.join(part))
}

/// The contents of the file at `path`, at most `cap` bytes and one more
/// so that a larger file shows; `None` when it does not exist.
pub(super) fn read_capped(path: &Path, cap: u64) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// The names of the files of `kind` saved in `dir`, in name order, without
/// its companions.
pub(super) fn names_in(dir: &Path, kind: SettingsFile) -> io::Result<Vec<String>> {
    if let Some((_, name)) = SINGLE_FILES.iter().find(|(file, _)| *file == kind) {
        return Ok(if is_file(&dir.join(name))? {
            vec![(*name).to_owned()]
        } else {
            Vec::new()
        });
    }
    let folder = dir.join(SCENE_COLLECTIONS_DIR);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(file_name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let name = format!("{SCENE_COLLECTIONS_DIR}/{file_name}");
        if kind_of(&name).is_some() && entry.file_type()?.is_file() {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Whether a regular file is at `path`.
fn is_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The kinds of settings saved in `dir`.
pub(super) fn present(dir: &Path) -> io::Result<BTreeSet<SettingsFile>> {
    let mut kinds = BTreeSet::new();
    for kind in SettingsFile::ALL {
        if !names_in(dir, kind)?.is_empty() {
            kinds.insert(kind);
        }
    }
    Ok(kinds)
}

/// What [`gather`] read from the settings folder.
#[derive(Debug, Default)]
pub(super) struct Gathered {
    /// The files read, by kind.
    pub entries: BTreeMap<SettingsFile, Vec<Entry>>,
    /// Kinds with a file that could not be part of an archive: larger than
    /// [`MAX_FILE_BYTES`], or not UTF-8 text.
    pub unreadable: BTreeSet<SettingsFile>,
}

/// Every settings file saved in `dir`. A folder that does not exist holds
/// none.
pub(super) fn gather(dir: &Path) -> io::Result<Gathered> {
    let mut gathered = Gathered::default();
    for kind in SettingsFile::ALL {
        let mut names = names_in(dir, kind)?;
        // And the file naming the current collection.
        if names.len() > MAX_COLLECTIONS + 1 {
            gathered.unreadable.insert(kind);
            continue;
        }
        if !names.is_empty() {
            names.extend(companions_in(dir, kind)?.into_iter().map(str::to_owned));
        }
        for name in names {
            let Some(bytes) = read_capped(&path_of(dir, &name), MAX_FILE_BYTES)? else {
                // Removed since it was listed.
                continue;
            };
            let text = (u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= MAX_FILE_BYTES)
                .then(|| String::from_utf8(bytes).ok())
                .flatten();
            match text {
                Some(text) => gathered
                    .entries
                    .entry(kind)
                    .or_default()
                    .push(Entry { name, text }),
                // The kind is whole without it, and the app starts without it.
                None if is_companion(&name) => {}
                None => {
                    gathered.unreadable.insert(kind);
                }
            }
        }
        if gathered.unreadable.contains(&kind) {
            gathered.entries.remove(&kind);
        }
    }
    Ok(gathered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_settings_files_are_archive_names() {
        assert_eq!(kind_of("preferences.json"), Some(SettingsFile::Preferences));
        assert_eq!(
            kind_of("scene-collections/collection-000012.json"),
            Some(SettingsFile::SceneCollections)
        );
        assert_eq!(
            kind_of("scene-collections/current"),
            Some(SettingsFile::SceneCollections)
        );
        for refused in [
            "plugin-trust.json",
            "plugins.json",
            "pending-settings.json",
            "preferences.json.v2",
            "preferences.json.last-v2",
            "../preferences.json",
            "scene-collections/../preferences.json",
            "scene-collections/collection-12.json",
            "scene-collections/collection-000012.json.import-1",
            "scene-collections/sub/collection-000012.json",
            "scene-collections\\collection-000012.json",
            "/preferences.json",
            "",
        ] {
            assert_eq!(kind_of(refused), None, "{refused}");
        }
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        let dir = Path::new("settings");
        assert_eq!(
            path_of(dir, "scene-collections/current"),
            dir.join("scene-collections").join("current")
        );
        assert!(is_current_file("scene-collections/current"));
        assert!(!is_current_file("current"));
    }
}
