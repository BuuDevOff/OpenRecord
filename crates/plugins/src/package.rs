//! Reading a plugin package (ADR-0064, ADR-0233).
//!
//! A package, format 1, is a folder:
//!
//! ```text
//! <package>/
//!   openrecord-plugin.json   the manifest
//!   openrecord-plugin.sig    96 bytes: the publisher's signature of it
//!   bin/notes.exe            every file the manifest lists, nothing else
//! ```
//!
//! A single-file archive (`.orplugin`) needs a zip or tar reader, which
//! the workspace does not have; it waits for the owner's approval of that
//! dependency (ADR-0233).
//!
//! [`check`] reads a package in this order and stops at the first
//! failure:
//!
//! 1. the manifest's size (64 KiB) and the signature file's (96 bytes: one
//!    cut short or padded is a signature that does not match);
//! 2. the signature, over the manifest's exact bytes, by a key that may
//!    sign packages: a publisher key of the trust store, or the publisher
//!    key an accepted registry index names — before the manifest is
//!    parsed;
//! 3. the manifest ([`crate::manifest::decode`]), then the key's right to
//!    sign this plugin (the publisher's identifier prefix, or the index
//!    listing this version with this manifest, not revoked; revocation
//!    wins over a trusted key), then the runtime, the host API and the
//!    entry for this system;
//! 4. the folder: no link or special file, no file or folder the manifest
//!    does not list, every listed file present with its size and SHA-256,
//!    256 MiB in all.
//!
//! Nothing is copied before steps 1 to 3 pass. When a staging folder is
//! given, each file is hashed while it is copied there, and the copy is
//! what counts: a file changed in the source after it was read does not
//! reach the installed plugin. An unsigned package passes step 2 only
//! when it is a component in developer mode — and then stops at the
//! runtime check, since this build runs no components. An unsigned
//! process plugin is never accepted.
//!
//! Errors carry no path and no text from the package.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use openrecord_application::ports::plugin_host::{PluginHostError, SignatureState};
use openrecord_domain::plugin::{PluginKind, PluginVersion};
use thiserror::Error;

use crate::compatibility::{entry_to_run, CompatibilityError};
use crate::durable::write_synced;
use crate::manifest::{
    decode, ManifestFile, ManifestFileError, PackagePath, Target, MANIFEST_FILE_NAME,
    MAX_MANIFEST_BYTES,
};
use crate::registry::{RegistryIndex, Vouch};
use crate::signature::{sha256, Sha256, Signature, Signed, SIGNATURE_FILE_BYTES};
use crate::trust::TrustStore;

/// The signature's file name in a package.
pub const SIGNATURE_FILE_NAME: &str = "openrecord-plugin.sig";

/// Largest package, all files together, in bytes (ADR-0064).
pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;

/// Bytes read at a time while hashing.
const CHUNK: usize = 64 * 1024;

/// Why a package was refused. Carries no path and no package text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PackageError {
    /// The folder or its manifest could not be read.
    #[error("the package could not be read")]
    Unreadable,
    /// The manifest is over 64 KiB, or the files add up to more than
    /// 256 MiB.
    #[error("the package is too large")]
    TooLarge,
    /// No signature, and the package is not a component in developer
    /// mode.
    #[error("the package is not signed")]
    Unsigned,
    /// The key is not trusted for this plugin, or the signature does not
    /// match or is not 96 bytes.
    #[error("the package is not signed by a trusted key")]
    Untrusted,
    /// The registry index revoked this version.
    #[error("the registry withdrew this plugin version")]
    Revoked,
    /// The manifest breaks a rule.
    #[error("the manifest is not valid: {0}")]
    Manifest(ManifestFileError),
    /// The plugin does not run on this build.
    #[error(transparent)]
    Incompatible(CompatibilityError),
    /// A link, a special file, or a file or folder the manifest does not
    /// list.
    #[error("the package holds a file its manifest does not list")]
    Unlisted,
    /// A listed file is missing, or its size or SHA-256 differs.
    #[error("a file of the package is missing or was changed")]
    Changed,
    /// The staging folder could not be written.
    #[error("the package could not be unpacked")]
    Staging,
}

