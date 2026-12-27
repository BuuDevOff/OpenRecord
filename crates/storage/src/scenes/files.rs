//! Scene collection files the user picks, for import and export
//! (ADR-0026).
//!
//! GPUI 0.3's file dialogs have no file-type filter, so [`JsonSceneFiles`]
//! treats every file it reads as untrusted: it reads at most 16 MiB, checks
//! the format, the version and every invariant of the collection, and
//! never moves, renames or writes the file. An older version is migrated
//! in memory only. Writing replaces the target atomically.

use std::io;
use std::path::{Path, PathBuf};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneDocument};

use super::schema::{self, DecodeError, MAX_FILE_BYTES};
use super::{adapter, read_capped, Decoder, SceneFileError};
use crate::atomic::write_atomic;

/// Reads and writes scene collection files in the format of
/// [`super::JsonSceneRepository`].
#[derive(Debug, Clone, Copy, Default)]
pub struct JsonSceneFiles;

impl JsonSceneFiles {
    /// The adapter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Read the collection file at `path`: what
    /// [`SceneCollectionFiles::read`] does, with this module's error.
    pub fn read_file(&self, path: &Path) -> Result<SceneDocument, SceneFileError> {
        read_with(path, schema::decode)
    }

    /// Write `document` to `path`, replacing it atomically: what
    /// [`SceneCollectionFiles::write`] does, with this module's error. The
    /// directory must exist.
    pub fn write_file(&self, path: &Path, document: &SceneDocument) -> Result<(), SceneFileError> {
        let bytes = schema::encode(document)?;
        write_atomic(path, &bytes).map_err(SceneFileError::Io)
    }
}

/// [`JsonSceneFiles::read_file`] with another decoder: tests pass one with
/// their own migration table.
fn read_with(path: &Path, decode: Decoder) -> Result<SceneDocument, SceneFileError> {
    let bytes = read_capped(path)
        .and_then(|bytes| bytes.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound)))
        .map_err(SceneFileError::Io)?;
    match decode(&bytes) {
        Ok(decoded) => Ok(decoded.document),
        Err(DecodeError::TooLarge) => Err(SceneFileError::TooLarge {
            limit: MAX_FILE_BYTES,
        }),
        Err(DecodeError::NotSceneFile) if is_obs_collection(&bytes) => {
            Err(SceneFileError::ObsCollection)
        }
        Err(DecodeError::NotSceneFile) => Err(SceneFileError::NotSceneFile),
        Err(DecodeError::Newer(found)) => Err(SceneFileError::NewerSchema {
            found,
            supported: schema::VERSION,
        }),
        Err(DecodeError::Invalid(problem)) => Err(SceneFileError::Invalid(problem)),
    }
}

/// Whether `bytes` are what OBS Studio writes for a scene collection, the
/// first file someone coming from it tries: one object with its sources in
/// a list and its scenes in order.
fn is_obs_collection(bytes: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Obs {
        #[serde(rename = "sources")]
        _sources: Vec<serde::de::IgnoredAny>,
        #[serde(rename = "scene_order")]
        _scene_order: Vec<serde::de::IgnoredAny>,
    }
    serde_json::from_slice::<Obs>(bytes).is_ok()
}

impl SceneCollectionFiles for JsonSceneFiles {
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError> {
        self.read_file(path).map_err(|error| adapter(&error))
    }

    fn write(&self, path: &Path, document: &SceneDocument) -> Result<(), ApplicationError> {
        self.write_file(path, document)
            .map_err(|error| adapter(&error))
    }

    fn is_there(&self, path: &Path) -> bool {
        let elsewhere = path
            .to_str()
            .is_none_or(|path| path.starts_with("\\\\") || path.starts_with("//"));
        // One that cannot be looked at, for want of a right say, is not
        // said to be missing.
        elsewhere || path.try_exists().unwrap_or(true)
    }

