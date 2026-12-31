//! The manifest file of a plugin package, `openrecord-plugin.json`
//! (ADR-0064, format 1).
//!
//! ```json
//! {
//!   "format": "openrecord.plugin",
//!   "version": 1,
//!   "id": "org.example.chat-filter",
//!   "name": "Chat filter",
//!   "plugin_version": "1.2.0",
//!   "publisher": "Example",
//!   "license": "MIT",
//!   "kind": "component",
//!   "host_api": "0.1.0",
//!   "capabilities": ["read-chat", {"storage": {"quota_bytes": 1048576}}],
//!   "limits": {"memory_bytes": 67108864, "call_budget_ms": 50},
//!   "entry": {"any": "plugin.wasm"},
//!   "files": [
//!     {"path": "plugin.wasm", "size": 412345, "sha256": "<64 hex digits>"}
//!   ]
//! }
//! ```
//!
//! [`decode`] reads it strictly, stopping at the first rule broken, in
//! this order:
//!
//! - at most 64 KiB of UTF-8 JSON, no byte order mark, no key twice in
//!   one object, nothing after the value;
//! - the envelope of ADR-0063 (`format`, then `version`; a newer version
//!   is refused before anything else is read);
//! - the fields of format 1 one by one, each present and of its type, in
//!   the order of the example: `id` (a [`PluginId`]), `name`,
//!   `plugin_version`, `publisher`, `license`, `kind` (`component`,
//!   `media-process` or, since format 5, `script`), `host_api` (one version, read as
//!   [`VersionRange::compatible_with`]), `capabilities` (the names of
//!   [`Capability`] in kebab case, storage written as
//!   `{"storage": {"quota_bytes": n}}`; an unknown name is refused),
//!   `limits` (may be left out, as may either of its fields, for
//!   [`PluginLimits::DEFAULT`]), `entry` (a component has exactly
//!   `{"any": path}`, as a script, whose path ends in `.js` or `.lua`; a media plugin one path per target such as
//!   `windows-x86_64`, and no `any`), then `files` (at most 1,024, each
//!   with a [`PackagePath`], a size up to 256 MiB and a SHA-256 in 64
//!   lower-case hexadecimal digits; no two paths equal when case is
//!   ignored, and no file where another file needs a folder);
//! - no other field at the top level: unlike ADR-0063's settings files,
//!   a manifest is a signed promise from a third party, so a field this
//!   build does not understand is refused rather than ignored (inside
//!   `limits`, a capability or a file, an unknown field is refused as
//!   that object is read);
//! - [`PluginManifest::validate`];
//! - every entry path is listed in `files`.
//!
//! The 64 KiB cap holds about 660 file entries at the shortest, so a
//! valid manifest never reaches 1,024 files; the count is still checked
//! first, before any item is read.
//!
//! Whether the plugin runs on this host is a separate question
//! ([`crate::compatibility`]), as is whether the files listed are the
//! ones in the package (`TASK.md` 12.4).
//!
//! Errors name the field by its place in the format, such as
//! `files[3].sha256`, and never repeat what the manifest holds.

mod json;
pub(crate) mod path;
pub(crate) mod wire;

use std::collections::HashSet;
use std::fmt;

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::{
    Capability, ManifestError, PluginId, PluginIdError, PluginKind, PluginLimits, PluginManifest,
    PluginVersion, PluginVersionError, VersionRange,
};
use thiserror::Error;

use self::json::{Json, JsonError};
pub use self::path::{PackagePath, PathError, MAX_PATH_BYTES};

/// The manifest's file name in a package.
pub const MANIFEST_FILE_NAME: &str = "openrecord-plugin.json";

/// The envelope's `format`.
pub const MANIFEST_FORMAT: &str = "openrecord.plugin";