impl PackageError {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::Manifest(error) => error.host_error(),
            Self::Unreadable | Self::TooLarge => PluginHostError::Invalid,
            Self::Unsigned => PluginHostError::Unsigned,
            Self::Untrusted => PluginHostError::Untrusted,
            Self::Revoked => PluginHostError::Revoked,
            Self::Incompatible(error) => error.host_error(),
            Self::Unlisted | Self::Changed => PluginHostError::Damaged,
            Self::Staging => PluginHostError::Storage,
        }
    }
}

/// What a package is checked against.
#[derive(Debug, Clone, Copy)]
pub struct Checks<'a> {
    /// The keys the user trusts.
    pub trust: &'a TrustStore,
    /// The last registry index accepted, if any and not expired.
    pub index: Option<&'a RegistryIndex>,
    /// Developer mode (Settings > Advanced, off by default).
    pub developer_mode: bool,
    /// The host API this build provides.
    pub host_api: PluginVersion,
    /// This system, if a manifest can name it.
    pub target: Option<Target>,
}

/// A package that passed every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedPackage {
    /// The manifest file, read and checked.
    pub file: ManifestFile,
    /// The SHA-256 of the manifest's bytes, which the registry lists.
    pub manifest_sha256: [u8; 32],
    /// Who vouches for it.
    pub signature: SignatureState,
    /// The name the trust store gives the key that signed it, when that
    /// key is what vouches for it.
    pub signer: Option<String>,
    /// The file to start, relative to the package folder.
    pub entry: PackagePath,
}

/// The folder of the package the user picked: `picked` itself when it is
/// a folder, or the folder that holds it when it is a package's manifest
/// or signature file. Any other file is no package
/// ([`PackageError::Unreadable`]).
pub fn folder_of(picked: &Path) -> Result<&Path, PackageError> {
    if picked.is_dir() {
        return Ok(picked);
    }
    let named = picked
        .file_name()
        .is_some_and(|name| name == MANIFEST_FILE_NAME || name == SIGNATURE_FILE_NAME);
    match picked.parent() {
        Some(folder) if named => Ok(folder),
        _ => Err(PackageError::Unreadable),
    }
}

/// Check the package in `folder` and, when `stage_into` is given, copy
/// it into that folder, which must not exist yet. On failure, a staging
/// folder this call created is removed.
pub fn check(
    folder: &Path,
    checks: &Checks<'_>,
    stage_into: Option<&Path>,
) -> Result<CheckedPackage, PackageError> {
    let manifest_bytes = read_capped(&folder.join(MANIFEST_FILE_NAME), MAX_MANIFEST_BYTES)?
        .ok_or(PackageError::Unreadable)?;
    let signature_bytes = read_capped(&folder.join(SIGNATURE_FILE_NAME), SIGNATURE_FILE_BYTES)
        .map_err(|error| match error {
            PackageError::TooLarge => PackageError::Untrusted,
            other => other,
        })?;
    let signature = signature_bytes
        .as_deref()
        .map(|bytes| Signature::decode(bytes).map_err(|_| PackageError::Untrusted))
        .transpose()?;
    if let Some(signature) = &signature {
        let key = signature.key();
        let may_sign = checks.trust.publishers().iter().any(|p| p.key == key)
            || checks.index.is_some_and(|index| {
                index
                    .plugins()
                    .iter()
                    .any(|plugin| plugin.publisher_key == key)
            });
        if !may_sign {
            return Err(PackageError::Untrusted);
        }
        signature
            .verify(Signed::Manifest, &manifest_bytes)
            .map_err(|_| PackageError::Untrusted)?;
    }
    let file = decode(&manifest_bytes).map_err(PackageError::Manifest)?;
    let manifest_sha256 = sha256(&manifest_bytes);
    let state = vouch(&file, manifest_sha256, signature.as_ref(), checks)?;
    let entry = entry_to_run(&file, checks.host_api, checks.target)
        .map_err(PackageError::Incompatible)?
        .clone();
    check_listing(folder, &file)?;
    let signer = match (state, &signature) {
        (SignatureState::TrustedKey, Some(signature)) => checks
            .trust
            .publisher_for(signature.key(), &file.manifest().id)
            .map(|publisher| publisher.name.clone()),
        _ => None,
    };
    let checked = CheckedPackage {
        file,
        manifest_sha256,
        signature: state,
        signer,
        entry,
    };
    match stage_into {
        None => {
            for listed in checked.file.files() {
                hash_file(&folder.join(listed.path.as_str()), listed, None)?;
            }
        }
        Some(staging) => {
            fs::create_dir_all(staging.parent().ok_or(PackageError::Staging)?)
                .map_err(|_| PackageError::Staging)?;
            fs::create_dir(staging).map_err(|_| PackageError::Staging)?;
            let staged = stage(
                folder,
                staging,
                &checked,
                &manifest_bytes,
                signature_bytes.as_deref(),
            );
            if let Err(error) = staged {
                let _ = fs::remove_dir_all(staging);
                return Err(error);
            }
        }
    }
    Ok(checked)
}

