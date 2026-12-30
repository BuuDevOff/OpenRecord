//! Open Record — updates adapter (ADR-0036).
//!
//! - [`GithubReleases`] lists the published releases of the Open Record
//!   repository with the GitHub REST API.
//! - [`DownloadingInstaller`] downloads a release's installer, checks its
//!   SHA-256 against the release's `SHA256SUMS.txt` and starts it.
//! - [`portable`] replaces a portable copy with the one of a release's
//!   archive (ADR-0365).
//! - [`oauth`] holds the platform sign-in's adapters (ADR-0189), here
//!   because this crate already has the HTTPS client and *ring*.
//! - [`HttpsPictureFetcher`] reads chat emote pictures and avatars from
//!   the hosts it is given, once the user turned them on (ADR-0280).
//! - [`YouTubeChat`] and [`KickChat`] join the chats of the platforms whose
//!   chat API is HTTPS (ADR-0305).
//! - [`HttpsFolder`] reads the files of the plugin registry the user's
//!   trust file names, when the user asks (ADR-0320).
//! - [`SiteShowcase`] reads the pictures and the lists the Marketplace shows
//!   from the site, at the press that reads that list (ADR-0453).
//! - [`ReleaseFiles`] finds and downloads a plugin's package among the
//!   files of a GitHub release (ADR-0448).
//! - [`HttpsFaultReports`] sends crash and error reports, once the user
//!   allowed them (ADR-0367).
//! - [`HttpsPerformanceReports`] sends how a recording or a stream
//!   performed, with a consent of its own (ADR-0368).
//!
//! The update check's requests send nothing that identifies the user: no
//! token, no cookie, no version, a fixed user agent. The sign-in's
//! requests carry the user's codes and tokens to the configured platform
//! only. The adapters block on the network; the application calls them
//! from a background executor.

#![forbid(unsafe_code)]

mod chat_api;
mod chat_pictures;
mod checksums;
mod fault_reports;
mod folder;
#[cfg(test)]
mod fuzz_tests;
mod github;
mod http;
mod installer;
mod kept_installers;
pub mod oauth;
mod performance_reports;
pub mod platform_api;
pub mod portable;
mod release_file;
mod showcase;
#[cfg(test)]
mod showcase_tests;
#[cfg(test)]
mod test_server;
mod viewer_counts;

pub use chat_api::{
    KickChat, YouTubeChat, KICK_CHAT_SCOPES, YOUTUBE_CHAT_SCOPES, YOUTUBE_PICTURE_HOST,
};
pub use chat_pictures::HttpsPictureFetcher;
pub use fault_reports::HttpsFaultReports;
pub use folder::{FolderError, HttpsFolder};
pub use github::GithubReleases;
pub use installer::{installed_by_setup, DownloadingInstaller};
pub use kept_installers::KeptInstallers;
pub use performance_reports::HttpsPerformanceReports;
pub use release_file::{is_link, FindError, ReleaseFiles};
pub use showcase::SiteShowcase;
pub use viewer_counts::PlatformViewerCounts;