/// The newest manifest format version this build reads, format 1 included.
/// Format 2 adds the `stream-output` capability (ADR-0306), format 3
/// `audio-source` in a component (ADR-0342), format 4 `read-viewers`
/// (ADR-0450), format 5 the `script` kind (ADR-0454), format 6 the `effect`
/// kind and `gpu-filter` (ADR-0455), `audio-analysis` (ADR-0459) and
/// `input-events` (ADR-0461).
pub const MANIFEST_VERSION: u64 = 6;

/// Largest manifest, in bytes (ADR-0064).
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;

/// Most files a package may list (ADR-0064).
pub const MAX_FILES: usize = 1024;

/// Largest file a package may list, in bytes: the size of the largest
/// package (ADR-0064).
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// An operating system a media plugin may ship an executable for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Os {
    /// Windows.
    Windows,
    /// Linux.
    Linux,
    /// macOS.
    MacOs,
}

/// A processor a media plugin may ship an executable for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Arch {
    /// 64-bit x86.
    X86_64,
    /// 64-bit Arm.
    Aarch64,
}

/// An operating system and a processor, written `<os>-<arch>` in a
/// manifest, such as `windows-x86_64`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Target {
    /// The operating system.
    pub os: Os,
    /// The processor.
    pub arch: Arch,
}

impl Target {
    /// The target written `<os>-<arch>` in a manifest, such as
    /// `windows-x86_64`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        wire::target_from(text)
    }

    /// The target this build runs on, if a manifest can name it.
    #[must_use]
    pub const fn current() -> Option<Self> {
        let os = if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "linux") {
            Os::Linux
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            return None;
        };
        let arch = if cfg!(target_arch = "x86_64") {
            Arch::X86_64
        } else if cfg!(target_arch = "aarch64") {
            Arch::Aarch64
        } else {
            return None;
        };
        Some(Self { os, arch })
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-{}",
            wire::os_name(self.os),
            wire::arch_name(self.arch)
        )
    }
}

/// What the host starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A component or a script: one file for every target.
    Any(PackagePath),
    /// A media plugin: one executable per target, ordered by target, each
    /// target once.
    PerTarget(Vec<(Target, PackagePath)>),
}

impl Entry {
    /// The path to start on `target`, if the plugin has one.
    #[must_use]
    pub fn for_target(&self, target: Target) -> Option<&PackagePath> {
        match self {
            Self::Any(path) => Some(path),
            Self::PerTarget(paths) => paths
                .iter()
                .find(|(candidate, _)| *candidate == target)
                .map(|(_, path)| path),
        }
    }
}

/// The language of a script, by the end of its file's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptLanguage {
    /// An ES module: `.js`.
    JavaScript,
    /// Lua 5.4: `.lua`.
    Lua,
}

impl ScriptLanguage {
    /// The language of the file `path`, lower-case endings only.
    #[must_use]
    pub fn of(path: &str) -> Option<Self> {
        let (stem, extension) = path.rsplit_once('.')?;
        match extension {
            _ if stem.is_empty() || stem.ends_with('/') => None,
            "js" => Some(Self::JavaScript),
            "lua" => Some(Self::Lua),
            _ => None,
        }
    }
}

/// One file the package holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    /// Where it is in the package.
    pub path: PackagePath,
    /// Its size, in bytes.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: [u8; 32],
}

impl PackageFile {
    /// The entry listing `bytes` at `path`: their size and SHA-256.
    pub fn of(path: &str, bytes: &[u8]) -> Result<Self, PathError> {
        Ok(Self {
            path: PackagePath::parse(path)?,
            size: bytes.len() as u64,
            sha256: crate::signature::sha256(bytes),
        })
    }
}

/// A manifest file read and checked by [`decode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestFile {
    manifest: PluginManifest,
    entry: Entry,
    files: Vec<PackageFile>,
}

impl ManifestFile {
    /// The plugin's manifest, valid by [`PluginManifest::validate`].
    #[must_use]
    pub fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    /// What the host starts, listed in [`Self::files`].
    #[must_use]
    pub fn entry(&self) -> &Entry {
        &self.entry
    }

