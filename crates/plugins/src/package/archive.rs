//! A plugin package in one file, `<id>-<version>.orplugin` (ADR-0064,
//! ADR-0346).
//!
//! The file is an uncompressed tar archive that any tool can list, and
//! only one such archive exists for a package:
//!
//! ```text
//! openrecord-plugin.json   the manifest
//! openrecord-plugin.sig    96 bytes: the publisher's signature of it
//! bin/notes.exe            each file the manifest lists, in its order
//! 1024 zero bytes          the end
//! ```
//!
//! [`check`] never does what an entry's header says. Once the manifest's
//! signature is good, the manifest gives the name, the size and the hash of
//! every entry, so the reader writes each header itself and compares: a
//! name that leaves the folder, a link, a size that lies, an entry too
//! many or out of order is a header that differs, and the package is
//! refused. The one number read from a header before that is the
//! manifest's size, held to 64 KiB. Nothing is compressed and the file's
//! length is known from the manifest, so it cannot grow as it is unpacked:
//! 256 MiB in all, checked before anything is written.
//!
//! The file is opened once for a whole check. As from a folder, each file
//! is hashed while it is copied into staging, and that copy is what is
//! installed.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::PluginKind;

use super::{
    check_head, check_listing, check_total, copy_hashed, folder_of, hash_to, make_runnable,
    read_capped, stage, stage_head, staged_file, CheckedPackage, Checks, PackageError,
    SIGNATURE_FILE_NAME,
};
use crate::component::{self, ComponentError, MAX_COMPONENT_BYTES};
use crate::manifest::{decode, ManifestFile, MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES};
use crate::signature::{Signature, Signed, SIGNATURE_FILE_BYTES};

/// The extension of a package in one file.
pub const EXTENSION: &str = "orplugin";

/// The unit of a tar archive, in bytes: a header is one, and each file's
/// bytes are filled up with zeros to a whole number of them.
const BLOCK: usize = 512;
/// The zero bytes that end the archive.
const END: usize = 2 * BLOCK;
/// Where a header holds the file's size, in octal digits.
const SIZE_AT: std::ops::Range<usize> = 124..135;
/// The longest name a header holds, and the longest folder before it.
const MAX_NAME: usize = 100;
const MAX_PREFIX: usize = 155;

type Block = [u8; BLOCK];

/// Whether `picked` is a file to read as a package in one file: any file
/// but the manifest or the signature of a package's folder.
#[must_use]
pub fn is_one_file(picked: &Path) -> bool {
    picked.is_file() && folder_of(picked).is_err()
}

/// Check the package in the file `path` with every check of
/// [`super::check`], in the same order, and compile its component, if it is
/// one. With `stage_into`, a folder that must not exist yet, it is unpacked
/// there; without, nothing is written. On failure nothing is left.
pub fn check(
    path: &Path,
    checks: &Checks<'_>,
    stage_into: Option<&Path>,
) -> Result<CheckedPackage, PluginHostError> {
    let mut archive = File::open(path).map_err(|_| PackageError::Unreadable.host_error())?;
    let (manifest, signature) = read_head(&mut archive).map_err(PackageError::host_error)?;
    let checked =
        check_head(&manifest, Some(&signature), checks).map_err(PackageError::host_error)?;
    check_length(&archive, manifest.len(), &checked.file).map_err(PackageError::host_error)?;
    let Some(staging) = stage_into else {
        inspect_files(&mut archive, &checked)?;
        return Ok(checked);
    };
    stage(staging, |staging| {
        stage_head(staging, &manifest, Some(&signature))?;
        for listed in checked.file.files() {
            expect_header(&mut archive, listed.path.as_str(), listed.size)?;
            let target = staged_file(staging, listed)?;
            let mut content = (&mut archive).take(listed.size);
            copy_hashed(&mut content, listed, Some(&target))?;
            expect_padding(&mut archive, listed.size)?;
        }
        expect_end(&mut archive)?;
        make_runnable(staging, &checked)
    })
    .map_err(PackageError::host_error)?;
    super::compiled(checked, staging, stage_into)
}

