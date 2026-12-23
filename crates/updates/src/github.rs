//! The published releases of the Open Record repository, from the GitHub
//! REST API (`GET /repos/{owner}/{repo}/releases`), without a token.
//!
//! The list is used rather than `/releases/latest`, which leaves out
//! pre-releases: every `0.x` release is published as one (ADR-0035). Which
//! release is offered is the domain's rule (`offered_update`, ADR-0036).

use std::time::Duration;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::updates::{PublishedRelease, ReleaseAsset, ReleaseFeed};
use openrecord_domain::version::Version;
use serde::Deserialize;
use tracing::{debug, warn};
use ureq::Agent;

use crate::http::agent;

/// The releases of github.com/BuuDevOff/OpenRecord, newest first, as many
/// as one page holds.
const OPEN_RECORD_RELEASES: &str =
    "https://api.github.com/repos/BuuDevOff/OpenRecord/releases?per_page=100";

/// The largest list read: a page of 100 releases with their files is far
/// below it.
const LIST_LIMIT: u64 = 8 * 1024 * 1024;

/// The published releases on GitHub.
pub struct GithubReleases {
    agent: Agent,
    url: String,
}

impl std::fmt::Debug for GithubReleases {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GithubReleases")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl Default for GithubReleases {
    fn default() -> Self {
        Self::new()
    }
}

impl GithubReleases {
    /// The releases of the Open Record repository, over HTTPS only.
    #[must_use]
    pub fn new() -> Self {
        Self::at(OPEN_RECORD_RELEASES, true)
    }

    fn at(url: &str, https_only: bool) -> Self {
        Self {
            agent: agent(Duration::from_secs(30), https_only),
            url: url.to_owned(),
        }
    }
}

impl ReleaseFeed for GithubReleases {
    fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
        let failed = |reason: String| {
            warn!(%reason, "the update check failed");
            ApplicationError::Adapter(format!("cannot list the releases on GitHub: {reason}"))
        };
        let mut response = self
            .agent
            .get(&self.url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(|error| failed(error.to_string()))?;
        let body = response
            .body_mut()
            .with_config()
            .limit(LIST_LIMIT)
            .read_to_vec()
            .map_err(|error| failed(error.to_string()))?;
        parse(&body).map_err(failed)
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The published releases in a list: drafts and tags that are not
/// `v<version>` are left out.
pub(crate) fn parse(body: &[u8]) -> Result<Vec<PublishedRelease>, String> {
    let releases: Vec<Release> =
        serde_json::from_slice(body).map_err(|error| format!("unexpected answer: {error}"))?;
    Ok(releases
        .into_iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let version = release
                .tag_name
                .strip_prefix('v')
                .and_then(|text| text.parse::<Version>().ok());
            let Some(version) = version else {
                debug!(tag = %release.tag_name, "a release tag is not v<version>; skipped");
                return None;
            };
            Some(PublishedRelease {
                version,
                page: release.html_url,
                assets: release
                    .assets
                    .into_iter()
                    .map(|asset| ReleaseAsset {
                        name: asset.name,
                        url: asset.browser_download_url,
                    })
                    .collect(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    /// An answer of the GitHub API, cut down to the fields read and a few
    /// others.
    const LIST: &str = r#"[
      {"tag_name": "v0.2.0", "draft": false, "prerelease": true,
       "html_url": "https://github.com/BuuDevOff/OpenRecord/releases/tag/v0.2.0",
       "assets": [
         {"name": "OpenRecord-0.2.0-windows-x64-setup.exe", "size": 7000000,
          "browser_download_url": "https://github.com/BuuDevOff/OpenRecord/releases/download/v0.2.0/OpenRecord-0.2.0-windows-x64-setup.exe"},
         {"name": "SHA256SUMS.txt", "size": 500,
          "browser_download_url": "https://github.com/BuuDevOff/OpenRecord/releases/download/v0.2.0/SHA256SUMS.txt"}
       ]},
      {"tag_name": "v0.3.0", "draft": true, "html_url": "https://example.test/draft", "assets": []},
      {"tag_name": "nightly", "draft": false, "html_url": "https://example.test/nightly", "assets": []},
      {"tag_name": "v0.1.0", "draft": false, "html_url": "https://example.test/v0.1.0"}
    ]"#;

    #[test]
    fn published_releases_are_read_and_drafts_and_other_tags_left_out() {
        let releases = parse(LIST.as_bytes()).unwrap();
        let versions: Vec<String> = releases.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(versions, ["0.2.0", "0.1.0"]);
        assert_eq!(
            releases[0].page,
            "https://github.com/BuuDevOff/OpenRecord/releases/tag/v0.2.0"
        );
        assert_eq!(releases[0].assets.len(), 2);
        assert_eq!(releases[0].assets[1].name, "SHA256SUMS.txt");
        assert_eq!(releases[1].assets, Vec::new());
    }

    #[test]
    fn an_answer_that_is_not_a_list_is_an_error() {
        assert!(parse(br#"{"message": "Not Found"}"#).is_err());
        assert!(parse(b"<html>").is_err());
    }

    #[test]
    fn the_list_is_fetched_with_the_api_headers() {
        let server = TestServer::start(vec![Reply::ok("/releases", LIST.as_bytes())]);
        let feed = GithubReleases::at(&server.url("/releases"), false);
        let releases = feed.published().unwrap();
        assert_eq!(releases.len(), 2);
        let request = server.requests().remove(0).to_ascii_lowercase();
        assert!(request.starts_with("get /releases "), "{request}");
        assert!(
            request.contains("accept: application/vnd.github+json"),
            "{request}"
        );
        assert!(
            request.contains("user-agent: openrecord-update-check"),
            "{request}"
        );
        assert!(!request.contains("authorization"), "{request}");
        assert!(!request.contains("cookie"), "{request}");
    }

    #[test]
    fn an_error_status_is_an_error() {
        let server = TestServer::start(vec![Reply::status("/releases", 403)]);
        let error = GithubReleases::at(&server.url("/releases"), false)
            .published()
            .unwrap_err();
        assert!(error.to_string().contains("403"), "{error}");
    }

    /// The real list on GitHub, over HTTPS with the operating system's
    /// trust store. It needs the network, so it runs only by hand:
    /// `cargo test -p openrecord-updates -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network"]
    fn the_real_list_is_read_over_https() {
        let releases = GithubReleases::new().published().unwrap();
        println!("{} published releases on GitHub", releases.len());
        for release in &releases {
            println!(
                "  {} {} ({} files)",
                release.version,
                release.page,
                release.assets.len()
            );
        }
    }

    /// The list as the app reads it, at the address of a server on
    /// loopback that has it over plain HTTP.
    #[test]
    fn plain_http_is_refused_outside_the_tests() {
        let server = TestServer::start(vec![Reply::ok("/releases", LIST.as_bytes())]);
        let mut feed = GithubReleases::new();
        assert!(feed.url.starts_with("https://"), "{}", feed.url);
        feed.url = server.url("/releases");
        let error = feed.published().unwrap_err();
        assert!(error.to_string().contains("cannot list"), "{error}");
        assert_eq!(server.requests(), Vec::<String>::new());
    }
}
