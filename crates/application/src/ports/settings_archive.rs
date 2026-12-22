//! Settings backup: one archive file for export and import, and reset to
//! the defaults (ADR-0063, ADR-0159, `TASK.md` 3.4).
//!
//! - **Export** writes every settings file Open Record keeps into one
//!   versioned archive file the user names. Secrets are never in it:
//!   stream keys, sign-in tokens and SRT passphrases stay in the system
//!   credential store ([`NOT_INCLUDED`]).
//! - **Import** is checked first, as a dry run that writes nothing
//!   ([`SettingsArchive::check_import`]): the archive's version, then every
//!   file in it through its own reader. Only then can it be scheduled.
//! - **Import and reset apply at the next start**, before any repository
//!   opens: the running repositories hold their files and would overwrite
//!   a change made under them. Each file replaced or reset is first kept
//!   beside it as a copy, then the new file is written atomically.
//!
//! Every call touches the disk: call the port from a background thread.
//! No error message holds a path or anything read from a file.

use std::path::{Path, PathBuf};

use thiserror::Error;

/// One kind of settings file an archive holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SettingsFile {
    /// `preferences.json`: the appearance, the recordings folder, the
    /// canvases and the other preferences.
    Preferences,
    /// `workspace.json`: the layout of the Production tab.
    Workspace,
    /// `scenes.json`: the scene collection.
    Scenes,
    /// The `scene-collections` folder: several collections, one file each.
    SceneCollections,
    /// `audio-routing.json`: the audio routing and its presets.
    AudioRouting,
    /// `destinations.json`: the channels Open Record streams to, without
    /// their keys.
    Destinations,
}

impl SettingsFile {
    /// Every kind, in the order the pages list them.
    pub const ALL: [Self; 6] = [
        Self::Preferences,
        Self::Workspace,
        Self::Scenes,
        Self::SceneCollections,
        Self::AudioRouting,
        Self::Destinations,
    ];

    /// User-facing name, at the start of a line.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Preferences => "Preferences",
            Self::Workspace => "Production layout",
            Self::Scenes => "Scenes",
            Self::SceneCollections => "Scene collections",
            Self::AudioRouting => "Audio routing",
            Self::Destinations => "Destinations",
        }
    }

    /// User-facing name, inside a sentence.
    #[must_use]
    pub fn noun(self) -> &'static str {
        match self {
            Self::Preferences => "preferences",
            Self::Workspace => "production layout",
            Self::Scenes => "scenes",
            Self::SceneCollections => "scene collections",
            Self::AudioRouting => "audio routing",
            Self::Destinations => "destinations",
        }
    }

    /// Stable identifier, written in a pending request. Never shown.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Preferences => "preferences",
            Self::Workspace => "workspace",
            Self::Scenes => "scenes",
            Self::SceneCollections => "scene-collections",
            Self::AudioRouting => "audio-routing",
            Self::Destinations => "destinations",
        }
    }

    /// The kind whose [`SettingsFile::slug`] is `slug`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|file| file.slug() == slug)
    }
}

/// The secrets an archive never holds, as the pages list them.
pub const NOT_INCLUDED: [&str; 3] = ["Stream keys", "Sign-in tokens", "SRT passphrases"];

/// What an export wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReport {
    /// The kinds of settings in the archive, in [`SettingsFile::ALL`]
    /// order.
    pub files: Vec<SettingsFile>,
    /// Kinds saved on this computer that were left out because this build
    /// could not read them (damaged, or saved by a newer Open Record).
    pub left_out: Vec<SettingsFile>,
    /// Destinations in the archive, each without its secrets.
    pub destinations: usize,
}

/// One kind of settings an import would write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImportedFile {
    /// The kind.
    pub file: SettingsFile,
    /// Whether settings of this kind are saved on this computer now: they
    /// are kept beside the new ones as a copy.
    pub replaces: bool,
}

/// What an import would do, found by a dry run that wrote nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportPreview {
    /// The archive's format version.
    pub version: u64,
    /// The kinds of settings the archive holds, in [`SettingsFile::ALL`]
    /// order.
    pub files: Vec<ImportedFile>,
    /// Kinds the archive does not hold: they stay as they are.
    pub kept: Vec<SettingsFile>,
    /// Destinations in the archive. They come without their secrets: on
    /// the computer they were exported from, the keys of those that have
    /// not changed since are found again; elsewhere each needs its key.
    pub destinations: usize,
    /// Destinations saved on this computer now that the archive changes or
    /// does not hold: the import deletes their secrets, which would
    /// otherwise go to another destination's server.
    pub keys_deleted: usize,
}

/// A change applied at the next start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingSettings {
    /// Import the archive at this path. It is checked again and copied
    /// into the settings folder, so the next start does not need it.
    Import {
        /// The archive the user picked.
        from: PathBuf,
    },
    /// Reset these kinds of settings to their defaults. Resetting the
    /// destinations deletes their secrets from the credential store.
    Reset(Vec<SettingsFile>),
}

