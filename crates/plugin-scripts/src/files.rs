//! The files of the script's own package: the only ones it reads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use openrecord_domain::plugin::PluginManifest;
use openrecord_plugins::manifest::{decode, MANIFEST_FILE_NAME, MAX_MANIFEST_BYTES};

/// The files the manifest lists, checked by Open Record just before it
/// started the script.
#[derive(Debug)]
pub(crate) struct Files {
    folder: PathBuf,
    sizes: BTreeMap<String, u64>,
    /// The largest one read: as much memory as the script may use.
    most: u64,
}

impl Files {
    /// The manifest and the files of the package in `folder`.
    pub(crate) fn open(folder: &Path) -> Result<(PluginManifest, Self), String> {
        let manifest = folder.join(MANIFEST_FILE_NAME);
        let size = manifest.metadata().map(|found| found.len());
        if !size.is_ok_and(|size| size <= MAX_MANIFEST_BYTES as u64) {
            return Err("the package has no manifest".to_owned());
        }
        let bytes = std::fs::read(manifest).map_err(|_| "the manifest could not be read")?;
        let file = decode(&bytes).map_err(|error| error.to_string())?;
        let listed = file.files().iter();
        let sizes = listed
            .map(|file| (file.path.as_str().to_owned(), file.size))
            .collect();
        let manifest = file.into_manifest();
        let files = Self {
            folder: folder.to_path_buf(),
            sizes,
            most: manifest.limits.memory_bytes,
        };
        Ok((manifest, files))
    }

    /// One file alone.
    #[cfg(test)]
    pub(crate) fn of_one(folder: &Path, name: &str, size: usize) -> Self {
        Self {
            folder: folder.to_path_buf(),
            sizes: [(name.to_owned(), size as u64)].into(),
            most: u64::MAX,
        }
    }

    pub(crate) fn has(&self, path: &str) -> bool {
        self.sizes.contains_key(path)
    }

    /// The paths of the files.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.sizes.keys().map(String::as_str)
    }

    /// The bytes of `path`, a file of the package.
    pub(crate) fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let known = path.strip_prefix("./").unwrap_or(path);
        // Only what the manifest lists, letter for letter: no other name
        // reaches the disk.
        let Some((path, size)) = self.sizes.get_key_value(known) else {
            return Err(format!("`{path}` is not a file of this plugin's package"));
        };
        if *size > self.most {
            return Err(format!("`{path}` is larger than the memory of the plugin"));
        }
        std::fs::read(self.folder.join(path)).map_err(|_| format!("`{path}` could not be read"))
    }

    pub(crate) fn text(&self, path: &str) -> Result<String, String> {
        String::from_utf8(self.read(path)?).map_err(|_| format!("`{path}` is not UTF-8 text"))
    }
}

/// `name`, as the file `base` names it: `./a.js` and `../a.js` from its
/// folder. `None` when it leaves the package or is no such path.
pub(crate) fn beside(base: &str, name: &str) -> Option<String> {
    if !name.starts_with("./") && !name.starts_with("../") {
        return None;
    }
    let mut path: Vec<&str> = base.split('/').collect();
    path.pop();
    for part in name.split('/') {
        match part {
            "." => {}
            ".." => {
                path.pop()?;
            }
            part => path.push(part),
        }
    }
    Some(path.join("/"))
}
