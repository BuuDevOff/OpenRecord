//! The user's preferences in a JSON file, normally
//! [`crate::paths::PREFERENCES_FILE`] in [`crate::paths::config_dir`].
//!
//! The rules of the destination list apply (ADR-0014):
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. A change reaches memory only after it reached the disk.
//! - **Opening** creates nothing: a missing file means nothing is saved,
//!   and the file and its directory are created by the first write.
//! - **A corrupt file** is moved aside to `preferences.json.corrupt-<unix
//!   seconds>` (with `-1`, `-2`... if that name is taken) and nothing is
//!   saved; the caller is told where the file went. If it cannot be moved,
//!   opening fails, so it is never overwritten.
//! - **A newer format** makes opening fail and leaves the file untouched.
//!
//! The composition root opens the file once; two stores over one file are
//! not coordinated and the last writer wins. Every write syncs the disk, so
//! call the port from a background executor, never from the UI thread.
//!
//! Format, version 3:
//!
//! ```json
//! {
//!   "format": "openrecord.preferences",
//!   "version": 3,
//!   "appearance": {
//!     "theme": "dark",
//!     "window_opacity": 70,
//!     "blur": 60,
//!     "material": "acrylic",
//!     "glow": 20,
//!     "light": 50,
//!     "opaque": false,
//!     "opaque_canvases": true
//!   },
//!   "recordings_folder": "D:\\Recordings"
//! }
//! ```
//!
//! Version 2 is the same without `recordings_folder`, which then reads as
//! `null`; version 1 also lacks `opaque_canvases`, which then reads as
//! `true`, its default. Both are read and rewritten as version 3.
//!
//! `appearance` is `null` until the user changes it, and
//! `recordings_folder` while recordings go to the default folder; a folder
//! is an absolute path, stored as text. Unknown fields are ignored when
//! reading and lost when the file is written again: a change that adds a
//! field must therefore raise `version`. Every write holds every field, so
//! saving one preference keeps the others.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::preferences::{
    is_valid_recordings_folder, AppearancePreferences, AppearanceTheme, BackdropMaterial,
    PreferencesStore,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::claim::{set_aside, unix_seconds};

/// Value of the `format` field.
const FORMAT: &str = "openrecord.preferences";
/// The version this build writes, and the newest it reads.
const VERSION: u64 = 3;
/// The oldest version this build reads.
const OLDEST_VERSION: u64 = 1;

/// Why a preferences file could not be opened or written.
#[derive(Debug, Error)]
pub enum PreferencesFileError {
    /// The file or its directory could not be read or written.
    #[error("cannot access {}: {source}", path.display())]
    Io {
        /// The path involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: io::Error,
    },
    /// The file was written by a newer version of Open Record.
    #[error(
        "{} was written by a newer Open Record (format version {found}; this build reads version {supported})",
        path.display()
    )]
    NewerSchema {
        /// The file.
        path: PathBuf,
        /// Format version found in the file.
        found: u64,
        /// Format version this build reads.
        supported: u64,
    },
    /// The file is not a valid preferences file and could not be moved
    /// aside.
    #[error("{} is not a valid preferences file and could not be moved aside: {source}", path.display())]
    Corrupt {
        /// The file.
        path: PathBuf,
        /// Why it could not be moved.
        #[source]
        source: io::Error,
    },
}

/// Result of [`JsonPreferencesStore::open`].
#[derive(Debug)]
pub struct OpenedPreferences {
    /// The store.
    pub store: JsonPreferencesStore,
    /// Where a corrupt file was moved, if the file was corrupt. Nothing is
    /// saved then.
    pub set_aside: Option<PathBuf>,
}

/// Everything the file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Saved {
    appearance: Option<AppearancePreferences>,
    recordings_folder: Option<PathBuf>,
}

/// The user's preferences, kept in a JSON file.
pub struct JsonPreferencesStore {
    path: PathBuf,
    saved: Mutex<Saved>,
}