    /// Every file the package holds, in the manifest's order.
    #[must_use]
    pub fn files(&self) -> &[PackageFile] {
        &self.files
    }

    /// The manifest alone.
    #[must_use]
    pub fn into_manifest(self) -> PluginManifest {
        self.manifest
    }
}

/// A place in the manifest, such as `limits.memory_bytes` or
/// `files[3].sha256`. Its text comes from the format, never from the
/// manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Field {
    path: &'static str,
    index: Option<usize>,
}

impl Field {
    const fn top(path: &'static str) -> Self {
        Self { path, index: None }
    }

    const fn item(path: &'static str, index: usize) -> Self {
        Self {
            path,
            index: Some(index),
        }
    }

    /// The field's place, with `[]` where a list item's index goes, such
    /// as `files[].sha256`; empty for the manifest's top level.
    #[must_use]
    pub const fn path(&self) -> &'static str {
        self.path
    }

    /// The list item's index, if the field is in a list.
    #[must_use]
    pub const fn index(&self) -> Option<usize> {
        self.index
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.path, self.index) {
            ("", _) => f.write_str("the top level"),
            (path, Some(index)) => match path.split_once("[]") {
                Some((list, rest)) => write!(f, "{list}[{index}]{rest}"),
                None => write!(f, "{path}[{index}]"),
            },
            (path, None) => f.write_str(path),
        }
    }
}

/// The first rule a manifest file breaks. No variant carries text from
/// the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum ManifestFileError {
    /// Larger than 64 KiB.
    #[error("the manifest is larger than 64 KiB")]
    TooLarge,
    /// Not UTF-8 JSON, one value with nothing after it.
    #[error("the manifest is not valid JSON (line {line}, column {column})")]
    NotJson {
        /// Line of the problem, from 1.
        line: usize,
        /// Column of the problem, from 1.
        column: usize,
    },
    /// An object holds the same key twice.
    #[error("the manifest gives a key twice in one object (line {line}, column {column})")]
    DuplicateKey {
        /// Line of the second key, from 1.
        line: usize,
        /// Column just after the second key, from 1.
        column: usize,
    },
    /// The JSON value is not an object.
    #[error("the manifest is not a JSON object")]
    NotAnObject,
    /// `format` is missing or is not `openrecord.plugin`.
    #[error("the file is not an Open Record plugin manifest")]
    NotAManifest,
    /// `version` is 0.
    #[error("manifest format version {version} does not exist")]
    UnsupportedVersion {
        /// The version read.
        version: u64,
    },
    /// `version` is above [`MANIFEST_VERSION`]: written for a newer Open
    /// Record.
    #[error("the manifest is in format version {version}, newer than this build reads")]
    Newer {
        /// The version read.
        version: u64,
    },
    /// A required field is missing.
    #[error("`{0}` is missing")]
    Missing(Field),
    /// A field holds the wrong kind of value: a string, a whole number
    /// from 0, a list or an object where another is needed.
    #[error("`{0}` holds the wrong kind of value")]
    WrongType(Field),
    /// An object holds a field format 1 does not define.
    #[error("{0} holds a field this manifest format does not define")]
    UnknownField(Field),
    /// `id` is not a plugin identifier.
    #[error("`id` is not a valid plugin identifier: {0}")]
    BadId(PluginIdError),
    /// `plugin_version` or `host_api` is not a version.
    #[error("`{field}` is not a valid version: {error}")]
    BadVersion {
        /// Which of the two.
        field: Field,
        /// Why.
        error: PluginVersionError,
    },
    /// `kind` is not one this format has.
    #[error("`kind` is not a kind of plugin this build knows")]
    UnknownKind,
    /// A capability's name is not one this build knows.
    #[error("`{0}` is not a capability this build knows")]
    UnknownCapability(Field),
    /// The manifest breaks a rule of [`PluginManifest::validate`].
    #[error("the manifest is not valid: {0}")]
    Invalid(ManifestError),
    /// A component's entry is not exactly `any`, or a media plugin's
    /// entry has `any`.
    #[error("`entry` does not suit the kind of plugin: a component or a script has `any` alone, a media plugin one path per system")]
    EntryNotForKind,
    /// A script's entry is neither a `.js` nor a `.lua` file.
    #[error("`entry` of a script names neither a .js nor a .lua file")]
    NotAScript,
    /// `entry` is an empty object.
    #[error("`entry` names no file to start")]
    NoEntry,
    /// A media plugin's entry names a system this build does not know.
    #[error("`entry` names a system this build does not know")]
    UnknownTarget,
    /// A path breaks a rule of [`PackagePath`].
    #[error("`{field}` is not a valid package path: {error}")]
    BadPath {
        /// Where the path is.
        field: Field,
        /// Why.
        error: PathError,
    },
    /// An entry path is not listed in `files`.
    #[error("an `entry` path is not listed in `files`")]
    EntryNotListed,
    /// More than 1,024 files.
    #[error("`files` lists more than 1,024 files")]
    TooManyFiles,
    /// A path equals an earlier one when case is ignored.
    #[error("`{0}` repeats an earlier path")]
    DuplicateFile(Field),
    /// A file's path is a folder of another file's path.
    #[error("`{0}` is also used as a folder by another file")]
    PathConflict(Field),
    /// A file is larger than 256 MiB.
    #[error("`{0}` is larger than 256 MiB")]
    FileTooLarge(Field),
    /// A SHA-256 is not 64 lower-case hexadecimal digits.
    #[error("`{0}` is not 64 lower-case hexadecimal digits")]
    BadDigest(Field),
}

