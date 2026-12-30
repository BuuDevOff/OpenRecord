//! A registry read file by file (ADR-0320), such as over HTTPS: the
//! folder [`FolderRegistry`](super::FolderRegistry) describes, at the
//! address the trust store names.
//!
//! The index and its signature are two files. A package is its manifest
//! and signature, then every file the manifest lists, and nothing else:
//! the manifest says each one's size, so a server cannot send more than
//! the package holds. Nothing read here is trusted. The host verifies the
//! index before it keeps it, and the package, signature and hashes
//! included, before it installs it.

use std::fs;
use std::path::Path;

use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::{
    RegistryError, RegistrySource, ReleaseFile, INDEX_FILE_NAME, INDEX_SIGNATURE_FILE_NAME,
    MAX_INDEX_BYTES,
};
use crate::manifest::{decode, MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES};
use crate::package::{MAX_PACKAGE_BYTES, SIGNATURE_FILE_NAME};
use crate::signature::SIGNATURE_FILE_BYTES;

/// Reads a registry's files.
pub trait RegistryFiles {
    /// The file at `path` under the registry's address: names separated
    /// by `/`, percent-encoded. An answer longer than `most` bytes is
    /// [`RegistryError::Malformed`]; no answer, or a refusal, is
    /// [`RegistryError::Offline`].
    fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, RegistryError>;

    /// Write the file at the address `url`, of at most `most` bytes, as the
    /// new file `into`. By default none is reached.
    fn save(&self, url: &str, most: u64, into: &Path) -> Result<(), RegistryError> {
        let _ = (url, most, into);
        Err(RegistryError::Offline)
    }
}

/// The registry whose files `F` reads.
#[derive(Debug, Clone)]
pub struct WebRegistry<F> {
    files: F,
}

impl<F: RegistryFiles> WebRegistry<F> {
    /// The registry read through `files`.
    #[must_use]
    pub const fn new(files: F) -> Self {
        Self { files }
    }
}

impl<F: RegistryFiles> RegistrySource for WebRegistry<F> {
    fn index(&self) -> Result<(Vec<u8>, Vec<u8>), RegistryError> {
        let signature = self
            .files
            .read(INDEX_SIGNATURE_FILE_NAME, SIGNATURE_FILE_BYTES as u64)?;
        let index = self.files.read(INDEX_FILE_NAME, MAX_INDEX_BYTES as u64)?;
        Ok((index, signature))
    }

    fn file(&self, file: &ReleaseFile, into: &Path) -> Result<(), RegistryError> {
        self.files.save(&file.url, file.size, into)
    }

    fn package(
        &self,
        id: &PluginId,
        version: PluginVersion,
        into: &Path,
    ) -> Result<(), RegistryError> {
        let folder = format!("packages/{}/{version}", encoded(id.as_str()));
        let read = |name: &str, most: u64| {
            self.files
                .read(&format!("{folder}/{}", encoded(name)), most)
        };
        let manifest = read(MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES as u64)?;
        let signature = read(SIGNATURE_FILE_NAME, SIGNATURE_FILE_BYTES as u64)?;
        let listed = decode(&manifest).map_err(|_| RegistryError::Malformed)?;
        let total = listed
            .files()
            .iter()
            .fold(0_u64, |sum, file| sum.saturating_add(file.size));
        if total > MAX_PACKAGE_BYTES {
            return Err(RegistryError::Malformed);
        }
        let write = |name: &str, bytes: &[u8]| {
            let path = into.join(name);
            path.parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, bytes))
                .map_err(|_| RegistryError::Storage)
        };
        write(MANIFEST_FILE_NAME, &manifest)?;
        write(SIGNATURE_FILE_NAME, &signature)?;
        for file in listed.files() {
            let bytes = read(file.path.as_str(), file.size)?;
            write(file.path.as_str(), &bytes)?;
        }
        Ok(())
    }
}

/// `path` as a URL's path: every byte but letters, digits, `-`, `.`, `_`,
/// `~` and the separators is percent-encoded, so that no name can end the
/// path or start a query.
fn encoded(path: &str) -> String {
    use std::fmt::Write as _;
    path.bytes()
        .fold(String::with_capacity(path.len()), |mut text, byte| {
            if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
                text.push(char::from(byte));
            } else {
                // Writing to a string cannot fail.
                let _ = write!(text, "%{byte:02X}");
            }
            text
        })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    /// Files kept in memory, and what was asked for.
    #[derive(Default)]
    struct Served {
        files: HashMap<String, Vec<u8>>,
        asked: RefCell<Vec<(String, u64)>>,
    }

    impl RegistryFiles for &Served {
        fn read(&self, path: &str, most: u64) -> Result<Vec<u8>, RegistryError> {
            self.asked.borrow_mut().push((path.to_owned(), most));
            let bytes = self.files.get(path).ok_or(RegistryError::Offline)?;
            if bytes.len() as u64 > most {
                return Err(RegistryError::Malformed);
            }
            Ok(bytes.clone())
        }
    }

    #[test]
    fn names_are_encoded_and_cannot_leave_their_folder_or_start_a_query() {
        assert_eq!(encoded("a/b-c_d.e~f"), "a/b-c_d.e~f");
        assert_eq!(encoded("a b?c#d%2e"), "a%20b%3Fc%23d%252e");
        assert_eq!(encoded("é"), "%C3%A9");
    }

    #[test]
    fn the_index_and_its_signature_are_two_files_read_within_their_sizes() {
        let mut served = Served::default();
        assert_eq!(
            WebRegistry::new(&served).index(),
            Err(RegistryError::Offline)
        );
        served.files.insert("index.json".into(), vec![1, 2]);
        served.files.insert("index.sig".into(), vec![3; 96]);
        served.asked.borrow_mut().clear();
        assert_eq!(
            WebRegistry::new(&served).index(),
            Ok((vec![1, 2], vec![3; 96]))
        );
        assert_eq!(
            *served.asked.borrow(),
            [
                ("index.sig".to_owned(), SIGNATURE_FILE_BYTES as u64),
                ("index.json".to_owned(), MAX_INDEX_BYTES as u64),
            ]
        );
    }

    #[test]
    fn a_package_that_is_not_there_or_not_a_manifest_writes_nothing() {
        let id = PluginId::parse("org.example.notes").unwrap();
        let version = PluginVersion::new(1, 0, 0);
        let into = Path::new(env!("CARGO_MANIFEST_DIR")).join("never-created");
        let mut served = Served::default();
        assert_eq!(
            WebRegistry::new(&served).package(&id, version, &into),
            Err(RegistryError::Offline)
        );
        let folder = "packages/org.example.notes/1.0.0";
        served
            .files
            .insert(format!("{folder}/{MANIFEST_FILE_NAME}"), b"{}".to_vec());
        served
            .files
            .insert(format!("{folder}/{SIGNATURE_FILE_NAME}"), vec![0; 96]);
        assert_eq!(
            WebRegistry::new(&served).package(&id, version, &into),
            Err(RegistryError::Malformed)
        );
        assert!(!into.exists());
    }
}
