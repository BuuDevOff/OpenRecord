//! Packages a plugin for its author (ADR-0306): from a description and
//! one program per system, the signed folder Open Record installs.
//!
//! The description, `plugin.json`, is the manifest without `entry` and
//! `files`, which are found here: each program becomes
//! `bin/<system>/<its file name>`, with its size and SHA-256. The result
//! is read back as Open Record reads it before anything is written, so a
//! package that leaves here is one Open Record accepts from a publisher
//! it trusts.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use thiserror::Error;

use crate::manifest::{
    decode, ManifestFileError, PackageFile, PackagePath, Target, MAX_MANIFEST_BYTES,
};
use crate::package::write_package;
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
    /// Open Record would refuse the manifest.
    #[error("the manifest is refused: {0}")]
    Manifest(#[from] ManifestFileError),
    /// The package's folder already exists.
    #[error("{} already exists", .0.display())]
    Exists(PathBuf),
    /// The package could not be written.
    #[error("the package could not be written: {0}")]
    Write(io::Error),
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

/// Package the plugin described by the file `description`, with the
/// `programs` that run it on each system, into the new folder `into`,
/// signed with `key`.
pub fn pack(
    description: &Path,
    programs: &[(Target, PathBuf)],
    into: &Path,
    key: &SigningKey,
) -> Result<PathBuf, PackError> {
    if programs.is_empty() {
        return Err(PackError::Programs);
    }
    let bytes = read(description)?;
    let Ok(Value::Object(mut manifest)) = serde_json::from_slice(&bytes) else {
        return Err(PackError::Description);
    };
    if bytes.len() > MAX_MANIFEST_BYTES
        || manifest.contains_key("entry")
        || manifest.contains_key("files")
    {
        return Err(PackError::Description);
    }

    let mut entry = Map::new();
    let mut listed = Vec::new();
    let mut contents = Vec::new();
    for (target, program) in programs {
        let content = read(program)?;
        let path = program
            .file_name()
            .and_then(|name| name.to_str())
            .map(|name| format!("bin/{target}/{name}"))
            .filter(|path| PackagePath::parse(path).is_ok())
            .ok_or_else(|| PackError::ProgramName(program.clone()))?;
        let file = PackageFile::of(&path, &content)
            .map_err(|_| PackError::ProgramName(program.clone()))?;
        listed.push(json!({
            "path": path,
            "size": file.size,
            "sha256": hex(&file.sha256),
        }));
        if entry.insert(target.to_string(), json!(path)).is_some() {
            return Err(PackError::Programs);
        }
        contents.push((path, content));
    }
    manifest.insert("entry".into(), entry.into());
    manifest.insert("files".into(), listed.into());
    // Strings, numbers, lists and objects only: serialising cannot fail.
    let manifest = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
    decode(&manifest)?;

    if into.exists() {
        return Err(PackError::Exists(into.to_path_buf()));
    }
    let files: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(path, content)| (path.as_str(), content.as_slice()))
        .collect();
    write_package(into, &manifest, &files, Some(key)).map_err(PackError::Write)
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
    fn two_seeds_are_never_the_same() {
        assert_ne!(new_seed().unwrap(), new_seed().unwrap());
    }
}