impl ManifestFileError {
    /// What the plugin host port reports: a format this build is too old
    /// to read, or a package that is not a valid plugin.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::Newer { .. } => PluginHostError::NewerFormat,
            _ => PluginHostError::Invalid,
        }
    }
}

/// Read and check a manifest file.
pub fn decode(bytes: &[u8]) -> Result<ManifestFile, ManifestFileError> {
    use ManifestFileError as E;

    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(E::TooLarge);
    }
    let value = json::parse(bytes).map_err(|error| match error {
        JsonError::Syntax { line, column } => E::NotJson { line, column },
        JsonError::DuplicateKey { line, column } => E::DuplicateKey { line, column },
    })?;
    let Json::Object(fields) = value else {
        return Err(E::NotAnObject);
    };
    let mut top = Object::new(fields, Field::top(""));

    match top.take("format") {
        Some(Json::String(format)) if format == MANIFEST_FORMAT => {}
        _ => return Err(E::NotAManifest),
    }
    let version = unsigned(&top.required(Field::top("version"))?, Field::top("version"))?;
    if version == 0 {
        return Err(E::UnsupportedVersion { version });
    }
    if version > MANIFEST_VERSION {
        return Err(E::Newer { version });
    }

    let id = string(top.required(Field::top("id"))?, Field::top("id"))?;
    let id = PluginId::parse(&id).map_err(E::BadId)?;
    let name = string(top.required(Field::top("name"))?, Field::top("name"))?;
    let plugin_version = version_field(&mut top, Field::top("plugin_version"))?;
    let publisher = string(
        top.required(Field::top("publisher"))?,
        Field::top("publisher"),
    )?;
    let license = string(top.required(Field::top("license"))?, Field::top("license"))?;
    let kind = kind(top.required(Field::top("kind"))?, version)?;
    let host_api = VersionRange::compatible_with(version_field(&mut top, Field::top("host_api"))?);
    let capabilities = capabilities(top.required(Field::top("capabilities"))?, kind, version)?;
    let limits = match top.take("limits") {
        Some(value) => limits(value)?,
        None => PluginLimits::DEFAULT,
    };
    let entry = entry(top.required(Field::top("entry"))?, kind)?;
    let files = files(top.required(Field::top("files"))?)?;
    top.finish()?;

    let manifest = PluginManifest {
        id,
        name,
        version: plugin_version,
        publisher,
        license,
        kind,
        host_api,
        capabilities,
        limits,
    };
    manifest.validate().map_err(E::Invalid)?;

    let entry_paths: Vec<&PackagePath> = match &entry {
        Entry::Any(path) => vec![path],
        Entry::PerTarget(paths) => paths.iter().map(|(_, path)| path).collect(),
    };
    if !entry_paths
        .iter()
        .all(|path| files.iter().any(|file| file.path == **path))
    {
        return Err(E::EntryNotListed);
    }

    Ok(ManifestFile {
        manifest,
        entry,
        files,
    })
}