    /// The user's documents folder, or the home folder when the system
    /// reports none.
    fn suggested_directory(&self) -> Option<PathBuf> {
        dirs::document_dir().or_else(dirs::home_dir)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use openrecord_application::services::scene::SceneService;
    use serde_json::{json, Value};

    use super::*;
    use crate::scenes::fixture::{rich_document, small_document, v0_file, MARKER, TEST_MIGRATIONS};
    use crate::test_support::TempDir;

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn small_file(change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut value: Value =
            serde_json::from_slice(&schema::encode(&small_document()).unwrap()).unwrap();
        change(&mut value);
        serde_json::to_vec_pretty(&value).unwrap()
    }

    #[test]
    fn export_then_import_round_trips() {
        let dir = TempDir::new("files-round-trip");
        let path = dir.path().join(format!("Show {MARKER}.json"));
        let files = JsonSceneFiles::new();
        files.write(&path, &rich_document()).unwrap();
        assert_eq!(files.read(&path).unwrap(), rich_document());
        // Replacing an export leaves no temporary file.
        files.write(&path, &small_document()).unwrap();
        assert_eq!(files.read(&path).unwrap(), small_document());
        assert_eq!(file_names(dir.path()).len(), 1);
    }

    #[test]
    fn refused_files_are_left_exactly_as_they_were() {
        let mut too_large = small_file(|_| {});
        too_large.resize(usize::try_from(MAX_FILE_BYTES).unwrap() + 1, b' ');
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            (
                "garbage",
                b"\x00\xffnot json".to_vec(),
                "adapter failure: the file is not an Open Record scene file",
            ),
            (
                "a destination list",
                br#"{"format":"openrecord.destinations","version":1,"destinations":[]}"#.to_vec(),
                "adapter failure: the file is not an Open Record scene file",
            ),
            (
                "a scene collection of OBS Studio",
                br#"{"current_scene":"Scene","name":"Untitled","scene_order":[{"name":"Scene"}],"sources":[{"id":"scene","name":"Scene","settings":{"items":[]}}],"transitions":[]}"#.to_vec(),
                "adapter failure: the file is a scene collection of OBS Studio, which Open Record cannot import; add your scenes and their sources here instead",
            ),
            (
                "newer",
                small_file(|v| v["version"] = json!(18)),
                "adapter failure: the scene file was written by a newer Open Record (format version 18; this build reads version 17)",
            ),
            (
                "a cycle",
                small_file(|v| {
                    v["collection"]["scenes"][0]["items"][0]["content"] =
                        json!({ "type": "scene", "scene": 1 });
                }),
                "adapter failure: the file is not a valid scene collection: a scene cannot contain itself, directly or through other scenes",
            ),
            (
                "a malformed field",
                small_file(|v| v["collection"]["sources"][0]["kind"]["rgba"] = json!(MARKER)),
                "adapter failure: the file is not a valid scene collection",
            ),
            (
                "too large",
                too_large,
                "adapter failure: the scene file is larger than 16 MiB",
            ),
        ];
        for (label, bytes, message) in cases {
            let dir = TempDir::new("files-refused");
            let path = dir.path().join(format!("picked {MARKER}.json"));
            fs::write(&path, &bytes).unwrap();
            let before = file_names(dir.path());

            let error = JsonSceneFiles.read(&path).unwrap_err();
            assert_eq!(error.to_string(), message, "{label}");
            assert!(fs::read(&path).unwrap() == bytes, "{label}: changed");
            assert_eq!(file_names(dir.path()), before, "{label}: moved or added");
        }
    }

    #[test]
    fn a_file_is_there_or_not_and_a_network_path_is_never_looked_for() {
        let dir = TempDir::new("files-there");
        let file = dir.path().join("logo.png");
        assert!(!JsonSceneFiles.is_there(&file));
        fs::write(&file, b"x").unwrap();
        assert!(JsonSceneFiles.is_there(&file));
        assert!(JsonSceneFiles.is_there(dir.path()), "a folder counts");
        for elsewhere in [
            r"\\server.invalid\share\logo.png",
            "//server.invalid/logo.png",
        ] {
            assert!(JsonSceneFiles.is_there(Path::new(elsewhere)));
        }
    }

