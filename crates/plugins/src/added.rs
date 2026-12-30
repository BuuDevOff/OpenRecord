//! The plugins the user put in the Marketplace's list themself (ADR-0448):
//! `added.json`, beside `plugins.json`, written by `or plugin add` and
//! `or plugin delete` and read by the Marketplace.
//!
//! ```json
//! {
//!   "format": "openrecord.added-plugins",
//!   "version": 1,
//!   "plugins": [
//!     {
//!       "id": "org.example.notes", "name": "Notes", "publisher": "Example",
//!       "version": "1.0.0", "asks": ["notify", "storage:65536"],
//!       "page": "https://github.com/example/notes",
//!       "file": {"url": "https://github.com/…/notes.orplugin", "size": 4096, "sha256": "<64 hex digits>"}
//!     },
//!     {
//!       "id": "org.example.mine", "name": "Mine", "publisher": "Me",
//!       "version": "0.1.0", "asks": [], "path": "C:\\plugins\\mine"
//!     }
//!   ]
//! }
//! ```
//!
//! Being in the list gives a plugin nothing: it is checked, shown with its
//! permissions, and installed only when the user allows it, like any other.
//! What a page gave is pinned to its bytes. A path is read again each time:
//! it is the user's own folder, and may change.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openrecord_application::ports::plugin_registry::{
    AddedPlugin, AddedPluginsPort, PluginRegistryError,
};
use openrecord_domain::plugin::{PluginId, PluginManifest, PluginVersion};
use serde::{Deserialize, Serialize};

use crate::durable;
use crate::host::{asked, port_error, PackageHost};
use crate::manifest::wire::capability_text;
use crate::registry::{RegistrySource, ReleaseFile, WireFile};

/// The list's file name in the folder of the plugins.
pub const ADDED_FILE_NAME: &str = "added.json";

const ADDED_FORMAT: &str = "openrecord.added-plugins";
const ADDED_VERSION: u64 = 1;
/// Largest list, in bytes, and most plugins in it.
const MAX_ADDED_BYTES: u64 = 1024 * 1024;
const MAX_ADDED: usize = 256;

/// Where an added plugin comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A package in one file, found through a page.
    Web {
        /// The link the user gave.
        page: String,
        /// The file it led to.
        file: ReleaseFile,
    },
    /// A folder or a file of this computer.
    Path(PathBuf),
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Web { page, .. } => f.write_str(page),
            Self::Path(path) => write!(f, "{}", path.display()),
        }
    }
}

/// One plugin of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// Its identifier; the list holds each once.
    pub id: PluginId,
    /// Its name.
    pub name: String,
    /// Its publisher.
    pub publisher: String,
    /// Its version when it was added.
    pub version: PluginVersion,
    /// The permissions it asks for, in the manifest's words.
    pub asks: Vec<String>,
    /// Where it comes from.
    pub origin: Origin,
}

