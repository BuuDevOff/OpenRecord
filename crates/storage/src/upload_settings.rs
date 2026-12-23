//! The upload the user entered and the relay, in a JSON file, normally
//! [`UPLOAD_SETTINGS_FILE`] in [`crate::paths::config_dir`] (ADR-0179).
//!
//! The file is small and handled like the workspace file (ADR-0041):
//!
//! - **Writes** are atomic (temporary file, sync, rename) and happen under
//!   one lock. Memory changes only after the disk did, and settings that
//!   do not validate are refused, never written.
//! - **Opening** reads the file once and creates nothing: a missing file
//!   is the defaults (no upload entered, no relay).
//! - **A corrupt file or a format version this build does not read** is
//!   not read: the store starts from the defaults and leaves the file as
//!   it was until the next save, which first keeps a copy of it beside
//!   the file (`crate::original`). The caller is told why.
//!
//! The relay's stream key is never in this file: it is in the credential
//! store (ADR-0014). The relay URL may still hold a path the user pasted a
//! key into, so the file is written private to the user, and errors never
//! carry the URL or the file's path.
//!
//! [`UploadSettingsStore::load`] answers from memory; call
//! [`UploadSettingsStore::save`] from a background executor.
//!
//! Format, version 1:
//!
//! ```json
//! {
//!   "format": "openrecord.upload",
//!   "version": 1,
//!   "upload_kbps": 20000,
//!   "relay": { "enabled": true, "url": "rtmps://relay.example:443/live" }
//! }
//! ```
//!
//! `upload_kbps` and `relay` may be missing or `null`. Unknown fields are
//! ignored when reading and lost when the file is written again: a change
//! that adds a field must therefore raise `version`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::live::upload::{
    RelaySettings, UploadSettings, UploadSettingsStore,
};
use openrecord_application::services::destinations::MAX_INGEST_URL_BYTES;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{create_private_dir_all, parent_dir, write_atomic};
use crate::original::Original;

/// The upload settings file's name in the per-user config directory.
pub const UPLOAD_SETTINGS_FILE: &str = "upload.json";

/// Value of the `format` field.
const FORMAT: &str = "openrecord.upload";
/// The version this build writes, and the only one it reads.
const VERSION: u64 = 1;

/// Why the upload settings file could not be opened.
#[derive(Debug, Error)]
pub enum UploadSettingsFileError {
    /// The path could not be made absolute.
    #[error("cannot resolve the upload settings file's path: {0}")]
    Path(#[source] io::Error),
}

/// Why an existing file was not read. The store then starts from the
/// defaults and the file is left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// The file could not be read from the disk.
    Inaccessible,
    /// Not an upload settings file, or one that does not validate.
    Corrupt,
    /// An upload settings file of a format version this build does not
    /// read.
    OtherVersion(u64),
}

impl Unread {
    /// The file's version, when that is why it was not read.
    const fn version(self) -> Option<u64> {
        match self {
            Self::OtherVersion(version) => Some(version),
            Self::Inaccessible | Self::Corrupt => None,
        }
    }
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inaccessible => f.write_str("the file could not be read"),
            Self::Corrupt => f.write_str("the file is not a valid upload settings file"),
            Self::OtherVersion(found) => write!(
                f,
                "the file is in format version {found}; this build reads version {VERSION}"
            ),
        }
    }
}

/// Result of [`JsonUploadSettingsStore::open`].
#[derive(Debug)]
pub struct OpenedUploadSettings {
    /// The store.
    pub store: JsonUploadSettingsStore,
    /// Why an existing file was not read; `None` when it was read or did
    /// not exist.
    pub unread: Option<Unread>,
}

/// The upload settings, kept in a JSON file.
pub struct JsonUploadSettingsStore {
    path: PathBuf,
    original: Original,
    settings: Mutex<UploadSettings>,
}

impl fmt::Debug for JsonUploadSettingsStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonUploadSettingsStore")
            .finish_non_exhaustive()
    }
}