impl fmt::Debug for JsonPreferencesStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonPreferencesStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl JsonPreferencesStore {
    /// Open the preferences at `path`. See the module documentation for
    /// what happens to a missing, corrupt or newer file.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedPreferences, PreferencesFileError> {
        let path = path.as_ref();
        let path = std::path::absolute(path).map_err(|source| PreferencesFileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let (saved, set_aside_to) = match fs::read(&path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(saved) => (saved, None),
                Err(DecodeError::Newer(found)) => {
                    return Err(PreferencesFileError::NewerSchema {
                        path,
                        found,
                        supported: VERSION,
                    })
                }
                Err(DecodeError::Corrupt) => match set_aside(&path, unix_seconds()) {
                    Ok(aside) => (Saved::default(), Some(aside)),
                    Err(source) => return Err(PreferencesFileError::Corrupt { path, source }),
                },
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Saved::default(), None),
            Err(source) => return Err(PreferencesFileError::Io { path, source }),
        };
        Ok(OpenedPreferences {
            store: Self {
                path,
                saved: Mutex::new(saved),
            },
            set_aside: set_aside_to,
        })
    }

    /// The file, as an absolute path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, Saved> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left memory consistent with the file.
        self.saved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write `next` in place of `current`, which changes only once the
    /// file is written.
    fn write(&self, current: &mut Saved, next: Saved) -> Result<(), ApplicationError> {
        let io_error = |source| PreferencesFileError::Io {
            path: self.path.clone(),
            source,
        };
        let adapter = |error: PreferencesFileError| ApplicationError::Adapter(error.to_string());
        let bytes = encode(&next).map_err(|error| adapter(io_error(io::Error::other(error))))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(|e| adapter(io_error(e)))?;
        write_atomic(&self.path, &bytes).map_err(|e| adapter(io_error(e)))?;
        *current = next;
        Ok(())
    }
}

impl PreferencesStore for JsonPreferencesStore {
    fn appearance(&self) -> Result<Option<AppearancePreferences>, ApplicationError> {
        Ok(self.lock().appearance)
    }

    fn save_appearance(&self, appearance: AppearancePreferences) -> Result<(), ApplicationError> {
        if !appearance.is_valid() {
            return Err(ApplicationError::Adapter(
                "an appearance percentage is above 100".to_owned(),
            ));
        }
        let mut current = self.lock();
        let next = Saved {
            appearance: Some(appearance),
            ..current.clone()
        };
        self.write(&mut current, next)
    }

    fn recordings_folder(&self) -> Result<Option<PathBuf>, ApplicationError> {
        Ok(self.lock().recordings_folder.clone())
    }

    fn save_recordings_folder(&self, folder: Option<&Path>) -> Result<(), ApplicationError> {
        if let Some(folder) = folder {
            if !is_valid_recordings_folder(folder) {
                return Err(ApplicationError::Adapter(
                    "the recordings folder is not an absolute path".to_owned(),
                ));
            }
            if folder.to_str().is_none() {
                return Err(ApplicationError::Adapter(
                    "the recordings folder's name cannot be stored".to_owned(),
                ));
            }
        }
        let mut current = self.lock();
        let next = Saved {
            recordings_folder: folder.map(Path::to_path_buf),
            ..current.clone()
        };
        self.write(&mut current, next)
    }
}

/// Why a file could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecodeError {
    /// Not a preferences file this build understands.
    Corrupt,
    /// Written by a newer build, in this format version.
    Newer(u64),
}

/// The fields read first, to decide how to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

/// Versions 1 to 3: version 1 has no `opaque_canvases`, and versions 1
/// and 2 no `recordings_folder`.
#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    #[serde(default)]
    appearance: Option<StoredAppearance>,
    /// Missing before version 3.
    #[serde(default)]
    recordings_folder: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredAppearance {
    theme: String,
    window_opacity: u8,
    blur: u8,
    material: String,
    glow: u8,
    light: u8,
    opaque: bool,
    /// Missing in version 1.
    #[serde(default = "opaque_canvases_default")]
    opaque_canvases: bool,
}

/// Canvases are opaque unless the user turned that off.
fn opaque_canvases_default() -> bool {
    true
}

fn decode(bytes: &[u8]) -> Result<Saved, DecodeError> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(DecodeError::Corrupt);
    }
    match envelope.version {
        OLDEST_VERSION..=VERSION => {}
        newer if newer > VERSION => return Err(DecodeError::Newer(newer)),
        _ => return Err(DecodeError::Corrupt),
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| DecodeError::Corrupt)?;
    let recordings_folder = match file.recordings_folder {
        Some(folder) if is_valid_recordings_folder(Path::new(&folder)) => {
            Some(PathBuf::from(folder))
        }
        Some(_) => return Err(DecodeError::Corrupt),
        None => None,
    };
    Ok(Saved {
        appearance: file
            .appearance
            .as_ref()
            .map(decode_appearance)
            .transpose()?,
        recordings_folder,
    })
}