impl Added {
    /// The plugin of `manifest`, from `origin`.
    #[must_use]
    pub fn new(manifest: &PluginManifest, origin: Origin) -> Self {
        Self {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            publisher: manifest.publisher.clone(),
            version: manifest.version,
            asks: manifest
                .capabilities
                .iter()
                .map(|&capability| capability_text(capability))
                .collect(),
            origin,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Wire {
    format: String,
    version: u64,
    plugins: Vec<WireAdded>,
}

#[derive(Serialize, Deserialize)]
struct WireAdded {
    id: String,
    name: String,
    publisher: String,
    version: String,
    #[serde(default)]
    asks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<WireFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<PathBuf>,
}

impl WireAdded {
    fn read(self) -> Option<Added> {
        let origin = match (self.page, self.file, self.path) {
            (Some(page), Some(file), None) => Origin::Web {
                page,
                file: file.read()?,
            },
            (None, None, Some(path)) => Origin::Path(path),
            _ => return None,
        };
        Some(Added {
            id: PluginId::parse(&self.id).ok()?,
            name: self.name,
            publisher: self.publisher,
            version: PluginVersion::parse(&self.version).ok()?,
            asks: self.asks,
            origin,
        })
    }

    fn of(added: &Added) -> Self {
        let (page, file, path) = match &added.origin {
            Origin::Web { page, file } => (Some(page.clone()), Some(WireFile::of(file)), None),
            Origin::Path(path) => (None, None, Some(path.clone())),
        };
        Self {
            id: added.id.as_str().to_owned(),
            name: added.name.clone(),
            publisher: added.publisher.clone(),
            version: added.version.to_string(),
            asks: added.asks.clone(),
            page,
            file,
            path,
        }
    }
}

/// The list in `plugins`, the folder of the plugins; empty when there is
/// none.
///
/// # Errors
///
/// When the file cannot be read or is not a list this build knows: it must
/// not be written over.
pub fn load(plugins: &Path) -> io::Result<Vec<Added>> {
    let path = plugins.join(ADDED_FILE_NAME);
    let broken = || {
        io::Error::new(
            ErrorKind::InvalidData,
            "the list of added plugins is damaged",
        )
    };
    match std::fs::metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
        Ok(file) if file.len() > MAX_ADDED_BYTES => return Err(broken()),
        Ok(_) => {}
    }
    let wire: Wire = serde_json::from_slice(&std::fs::read(path)?).map_err(|_| broken())?;
    if wire.format != ADDED_FORMAT || wire.version != ADDED_VERSION {
        return Err(broken());
    }
    wire.plugins
        .into_iter()
        .map(WireAdded::read)
        .collect::<Option<_>>()
        .ok_or_else(broken)
}

/// Write `list` as the list in `plugins`, in place of the one there.
///
/// # Errors
///
/// When it holds too many plugins or cannot be written; the one there stays.
pub fn save(plugins: &Path, list: &[Added]) -> io::Result<()> {
    let wire = Wire {
        format: ADDED_FORMAT.to_owned(),
        version: ADDED_VERSION,
        plugins: list.iter().map(WireAdded::of).collect(),
    };
    let bytes = serde_json::to_vec_pretty(&wire)?;
    if list.len() > MAX_ADDED || bytes.len() as u64 > MAX_ADDED_BYTES {
        return Err(io::Error::other("the list holds too many plugins"));
    }
    let path = plugins.join(ADDED_FILE_NAME);
    durable::replace(&path, &path.with_extension("json.new"), &bytes)
}

/// [`AddedPluginsPort`] over the list of a host's folder, what comes from
/// the web read from `S`.
#[derive(Debug)]
pub struct HostAdded<S> {
    host: Arc<PackageHost>,
    source: S,
}

impl<S> HostAdded<S> {
    /// The list of `host`'s folder. Reads nothing.
    #[must_use]
    pub const fn new(host: Arc<PackageHost>, source: S) -> Self {
        Self { host, source }
    }

    fn list(&self) -> Vec<Added> {
        load(self.host.folder()).unwrap_or_else(|error| {
            tracing::warn!(kind = ?error.kind(), "the list of added plugins was not read");
            Vec::new()
        })
    }
}

impl<S: RegistrySource + Send + Sync> AddedPluginsPort for HostAdded<S> {
    fn added(&self) -> Vec<AddedPlugin> {
        self.list()
            .into_iter()
            .map(|added| AddedPlugin {
                origin: added.origin.to_string(),
                asks: added.asks.iter().map(|ask| asked(ask)).collect(),
                id: added.id,
                name: added.name,
                publisher: added.publisher,
                version: added.version,
            })
            .collect()
    }

    fn package(&self, id: &PluginId) -> Result<PathBuf, PluginRegistryError> {
        let added = self
            .list()
            .into_iter()
            .find(|added| added.id == *id)
            .ok_or(PluginRegistryError::NotOffered)?;
        match added.origin {
            Origin::Path(path) => Ok(path),
            Origin::Web { file, .. } => self
                .host
                .download_file(&self.source, &file)
                .map_err(port_error),
        }
    }
}