impl JsonUploadSettingsStore {
    /// Open the file at `path`. See the module documentation for what
    /// happens to a missing, corrupt or other-version file.
    ///
    /// # Errors
    ///
    /// When the path cannot be made absolute.
    pub fn open(path: impl AsRef<Path>) -> Result<OpenedUploadSettings, UploadSettingsFileError> {
        let path = std::path::absolute(path.as_ref()).map_err(UploadSettingsFileError::Path)?;
        let mut original = Original::none();
        let (settings, unread) = match fs::read(&path) {
            Ok(bytes) => match decode(&bytes) {
                Ok(settings) => {
                    original = Original::read(&bytes);
                    (settings, None)
                }
                Err(unread) => (UploadSettings::default(), Some(unread)),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (UploadSettings::default(), None)
            }
            Err(_) => (UploadSettings::default(), Some(Unread::Inaccessible)),
        };
        if let Some(unread) = unread {
            original = Original::unread(unread.version());
        }
        Ok(OpenedUploadSettings {
            store: Self {
                path,
                original,
                settings: Mutex::new(settings),
            },
            unread,
        })
    }

    fn lock(&self) -> MutexGuard<'_, UploadSettings> {
        // Memory changes only after a successful write, so a panic while
        // the lock was held left memory consistent with the file.
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl UploadSettingsStore for JsonUploadSettingsStore {
    fn load(&self) -> Result<UploadSettings, ApplicationError> {
        Ok(self.lock().clone())
    }

    fn save(&self, settings: &UploadSettings) -> Result<(), ApplicationError> {
        if !is_storable(settings) {
            return Err(ApplicationError::Adapter(
                "the upload settings are not valid".to_owned(),
            ));
        }
        let mut current = self.lock();
        let failed = |error: io::Error| {
            ApplicationError::Adapter(format!("cannot write the upload settings file: {error}"))
        };
        let bytes = encode(settings).map_err(|error| failed(io::Error::other(error)))?;
        create_private_dir_all(parent_dir(&self.path)).map_err(failed)?;
        self.original
            .keep_before(&self.path, &bytes)
            .map_err(failed)?;
        write_atomic(&self.path, &bytes).map_err(failed)?;
        current.clone_from(settings);
        Ok(())
    }
}

/// Whether `settings` may be written and read back: the upload within its
/// range, and a relay URL of at most [`MAX_INGEST_URL_BYTES`]. The URL's
/// own rules are the service's, checked again at each stream start.
fn is_storable(settings: &UploadSettings) -> bool {
    settings.is_valid()
        && settings
            .relay
            .as_ref()
            .is_none_or(|relay| relay.url.len() <= MAX_INGEST_URL_BYTES)
}

/// The fields read first, to decide whether to read the rest.
#[derive(Deserialize)]
struct Envelope {
    format: String,
    version: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u64,
    #[serde(default)]
    upload_kbps: Option<u32>,
    #[serde(default)]
    relay: Option<StoredRelay>,
}

#[derive(Serialize, Deserialize)]
struct StoredRelay {
    enabled: bool,
    url: String,
}

fn decode(bytes: &[u8]) -> Result<UploadSettings, Unread> {
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    if envelope.format != FORMAT {
        return Err(Unread::Corrupt);
    }
    if envelope.version != VERSION {
        return Err(Unread::OtherVersion(envelope.version));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|_| Unread::Corrupt)?;
    let settings = UploadSettings {
        upload_kbps: file.upload_kbps,
        relay: file.relay.map(|relay| RelaySettings {
            enabled: relay.enabled,
            url: relay.url,
        }),
    };
    if !is_storable(&settings) {
        return Err(Unread::Corrupt);
    }
    Ok(settings)
}

/// The relay's URL in the upload settings file `bytes`, if they hold one.
pub(crate) fn relay_url(bytes: &[u8]) -> Option<String> {
    decode(bytes).ok()?.relay.map(|relay| relay.url)
}

/// Serialise the settings: pretty-printed, with a final newline.
fn encode(settings: &UploadSettings) -> serde_json::Result<Vec<u8>> {
    let file = File {
        format: FORMAT.to_owned(),
        version: VERSION,
        upload_kbps: settings.upload_kbps,
        relay: settings.relay.as_ref().map(|relay| StoredRelay {
            enabled: relay.enabled,
            url: relay.url.clone(),
        }),
    };
    let mut bytes = serde_json::to_vec_pretty(&file)?;
    bytes.push(b'\n');
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::live::upload::MAX_UPLOAD_KBPS;

    use super::*;
    use crate::test_support::TempDir;

    fn relay(url: &str) -> UploadSettings {
        UploadSettings {
            upload_kbps: Some(20_000),
            relay: Some(RelaySettings {
                enabled: true,
                url: url.to_owned(),
            }),
        }
    }

    #[test]
    fn a_missing_file_is_the_defaults_and_is_not_created() {
        let dir = TempDir::new("upload-missing");
        let path = dir.path().join("nested").join(UPLOAD_SETTINGS_FILE);
        let opened = JsonUploadSettingsStore::open(&path).unwrap();
        assert_eq!(opened.unread, None);
        assert_eq!(opened.store.load().unwrap(), UploadSettings::default());
        assert!(!path.exists());
    }

    #[test]
    fn saved_settings_are_read_back_after_a_restart() {
        let dir = TempDir::new("upload-round-trip");
        let path = dir.path().join("nested").join(UPLOAD_SETTINGS_FILE);
        let settings = relay("rtmps://127.0.0.1:4443/live");
        JsonUploadSettingsStore::open(&path)
            .unwrap()
            .store
            .save(&settings)
            .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"format\": \"openrecord.upload\""), "{text}");
        assert!(text.ends_with('\n'));
        let reopened = JsonUploadSettingsStore::open(&path).unwrap();
        assert_eq!(reopened.unread, None);
        assert_eq!(reopened.store.load().unwrap(), settings);