fn decode_appearance(stored: &StoredAppearance) -> Result<AppearancePreferences, DecodeError> {
    let theme = match stored.theme.as_str() {
        "dark" => AppearanceTheme::Dark,
        "light" => AppearanceTheme::Light,
        _ => return Err(DecodeError::Corrupt),
    };
    let material = match stored.material.as_str() {
        "acrylic" => BackdropMaterial::Acrylic,
        "mica" => BackdropMaterial::Mica,
        _ => return Err(DecodeError::Corrupt),
    };
    let appearance = AppearancePreferences {
        theme,
        window_opacity: stored.window_opacity,
        blur: stored.blur,
        material,
        glow: stored.glow,
        light: stored.light,
        opaque: stored.opaque,
        opaque_canvases: stored.opaque_canvases,
    };
    if !appearance.is_valid() {
        return Err(DecodeError::Corrupt);
    }
    Ok(appearance)
}

/// Serialise the preferences: pretty-printed, with a final newline. A
/// folder whose name is not Unicode is refused before it gets here.
fn encode(saved: &Saved) -> serde_json::Result<Vec<u8>> {
    let recordings_folder = match &saved.recordings_folder {
        Some(folder) => Some(
            folder
                .to_str()
                .ok_or_else(|| serde::ser::Error::custom("the folder's name is not Unicode"))?
                .to_owned(),
        ),
        None => None,
    };
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        recordings_folder,
        appearance: saved.appearance.map(|appearance| StoredAppearance {
            theme: match appearance.theme {
                AppearanceTheme::Dark => "dark",
                AppearanceTheme::Light => "light",
            }
            .to_owned(),
            window_opacity: appearance.window_opacity,
            blur: appearance.blur,
            material: match appearance.material {
                BackdropMaterial::Acrylic => "acrylic",
                BackdropMaterial::Mica => "mica",
            }
            .to_owned(),
            glow: appearance.glow,
            light: appearance.light,
            opaque: appearance.opaque,
            opaque_canvases: appearance.opaque_canvases,
        }),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::PREFERENCES_FILE;
    use crate::test_support::TempDir;

    fn sample() -> AppearancePreferences {
        AppearancePreferences {
            theme: AppearanceTheme::Light,
            window_opacity: 85,
            blur: 0,
            material: BackdropMaterial::Mica,
            glow: 35,
            light: 100,
            opaque: true,
            opaque_canvases: false,
        }
    }

    fn open(path: &Path) -> JsonPreferencesStore {
        let opened = JsonPreferencesStore::open(path).unwrap();
        assert_eq!(opened.set_aside, None);
        opened.store
    }

    #[test]
    fn a_missing_file_means_nothing_is_saved_and_opening_creates_nothing() {
        let dir = TempDir::new("prefs-missing");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), None);
        assert!(!path.exists());
        assert!(!path.parent().unwrap().exists());
    }

    #[test]
    fn a_saved_appearance_is_read_back_after_reopening() {
        let dir = TempDir::new("prefs-roundtrip");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        drop(store);
        assert_eq!(open(&path).appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"format\": \"openrecord.preferences\""),
            "{text}"
        );
        assert!(text.contains("\"theme\": \"light\""), "{text}");
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn a_version_1_file_reads_with_opaque_canvases_and_is_rewritten_as_version_3() {
        let dir = TempDir::new("prefs-v1");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":40,"blur":10,"material":"mica","glow":5,"light":60,"opaque":false}}"#,
        )
        .unwrap();
        let store = open(&path);
        let read = store.appearance().unwrap().expect("an appearance");
        assert!(read.opaque_canvases);
        assert_eq!((read.window_opacity, read.light), (40, 60));
        assert_eq!(store.recordings_folder().unwrap(), None);
        store.save_appearance(read).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 3"), "{text}");
        assert!(text.contains("\"opaque_canvases\": true"), "{text}");
        assert!(text.contains("\"recordings_folder\": null"), "{text}");
    }

    #[test]
    fn a_version_2_file_reads_with_the_default_folder_and_keeps_its_appearance() {
        let dir = TempDir::new("prefs-v2");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":2,"appearance":{"theme":"light","window_opacity":85,"blur":0,"material":"mica","glow":35,"light":100,"opaque":true,"opaque_canvases":false}}"#,
        )
        .unwrap();
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(store.recordings_folder().unwrap(), None);
        let folder = dir.path().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 3"), "{text}");
    }

    #[test]
    fn the_recordings_folder_and_the_appearance_are_saved_without_erasing_each_other() {
        let dir = TempDir::new("prefs-folder");
        let path = dir.path().join("nested").join(PREFERENCES_FILE);
        let folder = dir.path().join("Récordings — D");
        let store = open(&path);
        store.save_recordings_folder(Some(&folder)).unwrap();
        store.save_appearance(sample()).unwrap();
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        drop(store);

        let store = open(&path);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(store.recordings_folder().unwrap(), Some(folder.clone()));
        // Going back to the default keeps no path, and the appearance.
        store.save_recordings_folder(None).unwrap();
        drop(store);
        let store = open(&path);
        assert_eq!(store.recordings_folder().unwrap(), None);
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("cordings —"), "{text}");
    }

    #[test]
    fn a_relative_folder_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-relative");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        let folder = dir.path().join("Recordings");
        store.save_recordings_folder(Some(&folder)).unwrap();
        let before = fs::read(&path).unwrap();
        for relative in ["Recordings", ""] {
            assert!(store
                .save_recordings_folder(Some(Path::new(relative)))
                .is_err());
        }
        assert_eq!(store.recordings_folder().unwrap(), Some(folder));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_relative_or_empty_folder_in_the_file_makes_it_corrupt() {
        for (n, folder) in ["\"Recordings\"", "\"\"", "42"].into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-bad-folder-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            let bytes = format!(
                r#"{{"format":"openrecord.preferences","version":3,"appearance":null,"recordings_folder":{folder}}}"#
            );
            fs::write(&path, &bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes.as_bytes(), "case {n}");
            assert_eq!(opened.store.recordings_folder().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn a_null_appearance_means_nothing_is_saved() {
        let dir = TempDir::new("prefs-null");
        let path = dir.path().join(PREFERENCES_FILE);
        fs::write(
            &path,
            br#"{"format":"openrecord.preferences","version":1,"appearance":null}"#,
        )
        .unwrap();
        assert_eq!(open(&path).appearance().unwrap(), None);
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_nothing_is_saved() {
        let cases: [&[u8]; 6] = [
            b"not json",
            br#"{"format":"openrecord.destinations","version":1}"#,
            br#"{"format":"openrecord.preferences","version":0}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":101,"blur":0,"material":"mica","glow":0,"light":0,"opaque":false}}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"sepia","window_opacity":1,"blur":0,"material":"mica","glow":0,"light":0,"opaque":false}}"#,
            br#"{"format":"openrecord.preferences","version":1,"appearance":{"theme":"dark","window_opacity":1,"blur":0,"material":"glass","glow":0,"light":0,"opaque":false}}"#,
        ];
        for (n, bytes) in cases.into_iter().enumerate() {
            let dir = TempDir::new(&format!("prefs-corrupt-{n}"));
            let path = dir.path().join(PREFERENCES_FILE);
            fs::write(&path, bytes).unwrap();
            let opened = JsonPreferencesStore::open(&path).unwrap();
            let aside = opened.set_aside.expect("set aside");
            assert_eq!(fs::read(&aside).unwrap(), bytes, "case {n}");
            assert!(!path.exists(), "case {n}");
            assert_eq!(opened.store.appearance().unwrap(), None, "case {n}");
        }
    }

    #[test]
    fn a_newer_file_is_refused_and_left_untouched() {
        let dir = TempDir::new("prefs-newer");
        let path = dir.path().join(PREFERENCES_FILE);
        let bytes = br#"{"format":"openrecord.preferences","version":4,"language":"fr"}"#;
        fs::write(&path, bytes).unwrap();
        match JsonPreferencesStore::open(&path) {
            Err(PreferencesFileError::NewerSchema {
                found, supported, ..
            }) => assert_eq!((found, supported), (4, VERSION)),
            other => panic!("{other:?}"),
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn an_invalid_appearance_is_refused_and_changes_nothing() {
        let dir = TempDir::new("prefs-invalid");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();
        let before = fs::read(&path).unwrap();
        let invalid = AppearancePreferences {
            blur: 101,
            ..sample()
        };
        assert!(store.save_appearance(invalid).is_err());
        assert_eq!(store.appearance().unwrap(), Some(sample()));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_failed_write_changes_nothing_in_memory() {
        let dir = TempDir::new("prefs-unwritable");
        let path = dir.path().join(PREFERENCES_FILE);
        let store = open(&path);
        store.save_appearance(sample()).unwrap();

        // A directory in place of the file makes the rename over it fail on
        // every platform. (A file in place of the parent directory does
        // not: Unix reports it when the store is opened, not when written.)
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let changed = AppearancePreferences {
            theme: AppearanceTheme::Dark,
            ..sample()
        };
        let error = store.save_appearance(changed).unwrap_err();
        assert!(error.to_string().contains("cannot access"), "{error}");
        assert_eq!(store.appearance().unwrap(), Some(sample()));

        fs::remove_dir(&path).unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(names.is_empty(), "a temporary file was left: {names:?}");
    }
}