/// The change waiting for the next start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scheduled {
    /// An import of these kinds of settings.
    Import(Vec<SettingsFile>),
    /// A reset of these kinds of settings.
    Reset(Vec<SettingsFile>),
}

/// Largest archive read, in MiB.
pub const MAX_ARCHIVE_MIB: u64 = 64;

/// Why the settings could not be exported, checked or scheduled.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SettingsArchiveError {
    /// This build has no settings folder, or keeps settings in memory.
    #[error("Settings backup is not available in this build.")]
    Unavailable,
    /// The archive could not be read from the disk.
    #[error("The file could not be read.")]
    Unreadable,
    /// The file is not an Open Record settings archive.
    #[error("This file is not an Open Record settings archive.")]
    NotArchive,
    /// The archive is larger than any this build writes.
    #[error("This file is larger than {MAX_ARCHIVE_MIB} MiB, so it is not a settings archive this build can read.")]
    TooLarge,
    /// The archive was made by a newer Open Record.
    #[error("This archive was made by a newer Open Record (format {found}; this build reads format {supported}). Update Open Record to import it.")]
    NewerArchive {
        /// The archive's format version.
        found: u64,
        /// The newest format this build reads.
        supported: u64,
    },
    /// The archive's own structure is broken.
    #[error("This settings archive is damaged.")]
    Damaged,
    /// The archive holds no settings.
    #[error("This archive holds no settings.")]
    Empty,
    /// One kind of settings in the archive was saved by a newer Open
    /// Record.
    #[error("Part of this archive was saved by a newer Open Record: {}. Update Open Record to import it.", .0.noun())]
    NewerFile(SettingsFile),
    /// One kind of settings in the archive is in a format this build does
    /// not read.
    #[error("Part of this archive is in a format this build does not read: {}.", .0.noun())]
    UnsupportedFile(SettingsFile),
    /// One kind of settings in the archive does not pass its checks.
    #[error("Part of this archive is damaged: {}.", .0.noun())]
    DamagedFile(SettingsFile),
    /// No settings are saved on this computer yet.
    #[error("There are no saved settings to export yet.")]
    NothingToExport,
    /// The settings folder could not be read.
    #[error("The settings folder could not be read.")]
    SettingsUnreadable,
    /// The archive would go inside the settings folder, where it could
    /// replace a settings file.
    #[error("Choose a folder outside the settings folder for the archive.")]
    InsideSettingsFolder,
    /// The archive or the request could not be written.
    #[error("The file could not be written.")]
    Unwritable,
}

/// Exports, checks and schedules settings archives.
pub trait SettingsArchive: Send + Sync {
    /// Write every settings file this build can read into one archive at
    /// `to`, replacing a file there (the system dialog asked first). Never
    /// writes a secret.
    fn export(&self, to: &Path) -> Result<ExportReport, SettingsArchiveError>;

    /// Check the archive at `from` without writing anything: its version,
    /// then every file in it through its own reader.
    fn check_import(&self, from: &Path) -> Result<ImportPreview, SettingsArchiveError>;

    /// Save `request` for the next start, replacing one already waiting.
    /// An import is checked again first.
    fn schedule(&self, request: &PendingSettings) -> Result<(), SettingsArchiveError>;

    /// The change waiting for the next start, if any.
    fn scheduled(&self) -> Result<Option<Scheduled>, SettingsArchiveError>;

    /// Drop the change waiting for the next start; nothing waiting is not
    /// an error.
    fn cancel(&self) -> Result<(), SettingsArchiveError>;

    /// Why the archive cannot be used in this session, if it cannot.
    fn unavailable_reason(&self) -> Option<&'static str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_name_one_kind_each() {
        for file in SettingsFile::ALL {
            assert_eq!(SettingsFile::from_slug(file.slug()), Some(file));
            assert_eq!(
                file.noun(),
                file.label().to_lowercase(),
                "the noun is the label inside a sentence"
            );
        }
        assert_eq!(SettingsFile::from_slug("plugins"), None);
    }

    #[test]
    fn messages_name_the_part_and_the_versions() {
        assert_eq!(
            SettingsArchiveError::NewerArchive {
                found: 2,
                supported: 1
            }
            .to_string(),
            "This archive was made by a newer Open Record (format 2; this build reads format 1). \
             Update Open Record to import it."
        );
        assert_eq!(
            SettingsArchiveError::DamagedFile(SettingsFile::AudioRouting).to_string(),
            "Part of this archive is damaged: audio routing."
        );
        assert_eq!(
            SettingsArchiveError::NewerFile(SettingsFile::Preferences).to_string(),
            "Part of this archive was saved by a newer Open Record: preferences. Update Open \
             Record to import it."
        );
    }
}