        // Forgetting both writes `null`s, read back as the defaults.
        reopened.store.save(&UploadSettings::default()).unwrap();
        let again = JsonUploadSettingsStore::open(&path).unwrap();
        assert_eq!(again.store.load().unwrap(), UploadSettings::default());
    }

    #[test]
    fn a_file_without_the_optional_fields_reads_as_the_defaults() {
        let dir = TempDir::new("upload-minimal");
        let path = dir.path().join(UPLOAD_SETTINGS_FILE);
        fs::write(&path, r#"{ "format": "openrecord.upload", "version": 1 }"#).unwrap();
        let opened = JsonUploadSettingsStore::open(&path).unwrap();
        assert_eq!(opened.unread, None);
        assert_eq!(opened.store.load().unwrap(), UploadSettings::default());
    }

    #[test]
    fn invalid_settings_are_refused_and_nothing_is_written() {
        let dir = TempDir::new("upload-invalid");
        let path = dir.path().join(UPLOAD_SETTINGS_FILE);
        let store = JsonUploadSettingsStore::open(&path).unwrap().store;
        let mut settings = relay("rtmp://127.0.0.1/live");
        settings.upload_kbps = Some(0);
        assert!(store.save(&settings).is_err());
        settings.upload_kbps = Some(MAX_UPLOAD_KBPS + 1);
        assert!(store.save(&settings).is_err());
        let long = format!("rtmp://127.0.0.1/{}", "a".repeat(MAX_INGEST_URL_BYTES));
        let error = store.save(&relay(&long)).unwrap_err();
        assert!(!error.to_string().contains("127.0.0.1"));
        assert!(!path.exists());
        assert_eq!(store.load().unwrap(), UploadSettings::default());
    }

    #[test]
    fn a_corrupt_or_newer_file_is_left_as_it_was() {
        let dir = TempDir::new("upload-unread");
        let path = dir.path().join(UPLOAD_SETTINGS_FILE);
        for (text, unread) in [
            ("not json", Unread::Corrupt),
            (
                r#"{ "format": "openrecord.workspace", "version": 1 }"#,
                Unread::Corrupt,
            ),
            (
                r#"{ "format": "openrecord.upload", "version": 1, "upload_kbps": 0 }"#,
                Unread::Corrupt,
            ),
            (
                r#"{ "format": "openrecord.upload", "version": 1, "relay": { "url": "rtmp://h" } }"#,
                Unread::Corrupt,
            ),
            (
                r#"{ "format": "openrecord.upload", "version": 2 }"#,
                Unread::OtherVersion(2),
            ),
        ] {
            fs::write(&path, text).unwrap();
            let opened = JsonUploadSettingsStore::open(&path).unwrap();
            assert_eq!(opened.unread, Some(unread), "{text}");
            assert_eq!(opened.store.load().unwrap(), UploadSettings::default());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        // The last of them, a newer version's, is kept when a save
        // replaces it: the relay is still there for that version.
        let newer = fs::read(&path).unwrap();
        let opened = JsonUploadSettingsStore::open(&path).unwrap();
        opened.store.save(&UploadSettings::default()).unwrap();
        assert_eq!(fs::read(path.with_extension("json.v2")).unwrap(), newer);
        assert_ne!(fs::read(&path).unwrap(), newer);
    }
}