/// The fields of one JSON object, taken out one by one.
struct Object {
    fields: Vec<(String, Json)>,
    at: Field,
}

impl Object {
    fn new(fields: Vec<(String, Json)>, at: Field) -> Self {
        Self { fields, at }
    }

    /// `value` as an object, or [`ManifestFileError::WrongType`] at `at`.
    fn of(value: Json, at: Field) -> Result<Self, ManifestFileError> {
        match value {
            Json::Object(fields) => Ok(Self::new(fields, at)),
            _ => Err(ManifestFileError::WrongType(at)),
        }
    }

    fn take(&mut self, key: &str) -> Option<Json> {
        let at = self.fields.iter().position(|(name, _)| name == key)?;
        Some(self.fields.remove(at).1)
    }

    /// The field at `field`, whose key is the last part of its path.
    fn required(&mut self, field: Field) -> Result<Json, ManifestFileError> {
        let key = field.path.rsplit('.').next().unwrap_or(field.path);
        self.take(key).ok_or(ManifestFileError::Missing(field))
    }

    /// Refuse any field not taken.
    fn finish(self) -> Result<(), ManifestFileError> {
        if self.fields.is_empty() {
            Ok(())
        } else {
            Err(ManifestFileError::UnknownField(self.at))
        }
    }
}

fn string(value: Json, field: Field) -> Result<String, ManifestFileError> {
    match value {
        Json::String(text) => Ok(text),
        _ => Err(ManifestFileError::WrongType(field)),
    }
}

fn unsigned(value: &Json, field: Field) -> Result<u64, ManifestFileError> {
    match *value {
        Json::Unsigned(number) => Ok(number),
        _ => Err(ManifestFileError::WrongType(field)),
    }
}

fn version_field(top: &mut Object, field: Field) -> Result<PluginVersion, ManifestFileError> {
    let text = string(top.required(field)?, field)?;
    PluginVersion::parse(&text).map_err(|error| ManifestFileError::BadVersion { field, error })
}

fn kind(value: Json, format: u64) -> Result<PluginKind, ManifestFileError> {
    let name = string(value, Field::top("kind"))?;
    wire::KINDS
        .into_iter()
        .find(|&kind| wire::kind_name(kind) == name && wire::kind_format(kind) <= format)
        .ok_or(ManifestFileError::UnknownKind)
}

fn capabilities(
    value: Json,
    kind: PluginKind,
    format: u64,
) -> Result<Vec<Capability>, ManifestFileError> {
    let Json::Array(items) = value else {
        return Err(ManifestFileError::WrongType(Field::top("capabilities")));
    };
    items
        .into_iter()
        .enumerate()
        .map(|(index, item)| capability(item, index, kind, format))
        .collect()
}

