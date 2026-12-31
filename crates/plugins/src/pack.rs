//! Packages a plugin for its author (ADR-0306): from a description and
//! one program per system, or one component for all of them, the signed
//! folder Open Record installs.
//!
//! The description, `plugin.json`, is the manifest without `entry` and
//! `files`, which are found here: each program becomes
//! `bin/<system>/<its file name>`, with its size and SHA-256, and a
//! component `bin/<its file name>` (ADR-0311). A script keeps the paths its
//! files have ([`pack_script`], ADR-0454). The result is read back as
//! Open Record reads it before anything is written, a component compiled
//! and its imports checked, so a package that leaves here is one Open
//! Record accepts from a publisher it trusts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use thiserror::Error;

use openrecord_domain::plugin::PluginKind;

use crate::component::{self, ComponentError};
use crate::manifest::{
    decode, ManifestFile, ManifestFileError, PackageFile, PackagePath, Target, MAX_MANIFEST_BYTES,
};
use crate::package::{archive, write_package, PackageError};
use crate::signature::{hex, SigningKey};

/// Why a plugin was not packaged. Nothing was written, unless it is
/// [`PackError::Write`].
#[derive(Debug, Error)]
pub enum PackError {
    /// The description or a program could not be read.
    #[error("{} could not be read: {error}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        error: io::Error,
    },
    /// The description is not a JSON object, or already has an `entry` or
    /// `files`.
    #[error("the description is not a manifest without `entry` and `files`")]
    Description,
    /// A program's file name cannot be one of a package.
    #[error("{} has a file name a package cannot hold", .0.display())]
    ProgramName(PathBuf),
    /// The same system was given two programs, or no program was given.
    #[error("give one program for each system, and at least one")]
    Programs,
    /// A component runs on every system: it is one file.
    #[error("give one file for a component: it runs on every system")]
    OneComponent,
    /// A script is packaged from its files, with [`pack_script`].
    #[error("a plugin of kind `script` is packaged from its files, not from programs")]
    NotPrograms,
    /// The description is not that of a script.
    #[error("the description's `kind` is not `script`")]
    NotAScript,
    /// The description is not that of an effect.
    #[error("the description's `kind` is not `effect`")]
    NotAnEffect,
    /// Open Record would refuse the component.
    #[error("the component is refused: {0}")]
    Component(#[from] ComponentError),
    /// Open Record would refuse the manifest.
    #[error("the manifest is refused: {0}")]
    Manifest(#[from] ManifestFileError),
    /// The package's folder already exists.
    #[error("{} already exists", .0.display())]
    Exists(PathBuf),
    /// The package could not be written.
    #[error("the package could not be written: {0}")]
    Write(io::Error),
    /// The folder is not a signed package Open Record reads.
    #[error(transparent)]
    Package(#[from] PackageError),
}

/// The secret a publisher signs with, 32 random bytes. Written once, kept
/// out of any repository.
pub fn new_seed() -> io::Result<[u8; 32]> {
    use ring::rand::{SecureRandom, SystemRandom};

    let mut seed = [0; 32];
    SystemRandom::new()
        .fill(&mut seed)
        .map_err(|_| io::Error::other("the system gave no random bytes"))?;
    Ok(seed)
}

/// A plugin Open Record would accept, not written yet: what [`pack`]
/// signs, and what an author is told of before.
#[derive(Debug)]
pub struct Draft {
    bytes: Vec<u8>,
    file: ManifestFile,
    contents: Vec<(String, Vec<u8>)>,
}

impl Draft {
    /// The plugin described by the file `description`, with the `programs`
    /// that run it on each system. When its kind is `component`, `programs`
    /// is that component alone, and its system means nothing.
    pub fn of_programs(
        description: &Path,
        programs: &[(Target, PathBuf)],
    ) -> Result<Self, PackError> {
        if programs.is_empty() {
            return Err(PackError::Programs);
        }
        let manifest = describe(description)?;
        let kind = manifest.get("kind").and_then(Value::as_str);
        if matches!(kind, Some("script" | "effect")) {
            return Err(PackError::NotPrograms);
        }
        let component = kind == Some("component");
        if component && programs.len() > 1 {
            return Err(PackError::OneComponent);
        }
        let mut entry = Map::new();
        let mut contents = Vec::new();
        for (target, program) in programs {
            let content = read(program)?;
            let path = program
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| {
                    if component {
                        format!("bin/{name}")
                    } else {
                        format!("bin/{target}/{name}")
                    }
                })
                .filter(|path| PackagePath::parse(path).is_ok())
                .ok_or_else(|| PackError::ProgramName(program.clone()))?;
            let system = if component {
                "any".to_owned()
            } else {
                target.to_string()
            };
            if entry.insert(system, json!(path)).is_some() {
                return Err(PackError::Programs);
            }
            contents.push((path, content));
        }
        let draft = Self::new(manifest, entry, contents)?;
        if draft.file.manifest().kind == PluginKind::Component {
            component::check(&programs[0].1, draft.file.manifest())?;
        }
        Ok(draft)
    }

    /// The script described by the file `description`. `files` are all its
    /// files by their path in the package, `/` between folders, with their
    /// bytes; `entry`, one of them, is the `.js` or `.lua` file that is
    /// started. TypeScript is turned into JavaScript before.
    pub fn of_script(
        description: &Path,
        entry: &str,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, PackError> {
        let manifest = describe(description)?;
        if manifest.get("kind").and_then(Value::as_str) != Some("script") {
            return Err(PackError::NotAScript);
        }
        let entry = Map::from_iter([("any".to_owned(), json!(entry))]);
        Self::new(manifest, entry, files)
    }

    /// The effect described by the file `description`. `files` are all its
    /// files, as in [`Self::of_script`]; `entry`, one of them, says its
    /// passes and settings (ADR-0455). The description may name it too: an
    /// effect has no other.
    pub fn of_effect(
        description: &Path,
        entry: &str,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, PackError> {
        let entry = Map::from_iter([("any".to_owned(), json!(entry))]);
        let manifest = describe_with(description, Some(&entry))?;
        if manifest.get("kind").and_then(Value::as_str) != Some("effect") {
            return Err(PackError::NotAnEffect);
        }
        Self::new(manifest, entry, files)
    }

    fn new(
        mut manifest: Map<String, Value>,
        entry: Map<String, Value>,
        contents: Vec<(String, Vec<u8>)>,
    ) -> Result<Self, PackError> {
        let mut listed = Vec::new();
        for (path, content) in &contents {
            let file = PackageFile::of(path, content)
                .map_err(|_| PackError::ProgramName(PathBuf::from(path)))?;
            listed.push(json!({
                "path": path,
                "size": file.size,
                "sha256": hex(&file.sha256),
            }));
        }
        manifest.insert("entry".into(), entry.into());
        manifest.insert("files".into(), listed.into());
        // Strings, numbers, lists and objects only: serialising cannot fail.
        let bytes = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
        let file = decode(&bytes)?;
        Ok(Self {
            bytes,
            file,
            contents,
        })
    }

    /// What the plugin says of itself.
    #[must_use]
    pub fn file(&self) -> &ManifestFile {
        &self.file
    }

    /// The files of the package, each with its path in it.
    #[must_use]
    pub fn contents(&self) -> &[(String, Vec<u8>)] {
        &self.contents
    }

    /// Write the package into the new folder `into`, signed with `key`.
    pub fn write(&self, into: &Path, key: &SigningKey) -> Result<PathBuf, PackError> {
        if into.exists() {
            return Err(PackError::Exists(into.to_path_buf()));
        }
        let files: Vec<(&str, &[u8])> = self
            .contents
            .iter()
            .map(|(path, content)| (path.as_str(), content.as_slice()))
            .collect();
        write_package(into, &self.bytes, &files, Some(key)).map_err(PackError::Write)
    }
}

/// The manifest in the file `description`, which lacks `entry` and `files`.
fn describe(description: &Path) -> Result<Map<String, Value>, PackError> {
    describe_with(description, None)
}

/// The same, whose `entry` may be the one it is `known` to have.
fn describe_with(
    description: &Path,
    known: Option<&Map<String, Value>>,
) -> Result<Map<String, Value>, PackError> {
    let bytes = read(description)?;
    let Ok(Value::Object(mut manifest)) = serde_json::from_slice(&bytes) else {
        return Err(PackError::Description);
    };
    if known.is_some() && manifest.get("entry").and_then(Value::as_object) == known {
        manifest.remove("entry");
    }
    if bytes.len() > MAX_MANIFEST_BYTES
        || manifest.contains_key("entry")
        || manifest.contains_key("files")
    {
        return Err(PackError::Description);
    }
    Ok(manifest)
}

/// Package the plugin described by the file `description`, with the
/// `programs` that run it on each system, into the new folder `into`,
/// signed with `key`: [`Draft::of_programs`], written.
pub fn pack(
    description: &Path,
    programs: &[(Target, PathBuf)],
    into: &Path,
    key: &SigningKey,
) -> Result<PathBuf, PackError> {
    Draft::of_programs(description, programs)?.write(into, key)
}

/// Package the script described by the file `description` into the new
/// folder `into`, signed with `key`: [`Draft::of_script`], written.
pub fn pack_script(
    description: &Path,
    entry: &str,
    files: &[(String, Vec<u8>)],
    into: &Path,
    key: &SigningKey,
) -> Result<PathBuf, PackError> {
    Draft::of_script(description, entry, files.to_vec())?.write(into, key)
}

/// Write the signed package in `folder`, made by [`pack`] or [`pack_script`], as the new file
/// `into`: `<id>-<version>.orplugin` (ADR-0346).
pub fn one_file(folder: &Path, into: &Path) -> Result<(), PackError> {
    if into.exists() {
        return Err(PackError::Exists(into.to_path_buf()));
    }
    archive::write(folder, into).map_err(PackError::Package)
}

fn read(path: &Path) -> Result<Vec<u8>, PackError> {
    fs::read(path).map_err(|error| PackError::Read {
        path: path.to_path_buf(),
        error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Arch, Os, MANIFEST_FILE_NAME};
    use crate::scratch::Scratch;

    const WINDOWS: Target = Target {
        os: Os::Windows,
        arch: Arch::X86_64,
    };
    const LINUX: Target = Target {
        os: Os::Linux,
        arch: Arch::X86_64,
    };

    fn description() -> Value {
        json!({
            "format": "openrecord.plugin",
            "version": 1,
            "id": "org.example.notes",
            "name": "Notes",
            "plugin_version": "1.2.0",
            "publisher": "Example",
            "license": "MIT",
            "kind": "media-process",
            "host_api": "0.1.1",
            "capabilities": ["notify"]
        })
    }

    /// Pack `description` with a program for each of `targets`.
    fn packed(description: &Value, targets: &[Target]) -> (Scratch, Result<PathBuf, PackError>) {
        let scratch = Scratch::new("pack");
        let root = scratch.path();
        fs::create_dir_all(root).unwrap();
        let file = root.join("plugin.json");
        fs::write(&file, serde_json::to_vec(description).unwrap()).unwrap();
        let program = root.join("notes");
        fs::write(&program, b"a program").unwrap();
        let programs: Vec<(Target, PathBuf)> = targets
            .iter()
            .map(|&target| (target, program.clone()))
            .collect();
        let key = SigningKey::from_seed(&[1; 32]);
        let result = pack(&file, &programs, &root.join("package"), &key);
        (scratch, result)
    }

    #[test]
    fn a_package_holds_a_program_per_system_and_a_manifest_that_reads() {
        let (_scratch, package) = packed(&description(), &[WINDOWS, LINUX]);
        let package = package.unwrap();
        let file = decode(&fs::read(package.join(MANIFEST_FILE_NAME)).unwrap()).unwrap();
        assert_eq!(file.manifest().name, "Notes");
        for (target, path) in [
            (WINDOWS, "bin/windows-x86_64/notes"),
            (LINUX, "bin/linux-x86_64/notes"),
        ] {
            let entry = file.entry().for_target(target).map(PackagePath::as_str);
            assert_eq!(entry, Some(path));
            assert_eq!(fs::read(package.join(path)).unwrap(), b"a program");
        }
        assert_eq!(file.files().len(), 2);
    }

    #[test]
    fn what_open_record_would_refuse_is_not_packaged() {
        let refused = |description: &Value, targets: &[Target]| {
            let (scratch, result) = packed(description, targets);
            assert!(!scratch.path().join("package").exists());
            result.unwrap_err()
        };
        let set = |key: &str, value: Value| {
            let mut changed = description();
            changed[key] = value;
            changed
        };
        assert!(matches!(refused(&description(), &[]), PackError::Programs));
        assert!(matches!(
            refused(&description(), &[LINUX, LINUX]),
            PackError::Programs
        ));
        assert!(matches!(
            refused(&set("files", json!([])), &[LINUX]),
            PackError::Description
        ));
        assert!(matches!(
            refused(&json!([]), &[LINUX]),
            PackError::Description
        ));
        assert!(matches!(
            refused(&set("licence", json!("MIT")), &[LINUX]),
            PackError::Manifest(_)
        ));
    }

    #[test]
    fn a_component_is_packaged_once_for_every_system() {
        let scratch = Scratch::new("pack-component");
        let root = scratch.path();
        let mut description = description();
        description["kind"] = json!("component");
        description["capabilities"] = json!(["notify", {"storage": {"quota_bytes": 64}}]);
        let file = root.join("plugin.json");
        fs::write(&file, serde_json::to_vec(&description).unwrap()).unwrap();
        let program = root.join("counter.wasm");
        let example = wat::parse_str(include_str!("../components/run_counter.wat")).unwrap();
        fs::write(&program, &example).unwrap();
        let key = SigningKey::from_seed(&[1; 32]);
        let into = root.join("package");
        let one = [(WINDOWS, program.clone())];

        let two = [(WINDOWS, program.clone()), (LINUX, program.clone())];
        assert!(matches!(
            pack(&file, &two, &into, &key),
            Err(PackError::OneComponent)
        ));
        let package = pack(&file, &one, &into, &key).unwrap();
        let read = decode(&fs::read(package.join(MANIFEST_FILE_NAME)).unwrap()).unwrap();
        for target in [WINDOWS, LINUX] {
            let entry = read.entry().for_target(target).map(PackagePath::as_str);
            assert_eq!(entry, Some("bin/counter.wasm"));
        }
        assert_eq!(fs::read(package.join("bin/counter.wasm")).unwrap(), example);

        // One that asks for more than its manifest: its author is told
        // here, not its users.
        description["capabilities"] = json!(["notify"]);
        fs::write(&file, serde_json::to_vec(&description).unwrap()).unwrap();
        let refused = pack(&file, &one, &root.join("refused"), &key);
        assert!(matches!(
            refused,
            Err(PackError::Component(ComponentError::Gate(_)))
        ));
        assert!(!root.join("refused").exists());
    }

    #[test]
    fn a_package_is_never_written_over_another() {
        let (scratch, package) = packed(&description(), &[LINUX]);
        let package = package.unwrap();
        let again = pack(
            &scratch.path().join("plugin.json"),
            &[(LINUX, scratch.path().join("notes"))],
            &package,
            &SigningKey::from_seed(&[1; 32]),
        );
        assert!(matches!(again, Err(PackError::Exists(_))));
    }

    #[test]
    fn a_package_becomes_one_file_that_is_never_written_over_another() {
        let (scratch, package) = packed(&description(), &[LINUX]);
        let package = package.unwrap();
        let file = scratch.path().join("org.example.notes-1.2.0.orplugin");
        one_file(&package, &file).unwrap();
        let written = fs::read(&file).unwrap();
        assert!(matches!(
            one_file(&package, &file),
            Err(PackError::Exists(_))
        ));
        assert_eq!(fs::read(&file).unwrap(), written);
        let unsigned = scratch.path().join("unsigned.orplugin");
        fs::remove_file(package.join("openrecord-plugin.sig")).unwrap();
        assert!(matches!(
            one_file(&package, &unsigned),
            Err(PackError::Package(PackageError::Unsigned))
        ));
        assert!(!unsigned.exists());
    }

    #[test]
    fn two_seeds_are_never_the_same() {
        assert_ne!(new_seed().unwrap(), new_seed().unwrap());
    }
}