/// The manifest's bytes and the signature's: the first two entries.
pub(super) fn read_head(archive: &mut File) -> Result<(Vec<u8>, Vec<u8>), PackageError> {
    let mut first = [0; BLOCK];
    archive
        .read_exact(&mut first)
        .map_err(|_| PackageError::Unreadable)?;
    let size = octal(&first[SIZE_AT]).ok_or(PackageError::Unreadable)?;
    // Whatever is not the header of a manifest is not a package.
    if header(MANIFEST_FILE_NAME, size) != Some(first) {
        return Err(PackageError::Unreadable);
    }
    if size > MAX_MANIFEST_BYTES as u64 {
        return Err(PackageError::TooLarge);
    }
    let manifest = read_entry(archive, size)?;
    let signature_size = SIGNATURE_FILE_BYTES as u64;
    expect_header(archive, SIGNATURE_FILE_NAME, signature_size).map_err(|error| match error {
        PackageError::Unlisted => PackageError::Unsigned,
        other => other,
    })?;
    Ok((manifest, read_entry(archive, signature_size)?))
}

/// The `size` bytes of an entry, held to a manifest's size by the caller.
fn read_entry(archive: &mut File, size: u64) -> Result<Vec<u8>, PackageError> {
    let mut bytes = Vec::new();
    let read = archive.take(size).read_to_end(&mut bytes);
    if read.map_err(|_| PackageError::Unreadable)? as u64 != size {
        return Err(PackageError::Changed);
    }
    expect_padding(archive, size)?;
    Ok(bytes)
}

/// Whether the file is as long as the archive of `file`, whose manifest is
/// `manifest` bytes long.
fn check_length(archive: &File, manifest: usize, file: &ManifestFile) -> Result<(), PackageError> {
    check_total(file)?;
    let entry = |size: u64| (BLOCK as u64 + size).next_multiple_of(BLOCK as u64);
    let files: u64 = file.files().iter().map(|listed| entry(listed.size)).sum();
    let expected = entry(manifest as u64) + entry(SIGNATURE_FILE_BYTES as u64) + files + END as u64;
    let length = archive
        .metadata()
        .map_err(|_| PackageError::Unreadable)?
        .len();
    if length == expected {
        Ok(())
    } else {
        Err(PackageError::Changed)
    }
}

/// Hash every file where it is, and compile the component among them.
fn inspect_files(archive: &mut File, checked: &CheckedPackage) -> Result<(), PluginHostError> {
    let manifest = checked.file.manifest();
    for listed in checked.file.files() {
        expect_header(archive, listed.path.as_str(), listed.size)
            .map_err(PackageError::host_error)?;
        let mut content = Read::take(&mut *archive, listed.size);
        if manifest.kind == PluginKind::Component && listed.path == checked.entry {
            if listed.size > MAX_COMPONENT_BYTES {
                return Err(ComponentError::TooLarge.host_error());
            }
            let mut bytes = Vec::new();
            hash_to(&mut content, listed, &mut bytes).map_err(PackageError::host_error)?;
            component::check_bytes(&bytes, manifest).map_err(ComponentError::host_error)?;
        } else {
            copy_hashed(&mut content, listed, None).map_err(PackageError::host_error)?;
        }
        expect_padding(archive, listed.size).map_err(PackageError::host_error)?;
    }
    expect_end(archive).map_err(PackageError::host_error)
}

/// Whether the next block is the header of the file `path` of `size`
/// bytes.
fn expect_header(archive: &mut File, path: &str, size: u64) -> Result<(), PackageError> {
    let mut found = [0; BLOCK];
    archive
        .read_exact(&mut found)
        .map_err(|_| PackageError::Changed)?;
    if header(path, size) == Some(found) {
        Ok(())
    } else {
        Err(PackageError::Unlisted)
    }
}

/// Whether zeros fill up the block a file of `size` bytes ends in.
fn expect_padding(archive: &mut File, size: u64) -> Result<(), PackageError> {
    let mut found = [0; BLOCK];
    let found = &mut found[..padding(size)];
    archive
        .read_exact(found)
        .map_err(|_| PackageError::Changed)?;
    if found.iter().all(|byte| *byte == 0) {
        Ok(())
    } else {
        Err(PackageError::Changed)
    }
}

/// Whether the archive ends here, as it must.
fn expect_end(archive: &mut File) -> Result<(), PackageError> {
    let mut found = Vec::new();
    archive
        .take(END as u64 + 1)
        .read_to_end(&mut found)
        .map_err(|_| PackageError::Changed)?;
    if found == [0; END] {
        Ok(())
    } else {
        Err(PackageError::Unlisted)
    }
}

/// How many zeros follow a file of `size` bytes.
const fn padding(size: u64) -> usize {
    // Less than a block.
    #[allow(clippy::cast_possible_truncation)]
    let over = (size % BLOCK as u64) as usize;
    (BLOCK - over) % BLOCK
}