fn capability(
    value: Json,
    index: usize,
    kind: PluginKind,
    format: u64,
) -> Result<Capability, ManifestFileError> {
    let at = Field::item("capabilities[]", index);
    match value {
        Json::String(name) => wire::NAMED_CAPABILITIES
            .into_iter()
            .find(|&capability| wire::capability_name(capability) == Some(name.as_str()))
            .filter(|&capability| wire::capability_format(kind, capability) <= format)
            .ok_or(ManifestFileError::UnknownCapability(at)),
        Json::Object(fields) => {
            let mut object = Object::new(fields, at);
            let storage = object
                .take(wire::STORAGE)
                .ok_or(ManifestFileError::UnknownCapability(at))?;
            object.finish()?;
            let storage_at = Field::item("capabilities[].storage", index);
            let mut storage = Object::of(storage, storage_at)?;
            let quota_at = Field::item("capabilities[].storage.quota_bytes", index);
            let quota_bytes = unsigned(&storage.required(quota_at)?, quota_at)?;
            storage.finish()?;
            Ok(Capability::Storage { quota_bytes })
        }
        _ => Err(ManifestFileError::WrongType(at)),
    }
}

fn limits(value: Json) -> Result<PluginLimits, ManifestFileError> {
    let mut object = Object::of(value, Field::top("limits"))?;
    let mut limits = PluginLimits::DEFAULT;
    if let Some(memory) = object.take("memory_bytes") {
        limits.memory_bytes = unsigned(&memory, Field::top("limits.memory_bytes"))?;
    }
    if let Some(budget) = object.take("call_budget_ms") {
        let budget = unsigned(&budget, Field::top("limits.call_budget_ms"))?;
        limits.call_budget_ms = u32::try_from(budget)
            .map_err(|_| ManifestFileError::Invalid(ManifestError::CallBudgetOutOfRange))?;
    }
    object.finish()?;
    Ok(limits)
}

fn entry(value: Json, kind: PluginKind) -> Result<Entry, ManifestFileError> {
    let at = Field::top("entry");
    let mut object = Object::of(value, at)?;
    if object.fields.is_empty() {
        return Err(ManifestFileError::NoEntry);
    }
    let path = |value: Json| {
        PackagePath::parse(&string(value, at)?)
            .map_err(|error| ManifestFileError::BadPath { field: at, error })
    };
    match kind {
        PluginKind::Component | PluginKind::Script | PluginKind::Effect => {
            let any = object
                .take(wire::ANY_TARGET)
                .ok_or(ManifestFileError::EntryNotForKind)?;
            if !object.fields.is_empty() {
                return Err(ManifestFileError::EntryNotForKind);
            }
            let path = path(any)?;
            if kind == PluginKind::Script && ScriptLanguage::of(path.as_str()).is_none() {
                return Err(ManifestFileError::NotAScript);
            }
            Ok(Entry::Any(path))
        }
        PluginKind::MediaProcess => {
            let mut paths = Vec::with_capacity(object.fields.len());
            for (key, value) in object.fields {
                if key == wire::ANY_TARGET {
                    return Err(ManifestFileError::EntryNotForKind);
                }
                let target = wire::target_from(&key).ok_or(ManifestFileError::UnknownTarget)?;
                paths.push((target, path(value)?));
            }
            // Keys are unique, and so are the targets they name.
            paths.sort_by_key(|(target, _)| *target);
            Ok(Entry::PerTarget(paths))
        }
    }
}

fn files(value: Json) -> Result<Vec<PackageFile>, ManifestFileError> {
    let Json::Array(items) = value else {
        return Err(ManifestFileError::WrongType(Field::top("files")));
    };
    if items.len() > MAX_FILES {
        return Err(ManifestFileError::TooManyFiles);
    }
    let mut files = Vec::with_capacity(items.len());
    let mut folded = HashSet::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        let file = package_file(item, index)?;
        if !folded.insert(file.path.folded()) {
            return Err(ManifestFileError::DuplicateFile(Field::item(
                "files[].path",
                index,
            )));
        }
        files.push(file);
    }
    // A file named like a folder of another could not be unpacked beside
    // it.
    for (index, file) in files.iter().enumerate() {
        let path = file.path.folded();
        let is_folder_of_another = path
            .match_indices('/')
            .any(|(at, _)| folded.contains(&path[..at]));
        if is_folder_of_another {
            return Err(ManifestFileError::PathConflict(Field::item(
                "files[].path",
                index,
            )));
        }
    }
    Ok(files)
}