    #[test]
    fn a_missing_file_is_an_access_error() {
        let dir = TempDir::new("files-missing");
        let path = dir.path().join(format!("gone {MARKER}.json"));
        let error = JsonSceneFiles.read_file(&path).unwrap_err();
        assert!(matches!(&error, SceneFileError::Io(io) if io.kind() == io::ErrorKind::NotFound));
        assert!(!error.to_string().contains(MARKER), "{error}");
        assert_eq!(file_names(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn an_older_file_is_migrated_in_memory_only() {
        let dir = TempDir::new("files-migrate");
        let path = dir.path().join("old.json");
        let original = v0_file();
        fs::write(&path, &original).unwrap();
        let read = read_with(&path, |bytes| schema::decode_with(bytes, TEST_MIGRATIONS)).unwrap();
        assert_eq!(read, small_document());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(file_names(dir.path()), ["old.json"]);
        // This build has no step from version 0.
        assert!(matches!(
            JsonSceneFiles.read_file(&path),
            Err(SceneFileError::Invalid(None))
        ));
    }

    #[test]
    fn a_collection_too_large_to_read_back_is_not_exported() {
        use openrecord_domain::ids::SourceId;
        use openrecord_domain::scene::SceneCollection;
        use openrecord_domain::source::{Source, SourceKind, TextAlign};

        let text: String = std::iter::repeat_n('😀', 4096).collect();
        let sources = (0..1100_u64)
            .map(|n| {
                Source::new(
                    SourceId::from_raw(10 + n),
                    format!("Text {n}"),
                    SourceKind::Text {
                        text: text.clone(),
                        size_px: 64,
                        rgba: 0xFFFF_FFFF,
                        align: TextAlign::Left,
                        outline: None,
                    },
                )
            })
            .collect();
        let big = SceneDocument {
            collection: SceneCollection::from_parts("Big".into(), sources, Vec::new()).unwrap(),
            active: None,
            next_id: 2000,
        };
        let dir = TempDir::new("files-export-too-large");
        let path = dir.path().join("big.json");
        let error = JsonSceneFiles.write_file(&path, &big).unwrap_err();
        assert!(
            matches!(error, SceneFileError::TooLargeToWrite { .. }),
            "{error:?}"
        );
        assert_eq!(
            file_names(dir.path()),
            Vec::<String>::new(),
            "nothing written"
        );
    }

    #[test]
    fn an_export_into_a_missing_directory_fails_without_creating_it() {
        let dir = TempDir::new("files-export-missing-dir");
        let path = dir.path().join("absent").join("show.json");
        assert!(JsonSceneFiles.write(&path, &small_document()).is_err());
        assert!(!dir.path().join("absent").exists());
    }

    #[test]
    fn import_merges_an_export_through_the_service() {
        let dir = TempDir::new("files-service");
        let path = dir.path().join("show.json");
        let source = SceneService::in_memory();
        let first = source.add_scene(Some("Main")).unwrap();
        source.add_scene(Some("Overlay")).unwrap();
        JsonSceneFiles.write(&path, &source.document()).unwrap();

        let target = SceneService::in_memory();
        target.add_scene(Some("Main")).unwrap();
        let before = target.document();
        let imported = target.import(&JsonSceneFiles.read(&path).unwrap()).unwrap();
        assert_eq!(imported.len(), 2);
        let snapshot = target.snapshot();
        let names: Vec<&str> = snapshot
            .scenes()
            .iter()
            .map(|scene| scene.name.as_str())
            .collect();
        assert_eq!(names, ["Main", "Main 2", "Overlay"]);
        assert!(!imported.contains(&first), "identifiers are remapped");
        target.undo().unwrap();
        assert_eq!(target.document().collection, before.collection);
    }

    #[test]
    fn the_suggested_directory_is_absolute_when_there_is_one() {
        let files = JsonSceneFiles;
        assert_eq!(files.unavailable_reason(), None);
        if let Some(dir) = files.suggested_directory() {
            assert!(dir.is_absolute(), "{}", dir.display());
        }
    }
}
