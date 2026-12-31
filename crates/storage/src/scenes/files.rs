//! Scene collection files the user picks, for import and export
//! (ADR-0026).
//!
//! GPUI 0.3's file dialogs have no file-type filter, so [`JsonSceneFiles`]
//! treats every file it reads as untrusted: it reads at most 16 MiB, checks
//! the format, the version and every invariant of the collection, and
//! never moves, renames or writes the file. An older version is migrated
//! in memory only. Writing replaces the target atomically.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fmt, io};

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scene_import::{
    FoundCollection, NoOtherProgramDevices, OtherProgram, OtherProgramDevices, SceneImport,
};
use openrecord_application::ports::scenes::{SceneCollectionFiles, SceneDocument};

use super::import::{self, ImportProblem};
use super::schema::{self, DecodeError, MAX_FILE_BYTES};
use super::{adapter, read_capped, Decoder, SceneFileError};
use crate::atomic::write_atomic;

/// Most collections of one program that are listed.
const MAX_FOUND: usize = 100;

/// Reads and writes scene collection files in the format of
/// [`super::JsonSceneRepository`], and reads those of other programs
/// (ADR-0425).
#[derive(Clone)]
pub struct JsonSceneFiles {
    devices: Arc<dyn OtherProgramDevices>,
}

impl fmt::Debug for JsonSceneFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JsonSceneFiles").finish_non_exhaustive()
    }
}

impl Default for JsonSceneFiles {
    fn default() -> Self {
        Self::new()
    }
}

impl JsonSceneFiles {
    /// The adapter. The displays, windows and cameras that another
    /// program's file names are all to be chosen again.
    #[must_use]
    pub fn new() -> Self {
        Self::with_devices(Arc::new(NoOtherProgramDevices))
    }

    /// The adapter, finding what another program's file names with
    /// `devices`.
    #[must_use]
    pub fn with_devices(devices: Arc<dyn OtherProgramDevices>) -> Self {
        Self { devices }
    }

    /// Read the collection file at `path`: what
    /// [`SceneCollectionFiles::read`] does, with this module's error.
    pub fn read_file(&self, path: &Path) -> Result<SceneDocument, SceneFileError> {
        decode_with(&bytes_of(path)?, schema::decode)
    }

    /// Read the collection file at `path`, ours or another program's: what
    /// [`SceneCollectionFiles::read_import`] does, with this module's error.
    pub fn read_any(&self, path: &Path) -> Result<SceneImport, SceneFileError> {
        let bytes = bytes_of(path)?;
        match decode_with(&bytes, schema::decode) {
            Err(SceneFileError::NotSceneFile) => {
                import::read(&bytes, &*self.devices).map_err(|problem| match problem {
                    ImportProblem::NotOne => SceneFileError::NotSceneFile,
                    ImportProblem::Invalid(problem) => SceneFileError::Invalid(Some(problem)),
                })
            }
            ours => ours.map(SceneImport::from),
        }
    }

    /// Write `document` to `path`, replacing it atomically: what
    /// [`SceneCollectionFiles::write`] does, with this module's error. The
    /// directory must exist.
    pub fn write_file(&self, path: &Path, document: &SceneDocument) -> Result<(), SceneFileError> {
        let bytes = schema::encode(document)?;
        write_atomic(path, &bytes).map_err(SceneFileError::Io)
    }
}

fn bytes_of(path: &Path) -> Result<Vec<u8>, SceneFileError> {
    read_capped(path)
        .and_then(|bytes| bytes.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound)))
        .map_err(SceneFileError::Io)
}

/// [`JsonSceneFiles::read_file`] with another decoder: tests pass one with
/// their own migration table.
#[cfg(test)]
fn read_with(path: &Path, decode: Decoder) -> Result<SceneDocument, SceneFileError> {
    decode_with(&bytes_of(path)?, decode)
}

fn decode_with(bytes: &[u8], decode: Decoder) -> Result<SceneDocument, SceneFileError> {
    match decode(bytes) {
        Ok(decoded) => Ok(decoded.document),
        Err(DecodeError::TooLarge) => Err(SceneFileError::TooLarge {
            limit: MAX_FILE_BYTES,
        }),
        Err(DecodeError::NotSceneFile) => Err(SceneFileError::NotSceneFile),
        Err(DecodeError::Newer(found)) => Err(SceneFileError::NewerSchema {
            found,
            supported: schema::VERSION,
        }),
        Err(DecodeError::Invalid(problem)) => Err(SceneFileError::Invalid(problem)),
    }
}