fn package_file(value: Json, index: usize) -> Result<PackageFile, ManifestFileError> {
    let mut object = Object::of(value, Field::item("files[]", index))?;
    let path_at = Field::item("files[].path", index);
    let path =
        PackagePath::parse(&string(object.required(path_at)?, path_at)?).map_err(|error| {
            ManifestFileError::BadPath {
                field: path_at,
                error,
            }
        })?;
    let size_at = Field::item("files[].size", index);
    let size = unsigned(&object.required(size_at)?, size_at)?;
    if size > MAX_FILE_BYTES {
        return Err(ManifestFileError::FileTooLarge(size_at));
    }
    let sha_at = Field::item("files[].sha256", index);
    let sha256 = digest(&string(object.required(sha_at)?, sha_at)?)
        .ok_or(ManifestFileError::BadDigest(sha_at))?;
    object.finish()?;
    Ok(PackageFile { path, size, sha256 })
}

/// 64 lower-case hexadecimal digits as 32 bytes.
pub(crate) fn digest(text: &str) -> Option<[u8; 32]> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (slot, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *slot = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(out)
}

/// Write the manifest file of `manifest`, starting `entry`, with `files`:
/// what a publisher's packaging tool does. `limits` is written only when
/// it is not the default. The result reads back with [`decode`] when the
/// manifest is valid and the entry paths are listed.
#[must_use]
pub fn encode(manifest: &PluginManifest, entry: &Entry, files: &[PackageFile]) -> Vec<u8> {
    use serde_json::{json, Map, Value};

    let capabilities: Vec<Value> = manifest
        .capabilities
        .iter()
        .map(|&capability| match capability {
            Capability::Storage { quota_bytes } => {
                json!({ "storage": { "quota_bytes": quota_bytes } })
            }
            other => json!(wire::capability_key(other)),
        })
        .collect();
    let entry: Map<String, Value> = match entry {
        Entry::Any(path) => [(wire::ANY_TARGET.to_owned(), json!(path.as_str()))]
            .into_iter()
            .collect(),
        Entry::PerTarget(paths) => paths
            .iter()
            .map(|(target, path)| (target.to_string(), json!(path.as_str())))
            .collect(),
    };
    let files: Vec<Value> = files
        .iter()
        .map(|file| {
            json!({
                "path": file.path.as_str(),
                "size": file.size,
                "sha256": crate::signature::hex(&file.sha256),
            })
        })
        .collect();
    // The oldest format that can say it, so older builds read it too.
    let format = manifest
        .capabilities
        .iter()
        .map(|&capability| wire::capability_format(manifest.kind, capability))
        .max()
        .unwrap_or(1)
        .max(wire::kind_format(manifest.kind));
    let mut out = json!({
        "format": MANIFEST_FORMAT,
        "version": format,
        "id": manifest.id.as_str(),
        "name": manifest.name,
        "plugin_version": manifest.version.to_string(),
        "publisher": manifest.publisher,
        "license": manifest.license,
        "kind": wire::kind_name(manifest.kind),
        "host_api": manifest.host_api.min().to_string(),
        "capabilities": capabilities,
        "entry": entry,
        "files": files,
    });
    if manifest.limits != PluginLimits::DEFAULT {
        out["limits"] = json!({
            "memory_bytes": manifest.limits.memory_bytes,
            "call_budget_ms": manifest.limits.call_budget_ms,
        });
    }
    // Strings, numbers, lists and objects only: serialising cannot fail.
    serde_json::to_vec_pretty(&out).unwrap_or_default()
}

#[cfg(test)]
mod tests;
