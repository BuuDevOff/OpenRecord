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
//! The same package also travels as one file, `.orplugin` ([`archive`],
//! ADR-0346), held to the same checks. [`read`] takes either.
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
//! reach the installed plugin.
//!
//! A package nobody vouches for, unsigned or signed by an unknown key, is
//! refused at step 2 unless the caller asks for it ([`Unvouched`]): to show
//! it to the user with a warning, or because the user accepted that very
//! manifest (ADR-0448). Even then a signature that does not match, a
//! withdrawn version and an identifier the registry gives to another key
//! are refused.
//!
//! Errors carry no path and no text from the package.

pub mod archive;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use openrecord_application::ports::plugin_host::{PluginHostError, SignatureState};
use openrecord_domain::plugin::PluginVersion;
use thiserror::Error;

use crate::card_effect;
use crate::compatibility::{entry_to_run, CompatibilityError};
use crate::component;
use crate::durable::write_synced;
use crate::manifest::{
    decode, ManifestFile, ManifestFileError, PackageFile, PackagePath, Target, MANIFEST_FILE_NAME,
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
    /// No signature, and the caller takes none without.
    #[error("the package is not signed")]
    Unsigned,
    /// The key is not trusted for this plugin, the registry gives its
    /// identifier to another key, or the signature does not match or is not
    /// 96 bytes.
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
    /// A listed file's path is too long for a package in one file.
    #[error("a path is too long for a package in one file: a name holds 100 bytes, and the folder before it 155")]
    LongPath,
    /// The staging folder, or the package in one file, could not be
    /// written.
    #[error("the package could not be written")]
    Staging,
}

impl PackageError {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::Manifest(error) => error.host_error(),
            Self::Unreadable | Self::TooLarge | Self::LongPath => PluginHostError::Invalid,
            Self::Unsigned => PluginHostError::Unsigned,
            Self::Untrusted => PluginHostError::Untrusted,
            Self::Revoked => PluginHostError::Revoked,
            Self::Incompatible(error) => error.host_error(),
            Self::Unlisted | Self::Changed => PluginHostError::Damaged,
            Self::Staging => PluginHostError::Storage,
        }
    }
}

/// What becomes of a package nobody vouches for: not signed, or signed by a
/// key neither the user nor the registry knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Unvouched {
    /// It is refused.
    #[default]
    Refuse,
    /// It is read, for the user to be shown it with a warning. Never enough
    /// to run it.
    Show,
    /// It is taken when its manifest has this SHA-256: the user was warned
    /// about that one and accepted it.
    Accepted([u8; 32]),
}

/// What a package is checked against.
#[derive(Debug, Clone, Copy)]
pub struct Checks<'a> {
    /// The keys the user trusts.
    pub trust: &'a TrustStore,
    /// The last registry index accepted, if any and not expired.
    pub index: Option<&'a RegistryIndex>,
    /// What becomes of a package nobody vouches for.
    pub unvouched: Unvouched,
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

/// What the package the user picked says it is: its manifest and who
/// vouches for it, as [`check`]'s first steps read them. Its other files are
/// neither read nor hashed: nothing may be installed on this alone.
pub fn glance(picked: &Path, checks: &Checks<'_>) -> Result<CheckedPackage, PackageError> {
    if archive::is_one_file(picked) {
        let mut file = File::open(picked).map_err(|_| PackageError::Unreadable)?;
        let (manifest, signature) = archive::read_head(&mut file)?;
        return check_head(&manifest, Some(&signature), checks);
    }
    let folder = folder_of(picked)?;
    let manifest = read_capped(&folder.join(MANIFEST_FILE_NAME), MAX_MANIFEST_BYTES)?
        .ok_or(PackageError::Unreadable)?;
    let signature = read_capped(&folder.join(SIGNATURE_FILE_NAME), SIGNATURE_FILE_BYTES)?;
    check_head(&manifest, signature.as_deref(), checks)
}