/// Step 3's trust decision, once the manifest says which plugin it is.
fn vouch(
    file: &ManifestFile,
    manifest_sha256: [u8; 32],
    signature: Option<&Signature>,
    checks: &Checks<'_>,
) -> Result<SignatureState, PackageError> {
    let manifest = file.manifest();
    let key = signature.map(Signature::key);
    let listed = checks
        .index
        .map(|index| index.vouch(&manifest.id, manifest.version, &manifest_sha256, key));
    if listed == Some(Vouch::Revoked) {
        return Err(PackageError::Revoked);
    }
    match key {
        None if checks.developer_mode && manifest.kind == PluginKind::Component => {
            Ok(SignatureState::DeveloperUnsigned)
        }
        None => Err(PackageError::Unsigned),
        Some(_) if listed == Some(Vouch::Listed) => Ok(SignatureState::Registry),
        Some(key) if checks.trust.publisher_for(key, &manifest.id).is_some() => {
            Ok(SignatureState::TrustedKey)
        }
        Some(_) => Err(PackageError::Untrusted),
    }
}

/// Step 4 without the hashes: every entry of the folder is the manifest,
/// the signature, a listed file or a folder on the way to one.
fn check_listing(folder: &Path, file: &ManifestFile) -> Result<(), PackageError> {
    let mut files: HashSet<String> = file
        .files()
        .iter()
        .map(|listed| listed.path.as_str().to_owned())
        .collect();
    let mut folders = HashSet::new();
    for path in &files {
        let mut at = 0;
        while let Some(slash) = path[at..].find('/') {
            folders.insert(path[..at + slash].to_owned());
            at += slash + 1;
        }
    }
    files.insert(MANIFEST_FILE_NAME.to_owned());
    files.insert(SIGNATURE_FILE_NAME.to_owned());
    let total: u64 = file.files().iter().map(|listed| listed.size).sum();
    if total > MAX_PACKAGE_BYTES {
        return Err(PackageError::TooLarge);
    }
    walk(folder, "", &files, &folders)
}

fn walk(
    folder: &Path,
    prefix: &str,
    files: &HashSet<String>,
    folders: &HashSet<String>,
) -> Result<(), PackageError> {
    let entries = fs::read_dir(folder).map_err(|_| PackageError::Unreadable)?;
    for entry in entries {
        let entry = entry.map_err(|_| PackageError::Unreadable)?;
        let name = entry.file_name();
        // A name that is not UTF-8 cannot be listed.
        let name = name.to_str().ok_or(PackageError::Unlisted)?;
        let relative = format!("{prefix}{name}");
        // `file_type` does not follow links: a link is neither a file nor
        // a folder here, and is refused.
        let kind = entry.file_type().map_err(|_| PackageError::Unreadable)?;
        if kind.is_file() && files.contains(&relative) {
            continue;
        }
        if kind.is_dir() && folders.contains(&relative) {
            walk(&entry.path(), &format!("{relative}/"), files, folders)?;
            continue;
        }
        return Err(PackageError::Unlisted);
    }
    Ok(())
}