/// The number the octal digits of `field` write, all of them given.
fn octal(field: &[u8]) -> Option<u64> {
    field.iter().try_fold(0_u64, |number, digit| {
        matches!(digit, b'0'..=b'7').then(|| number * 8 + u64::from(digit - b'0'))
    })
}

/// The header of the file `path` of `size` bytes: a plain file of nobody,
/// dated 1970, that its owner writes and everyone reads. `None` when a
/// header cannot hold the path or the size.
fn header(path: &str, size: u64) -> Option<Block> {
    let (folder, name) = split(path)?;
    let mut block = [0; BLOCK];
    let mut put = |at: usize, bytes: &[u8]| block[at..at + bytes.len()].copy_from_slice(bytes);
    let size = format!("{size:011o}");
    if size.len() != SIZE_AT.len() {
        return None;
    }
    put(0, name.as_bytes());
    put(100, b"0000644\0");
    put(108, b"0000000\0");
    put(116, b"0000000\0");
    put(SIZE_AT.start, size.as_bytes());
    put(136, b"00000000000\0");
    // The checksum is of the header with spaces in its place.
    put(148, b"        ");
    put(156, b"0");
    put(257, b"ustar\x0000");
    put(329, b"0000000\0");
    put(337, b"0000000\0");
    put(345, folder.as_bytes());
    let sum: u32 = block.iter().map(|byte| u32::from(*byte)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    Some(block)
}

/// `path` as a header writes it: the folder, empty when the name holds the
/// whole path, and the name. The longest name that fits is taken.
fn split(path: &str) -> Option<(&str, &str)> {
    if path.len() <= MAX_NAME {
        return Some(("", path));
    }
    path.match_indices('/')
        .map(|(at, _)| (&path[..at], &path[at + 1..]))
        .find(|(_, name)| name.len() <= MAX_NAME)
        .filter(|(folder, _)| folder.len() <= MAX_PREFIX)
}

/// Write the signed package in `folder` as the new file `into`, for its
/// publisher. The folder is checked first as Open Record does, but for who
/// it trusts and which system it runs on: the signature is good, every file
/// is the one it was signed with, and there is no other. A file that could
/// not be written whole is removed.
pub fn write(folder: &Path, into: &Path) -> Result<(), PackageError> {
    let manifest = read_capped(&folder.join(MANIFEST_FILE_NAME), MAX_MANIFEST_BYTES)?
        .ok_or(PackageError::Unreadable)?;
    let signature = read_capped(&folder.join(SIGNATURE_FILE_NAME), SIGNATURE_FILE_BYTES)?
        .ok_or(PackageError::Unsigned)?;
    Signature::decode(&signature)
        .and_then(|signature| signature.verify(Signed::Manifest, &manifest))
        .map_err(|_| PackageError::Untrusted)?;
    let file = decode(&manifest).map_err(PackageError::Manifest)?;
    check_listing(folder, &file)?;
    let mut archive = File::options()
        .write(true)
        .create_new(true)
        .open(into)
        .map_err(|_| PackageError::Staging)?;
    let written = write_entries(&mut archive, folder, &manifest, &signature, &file);
    drop(archive);
    written.inspect_err(|_| {
        let _ = fs::remove_file(into);
    })
}

fn write_entries(
    archive: &mut File,
    folder: &Path,
    manifest: &[u8],
    signature: &[u8],
    file: &ManifestFile,
) -> Result<(), PackageError> {
    fn put(archive: &mut File, bytes: &[u8]) -> Result<(), PackageError> {
        archive.write_all(bytes).map_err(|_| PackageError::Staging)
    }
    let zeros = [0; END];
    for (name, bytes) in [
        (MANIFEST_FILE_NAME, manifest),
        (SIGNATURE_FILE_NAME, signature),
    ] {
        let size = bytes.len() as u64;
        put(archive, &header(name, size).ok_or(PackageError::LongPath)?)?;
        put(archive, bytes)?;
        put(archive, &zeros[..padding(size)])?;
    }
    for listed in file.files() {
        let block = header(listed.path.as_str(), listed.size).ok_or(PackageError::LongPath)?;
        put(archive, &block)?;
        let mut content =
            File::open(folder.join(listed.path.as_str())).map_err(|_| PackageError::Changed)?;
        hash_to(&mut content, listed, archive)?;
        put(archive, &zeros[..padding(listed.size)])?;
    }
    put(archive, &zeros)?;
    archive.sync_all().map_err(|_| PackageError::Staging)
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