/// Check the package the user picked, one file or a folder (see
/// [`folder_of`]), copying it into `stage_into` when it is given, as
/// [`check`] does. A component is compiled too, and none of its code run.
/// Without `stage_into` nothing is written; on failure nothing is left.
pub fn read(
    picked: &Path,
    checks: &Checks<'_>,
    stage_into: Option<&Path>,
) -> Result<CheckedPackage, PluginHostError> {
    if archive::is_one_file(picked) {
        return archive::check(picked, checks, stage_into);
    }
    let folder = folder_of(picked).map_err(PackageError::host_error)?;
    let checked = check(folder, checks, stage_into).map_err(PackageError::host_error)?;
    compiled(checked, stage_into.unwrap_or(folder), stage_into)
}

/// `checked`, whose files are in `folder`, once its component compiles; if
/// it does not, the folder it was `staged` into is removed.
fn compiled(
    checked: CheckedPackage,
    folder: &Path,
    staged: Option<&Path>,
) -> Result<CheckedPackage, PluginHostError> {
    let usable = component::check_package(folder, &checked)
        .and_then(|()| card_effect::check_package(folder, &checked));
    match usable {
        Ok(()) => Ok(checked),
        Err(error) => {
            if let Some(staged) = staged {
                let _ = fs::remove_dir_all(staged);
            }
            Err(error)
        }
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
    let checked = check_head(&manifest_bytes, signature_bytes.as_deref(), checks)?;
    check_listing(folder, &checked.file)?;
    match stage_into {
        None => {
            for listed in checked.file.files() {
                hash_file(&folder.join(listed.path.as_str()), listed, None)?;
            }
        }
        Some(staging) => stage(staging, |staging| {
            stage_head(staging, &manifest_bytes, signature_bytes.as_deref())?;
            for listed in checked.file.files() {
                let target = staged_file(staging, listed)?;
                hash_file(&folder.join(listed.path.as_str()), listed, Some(&target))?;
            }
            make_runnable(staging, &checked)
        })?,
    }
    Ok(checked)
}

/// Steps 1 to 3: the signature over the manifest's bytes, then the
/// manifest, who vouches for it and whether it runs here. Nothing else of
/// the package is read.
fn check_head(
    manifest_bytes: &[u8],
    signature_bytes: Option<&[u8]>,
    checks: &Checks<'_>,
) -> Result<CheckedPackage, PackageError> {
    let signature = signature_bytes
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
        if !may_sign && checks.unvouched == Unvouched::Refuse {
            return Err(PackageError::Untrusted);
        }
        signature
            .verify(Signed::Manifest, manifest_bytes)
            .map_err(|_| PackageError::Untrusted)?;
    }
    let file = decode(manifest_bytes).map_err(PackageError::Manifest)?;
    let manifest_sha256 = sha256(manifest_bytes);
    let state = vouch(&file, manifest_sha256, signature.as_ref(), checks)?;
    let entry = entry_to_run(&file, checks.host_api, checks.target)
        .map_err(PackageError::Incompatible)?
        .clone();
    let signer = match (state, &signature) {
        (SignatureState::TrustedKey, Some(signature)) => checks
            .trust
            .publisher_for(signature.key(), &file.manifest().id)
            .map(|publisher| publisher.name.clone()),
        _ => None,
    };
    Ok(CheckedPackage {
        file,
        manifest_sha256,
        signature: state,
        signer,
        entry,
    })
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
    if let Some(key) = key {
        if listed == Some(Vouch::Listed) {
            return Ok(SignatureState::Registry);
        }
        if checks.trust.publisher_for(key, &manifest.id).is_some() {
            return Ok(SignatureState::TrustedKey);
        }
    }
    // Never offered under an identifier the registry gave to another key; a
    // copy accepted before that keeps running.
    let taken = checks.index.is_some_and(|index| {
        index
            .plugins()
            .iter()
            .any(|plugin| plugin.id == manifest.id && Some(plugin.publisher_key) != key)
    });
    let taken_in = match checks.unvouched {
        Unvouched::Refuse => false,
        Unvouched::Show => true,
        Unvouched::Accepted(digest) => digest == manifest_sha256,
    };
    match key {
        _ if taken && checks.unvouched == Unvouched::Show => Err(PackageError::Untrusted),
        None if taken_in => Ok(SignatureState::Unsigned),
        Some(_) if taken_in => Ok(SignatureState::UnknownKey),
        None => Err(PackageError::Unsigned),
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
    check_total(file)?;
    walk(folder, "", &files, &folders)
}

/// Whether the files `file` lists add up to no more than a package may
/// hold.
fn check_total(file: &ManifestFile) -> Result<(), PackageError> {
    let total: u64 = file.files().iter().map(|listed| listed.size).sum();
    if total > MAX_PACKAGE_BYTES {
        return Err(PackageError::TooLarge);
    }
    Ok(())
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

/// Make the folder `staging`, which must not exist yet, and `fill` it; it
/// is removed again when that fails.
fn stage(
    staging: &Path,
    fill: impl FnOnce(&Path) -> Result<(), PackageError>,
) -> Result<(), PackageError> {
    fs::create_dir_all(staging.parent().ok_or(PackageError::Staging)?)
        .map_err(|_| PackageError::Staging)?;
    fs::create_dir(staging).map_err(|_| PackageError::Staging)?;
    fill(staging).inspect_err(|_| {
        let _ = fs::remove_dir_all(staging);
    })
}

/// Write the manifest and the signature into `staging`. They are synced,
/// as every file is: the state that names the installed folder is, so a
/// power cut must not leave it naming a folder whose manifest is empty.
fn stage_head(
    staging: &Path,
    manifest_bytes: &[u8],
    signature_bytes: Option<&[u8]>,
) -> Result<(), PackageError> {
    write_synced(&staging.join(MANIFEST_FILE_NAME), manifest_bytes)
        .map_err(|_| PackageError::Staging)?;
    if let Some(bytes) = signature_bytes {
        write_synced(&staging.join(SIGNATURE_FILE_NAME), bytes)
            .map_err(|_| PackageError::Staging)?;
    }
    Ok(())
}

/// Where `listed` goes in `staging`, its folder made.
fn staged_file(staging: &Path, listed: &PackageFile) -> Result<PathBuf, PackageError> {
    let target = staging.join(listed.path.as_str());
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|_| PackageError::Staging)?;
    }
    Ok(target)
}