/// The collections of other programs under `config`, the folder where
/// programs keep the settings of the user. Only the names of the files in
/// the two folders of collections are looked at: what else these programs
/// keep there, such as the key of a stream, is never opened.
fn found_under(config: &Path) -> Vec<FoundCollection> {
    let places = [
        (OtherProgram::ObsStudio, "obs-studio/basic/scenes"),
        (OtherProgram::Streamlabs, "slobs-client/SceneCollections"),
    ];
    let mut found = Vec::new();
    for (program, folder) in places {
        let Ok(entries) = std::fs::read_dir(config.join(folder)) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension().is_some_and(|end| end == "json")
                    // The list of Streamlabs' collections, not one.
                    && path.file_name().is_some_and(|name| name != "manifest.json")
                    && path.is_file()
            })
            .collect();
        paths.sort();
        paths.truncate(MAX_FOUND);
        found.extend(
            paths
                .into_iter()
                .map(|path| FoundCollection { program, path }),
        );
    }
    found
}

impl SceneCollectionFiles for JsonSceneFiles {
    fn read(&self, path: &Path) -> Result<SceneDocument, ApplicationError> {
        self.read_file(path).map_err(|error| adapter(&error))
    }

    fn read_import(&self, path: &Path) -> Result<SceneImport, ApplicationError> {
        self.read_any(path).map_err(|error| adapter(&error))
    }

    fn found(&self) -> Vec<FoundCollection> {
        dirs::config_dir().map_or_else(Vec::new, |config| found_under(&config))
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
    fn only_the_collections_of_other_programs_are_looked_for() {
        let dir = TempDir::new("files-found");
        for file in [
            "obs-studio/basic/scenes/One.json",
            "obs-studio/basic/scenes/One.json.bak",
            "obs-studio/basic/profiles/Mine/service.json",
            "obs-studio/global.ini",
            "slobs-client/SceneCollections/manifest.json",
            "slobs-client/SceneCollections/two.json",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"{}").unwrap();
        }
        let found: Vec<_> = found_under(dir.path())
            .into_iter()
            .map(|one| {
                let name = one.path.file_name().unwrap().to_string_lossy().into_owned();
                (one.program, name)
            })
            .collect();
        let expected = [
            (OtherProgram::ObsStudio, "One.json".to_owned()),
            (OtherProgram::Streamlabs, "two.json".to_owned()),
        ];
        assert_eq!(found, expected);
        assert_eq!(found_under(&dir.path().join("nothing")), []);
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
                "newer",
                small_file(|v| v["version"] = json!(23)),
                "adapter failure: the scene file was written by a newer Open Record (format version 23; this build reads version 22)",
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

            let error = JsonSceneFiles::new().read(&path).unwrap_err();
            assert_eq!(error.to_string(), message, "{label}");
            assert!(fs::read(&path).unwrap() == bytes, "{label}: changed");
            assert_eq!(file_names(dir.path()), before, "{label}: moved or added");
        }
    }

    #[test]
    fn a_file_is_there_or_not_and_a_network_path_is_never_looked_for() {
        let dir = TempDir::new("files-there");
        let file = dir.path().join("logo.png");
        assert!(!JsonSceneFiles::new().is_there(&file));
        fs::write(&file, b"x").unwrap();
        assert!(JsonSceneFiles::new().is_there(&file));
        assert!(
            JsonSceneFiles::new().is_there(dir.path()),
            "a folder counts"
        );
        for elsewhere in [
            r"\\server.invalid\share\logo.png",
            "//server.invalid/logo.png",
        ] {
            assert!(JsonSceneFiles::new().is_there(Path::new(elsewhere)));
        }
    }

    #[test]
    fn a_missing_file_is_an_access_error() {
        let dir = TempDir::new("files-missing");
        let path = dir.path().join(format!("gone {MARKER}.json"));
        let error = JsonSceneFiles::new().read_file(&path).unwrap_err();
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
            JsonSceneFiles::new().read_file(&path),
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
        let error = JsonSceneFiles::new().write_file(&path, &big).unwrap_err();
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
        assert!(JsonSceneFiles::new()
            .write(&path, &small_document())
            .is_err());
        assert!(!dir.path().join("absent").exists());
    }

    #[test]
    fn import_merges_an_export_through_the_service() {
        let dir = TempDir::new("files-service");
        let path = dir.path().join("show.json");
        let source = SceneService::in_memory();
        let first = source.add_scene(Some("Main")).unwrap();
        source.add_scene(Some("Overlay")).unwrap();
        JsonSceneFiles::new()
            .write(&path, &source.document())
            .unwrap();

        let target = SceneService::in_memory();
        target.add_scene(Some("Main")).unwrap();
        let before = target.document();
        let imported = target
            .import(&JsonSceneFiles::new().read(&path).unwrap())
            .unwrap();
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
        let files = JsonSceneFiles::new();
        assert_eq!(files.unavailable_reason(), None);
        if let Some(dir) = files.suggested_directory() {
            assert!(dir.is_absolute(), "{}", dir.display());
        }
    }
}
