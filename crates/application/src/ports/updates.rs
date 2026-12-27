//! Finding a newer Open Record and starting its installer (ADR-0036).
//!
//! [`ReleaseFeed`] lists the published releases; [`UpdateInstaller`]
//! downloads an installer, checks it against the release's checksums and
//! starts it. Both block on the network: call them from a background
//! executor, never from the UI thread.

use std::path::PathBuf;

use openrecord_domain::version::Version;

use crate::errors::ApplicationError;

/// A file attached to a published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    /// The file name, such as `SHA256SUMS.txt`.
    pub name: String,
    /// Where it is downloaded from.
    pub url: String,
}

/// A published release: drafts are never listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedRelease {
    /// The version of its tag, `v<version>`.
    pub version: Version,
    /// The release page, with its notes.
    pub page: String,
    /// Its files.
    pub assets: Vec<ReleaseAsset>,
}

/// Where the published releases are listed.
pub trait ReleaseFeed: Send + Sync {
    /// The published releases, in any order. Blocks on the network.
    fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError>;
}

/// The files that install a release on this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePackage {
    /// The installer.
    pub installer: ReleaseAsset,
    /// `SHA256SUMS.txt` of the same release, which holds the installer's
    /// SHA-256.
    pub checksums: ReleaseAsset,
}

/// A newer release this build is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    /// Its version.
    pub version: Version,
    /// Its release page, with its notes.
    pub page: String,
    /// What installs it here, when this platform installs updates from
    /// the app. Without it, the user downloads the release from its page.
    pub package: Option<UpdatePackage>,
}

/// An installer downloaded and checked against its release's checksums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedInstaller {
    /// Where it was saved.
    pub path: PathBuf,
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Downloaded {
    /// The bytes received.
    pub bytes: u64,
    /// How many there are, when the server says so.
    pub total: Option<u64>,
}

/// Downloads an installer, checks it and starts it, in two steps so that
/// the caller can look again at what the app is doing before the
/// installer starts: the download can take minutes.
pub trait UpdateInstaller: Send + Sync {
    /// Download `package.installer` and check its SHA-256 against the line
    /// for it in `package.checksums`. Blocks on the network, and
    /// tells `progress` how far it is. Nothing is kept when the download or
    /// the check fails.
    fn prepare(
        &self,
        package: &UpdatePackage,
        progress: &dyn Fn(Downloaded),
    ) -> Result<CheckedInstaller, ApplicationError>;

    /// Start `installer`. On success it is running and replaces the
    /// program: the app must quit at once, and the installer starts it
    /// again, also when it ends without replacing it.
    fn launch(&self, installer: &CheckedInstaller) -> Result<(), ApplicationError>;

    /// Whether the installer of `package`, a release newer than this
    /// program, was started before: it then ended without replacing the
    /// program. Answers `true` once for each start.
    fn ended_early(&self, _package: &UpdatePackage) -> bool {
        false
    }
}