/// Read `path` and check its size and SHA-256 against `listed`, copying
/// it to `copy_to` on the way.
fn hash_file(
    path: &Path,
    listed: &PackageFile,
    copy_to: Option<&Path>,
) -> Result<(), PackageError> {
    let mut source = File::open(path).map_err(|_| PackageError::Changed)?;
    copy_hashed(&mut source, listed, copy_to)
}

/// [`hash_to`], into the new file `copy_to` when it is given, synced.
fn copy_hashed(
    source: &mut dyn Read,
    listed: &PackageFile,
    copy_to: Option<&Path>,
) -> Result<(), PackageError> {
    let Some(path) = copy_to else {
        return hash_to(source, listed, &mut std::io::sink());
    };
    let mut target = File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| PackageError::Staging)?;
    hash_to(source, listed, &mut target)?;
    target.sync_all().map_err(|_| PackageError::Staging)
}

/// Read `source` to its end into `target`, never more than the size
/// `listed` gives, and check that size and its SHA-256.
fn hash_to(
    source: &mut dyn Read,
    listed: &PackageFile,
    target: &mut dyn Write,
) -> Result<(), PackageError> {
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
        target
            .write_all(&buffer[..read])
            .map_err(|_| PackageError::Staging)?;
    }
    if size != listed.size || hasher.finish() != listed.sha256 {
        return Err(PackageError::Changed);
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

/// Let the entry of the package staged in `staging` run: a copy is not
/// executable on Unix.
#[cfg(unix)]
fn make_runnable(staging: &Path, checked: &CheckedPackage) -> Result<(), PackageError> {
    use std::os::unix::fs::PermissionsExt;
    let entry = staging.join(checked.entry.as_str());
    fs::set_permissions(entry, fs::Permissions::from_mode(0o755)).map_err(|_| PackageError::Staging)
}

/// Let the entry run: nothing to do on this system.
#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // as on Unix
const fn make_runnable(_: &Path, _: &CheckedPackage) -> Result<(), PackageError> {
    Ok(())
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
