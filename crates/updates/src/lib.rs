//! Open Record — updates adapter (ADR-0036).
//!
//! - [`GithubReleases`] lists the published releases of the Open Record
//!   repository with the GitHub REST API.
//! - [`DownloadingInstaller`] downloads a release's installer, checks its
//!   SHA-256 against the release's `SHA256SUMS.txt` and starts it.
//!
//! Requests send nothing that identifies the user: no token, no cookie,
//! no version, a fixed user agent. Both adapters block on the network;
//! the application calls them from a background executor.

#![forbid(unsafe_code)]

mod checksums;
mod github;
mod http;
mod installer;
#[cfg(test)]
mod test_server;

pub use github::GithubReleases;
pub use installer::DownloadingInstaller;