/// Copy the manifest, the signature and every listed file into
/// `staging`, hashing each while it is copied. Each is synced: the state
/// that names the installed folder is, so a power cut must not leave it
/// naming a folder whose manifest is empty.
fn stage(
    folder: &Path,
    staging: &Path,
    checked: &CheckedPackage,
    manifest_bytes: &[u8],
    signature_bytes: Option<&[u8]>,
) -> Result<(), PackageError> {
    write_synced(&staging.join(MANIFEST_FILE_NAME), manifest_bytes)
        .map_err(|_| PackageError::Staging)?;
    if let Some(bytes) = signature_bytes {
        write_synced(&staging.join(SIGNATURE_FILE_NAME), bytes)
            .map_err(|_| PackageError::Staging)?;
    }
    for listed in checked.file.files() {
        let target = staging.join(listed.path.as_str());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| PackageError::Staging)?;
        }
        hash_file(&folder.join(listed.path.as_str()), listed, Some(&target))?;
    }
    #[cfg(unix)]
    mark_executable(&staging.join(checked.entry.as_str()))?;
    Ok(())
}

/// Read `path` and check its size and SHA-256 against `listed`, copying
/// it to `copy_to` on the way.
fn hash_file(
    path: &Path,
    listed: &crate::manifest::PackageFile,
    copy_to: Option<&Path>,
) -> Result<(), PackageError> {
    let mut source = File::open(path).map_err(|_| PackageError::Changed)?;
    let mut target = copy_to
        .map(|path| {
            File::options()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|_| PackageError::Staging)
        })
        .transpose()?;
    let mut hasher = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = vec![0_u8; CHUNK];
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(PackageError::Changed),
        };
        size += read as u64;
        if size > listed.size {
            return Err(PackageError::Changed);
        }
        hasher.update(&buffer[..read]);
        if let Some(target) = &mut target {
            target
                .write_all(&buffer[..read])
                .map_err(|_| PackageError::Staging)?;
        }
    }
    if size != listed.size || hasher.finish() != listed.sha256 {
        return Err(PackageError::Changed);
    }
    if let Some(target) = target {
        target.sync_all().map_err(|_| PackageError::Staging)?;
    }
    Ok(())
}

/// Read at most `cap` bytes of `path`: `None` when it does not exist,
/// [`PackageError::TooLarge`] when it holds more.
fn read_capped(path: &Path, cap: usize) -> Result<Option<Vec<u8>>, PackageError> {
    let file = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => File::open(path).map_err(|_| PackageError::Unreadable)?,
        Ok(_) => return Err(PackageError::Unlisted),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(PackageError::Unreadable),
    };
    let mut bytes = Vec::new();
    file.take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| PackageError::Unreadable)?;
    if bytes.len() > cap {
        return Err(PackageError::TooLarge);
    }
    Ok(Some(bytes))
}

/// Let the entry run: a copy is not executable on Unix.
#[cfg(unix)]
fn mark_executable(path: &Path) -> Result<(), PackageError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|_| PackageError::Staging)
}

/// Write a package folder at `into` from a manifest's bytes, the files
/// it lists (path and content) and, when `key` is given, its signature:
/// what a publisher's packaging tool does, and what the tests use.
pub fn write_package(
    into: &Path,
    manifest_bytes: &[u8],
    files: &[(&str, &[u8])],
    key: Option<&crate::signature::SigningKey>,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(into)?;
    fs::write(into.join(MANIFEST_FILE_NAME), manifest_bytes)?;
    if let Some(key) = key {
        fs::write(
            into.join(SIGNATURE_FILE_NAME),
            key.sign(Signed::Manifest, manifest_bytes).encode(),
        )?;
    }
    for (path, bytes) in files {
        let target = into.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, bytes)?;
    }
    Ok(into.to_path_buf())
}

#[cfg(test)]
mod tests;
