//! The published releases of the Open Record repository, from the GitHub
//! REST API (`GET /repos/{owner}/{repo}/releases`), without a token.
//!
//! The list is used rather than `/releases/latest`, which leaves out
//! pre-releases: every `0.x` release is published as one (ADR-0035). Which
//! release is offered is the domain's rule (`offered_update`, ADR-0036).
//!
//! The API answers 60 requests an hour for a whole internet connection.
//! Past that, the versions are read from the feed of the releases page, and
//! the files of each from its checksums (ADR-0378).

use std::time::Duration;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::updates::{PublishedRelease, ReleaseAsset, ReleaseFeed};
use openrecord_application::services::updates::CHECKSUMS_FILE;
use openrecord_domain::version::Version;
use serde::Deserialize;
use tracing::{debug, warn};
use ureq::Agent;

use crate::http::agent;

/// The releases of github.com/BuuDevOff/OpenRecord, newest first, as many
/// as one page holds.
const OPEN_RECORD_RELEASES: &str =
    "https://api.github.com/repos/BuuDevOff/OpenRecord/releases?per_page=100";

/// The releases page, whose feed is `<page>.atom`.
const OPEN_RECORD_PAGE: &str = "https://github.com/BuuDevOff/OpenRecord/releases";

/// How many releases of the feed have their files looked up, newest first.
const LOOKED_UP: usize = 3;

/// The largest list read: a page of 100 releases with their files is far
/// below it.
const LIST_LIMIT: u64 = 8 * 1024 * 1024;

/// The published releases on GitHub.
pub struct GithubReleases {
    agent: Agent,
    url: String,
    page: String,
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
        Self::at(OPEN_RECORD_RELEASES, OPEN_RECORD_PAGE, true)
    }

    fn at(url: &str, page: &str, https_only: bool) -> Self {
        Self {
            agent: agent(Duration::from_secs(30), https_only),
            url: url.to_owned(),
            page: page.to_owned(),
        }
    }

    /// The body at `url`.
    fn read(&self, url: &str) -> Result<Vec<u8>, ureq::Error> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/vnd.github+json, */*;q=0.5")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()?;
        response
            .body_mut()
            .with_config()
            .limit(LIST_LIMIT)
            .read_to_vec()
    }

    /// The releases without the API.
    fn read_page(&self) -> Result<Vec<PublishedRelease>, ureq::Error> {
        let feed = self.read(&format!("{}.atom", self.page))?;
        let mut releases = versions_of(&String::from_utf8_lossy(&feed));
        releases.sort_by(|a, b| b.cmp(a));
        Ok(releases
            .into_iter()
            .enumerate()
            .map(|(place, version)| {
                let files = format!("{}/download/v{version}", self.page);
                let sums = (place < LOOKED_UP)
                    .then(|| self.read(&format!("{files}/{CHECKSUMS_FILE}")).ok())
                    .flatten()
                    .unwrap_or_default();
                PublishedRelease {
                    page: format!("{}/tag/v{version}", self.page),
                    assets: assets_of(&String::from_utf8_lossy(&sums), &files),
                    version,
                }
            })
            .collect())
    }
}

impl ReleaseFeed for GithubReleases {
    fn published(&self) -> Result<Vec<PublishedRelease>, ApplicationError> {
        let failed = |reason: String| {
            warn!(%reason, "the update check failed");
            ApplicationError::Adapter(format!("cannot list the releases on GitHub: {reason}"))
        };
        let body = match self.read(&self.url) {
            Ok(body) => body,
            Err(ureq::Error::StatusCode(status @ (403 | 429))) => {
                debug!(
                    status,
                    "the GitHub API asks to wait; reading the releases page"
                );
                return self.read_page().map_err(|error| failed(error.to_string()));
            }
            Err(error) => return Err(failed(error.to_string())),
        };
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

/// The versions of a releases feed. Only its own `<id>` elements are read:
/// the notes are escaped, so none of their text looks like one.
fn versions_of(feed: &str) -> Vec<Version> {
    feed.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let id = entry.split_once("<id>")?.1.split_once("</id>")?.0;
            id.rsplit_once("/v")?.1.parse().ok()
        })
        .collect()
}

/// The files that `sums`, the checksums of a release, names, and the
/// checksums themselves; none when there are no checksums.
fn assets_of(sums: &str, files: &str) -> Vec<ReleaseAsset> {
    let mut names: Vec<&str> = sums
        .lines()
        .filter_map(|line| Some(line.split_once(' ')?.1.trim_start_matches([' ', '*'])))
        .filter(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
        })
        .collect();
    if !names.is_empty() {
        names.push(CHECKSUMS_FILE);
    }
    names
        .into_iter()
        .map(|name| ReleaseAsset {
            name: name.to_owned(),
            url: format!("{files}/{name}"),
        })
        .collect()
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
        let feed = GithubReleases::at(&server.url("/releases"), &server.url("/page"), false);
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

    /// The feed of the releases page, cut down, with notes that hold what
    /// looks like a release.
    const FEED: &str = r#"<?xml version="1.0"?><feed><id>tag:github.com,2008:page</id>
      <entry><id>tag:github.com,2008:Repository/1/v0.1.0-alpha.2</id>
        <content type="html">&lt;id&gt;x/v9.9.9&lt;/id&gt; "/v8.0.0"</content></entry>
      <entry><id>tag:github.com,2008:Repository/1/v0.1.0-alpha.3</id></entry>
      <entry><id>tag:github.com,2008:Repository/1/nightly</id></entry></feed>"#;

    #[test]
    fn when_the_api_asks_to_wait_the_releases_page_gives_the_versions() {
        let sums = b"00  OpenRecord-0.1.0-alpha.3-windows-x64-setup.exe\n00 *../evil.exe\n";
        for status in [403, 429] {
            let server = TestServer::start(vec![
                Reply::status("/releases", status),
                Reply::ok("/page.atom", FEED.as_bytes()),
                Reply::ok("/page/download/v0.1.0-alpha.3/SHA256SUMS.txt", sums),
            ]);
            let feed = GithubReleases::at(&server.url("/releases"), &server.url("/page"), false);
            let releases = feed.published().unwrap();
            let versions: Vec<String> = releases.iter().map(|r| r.version.to_string()).collect();
            assert_eq!(versions, ["0.1.0-alpha.3", "0.1.0-alpha.2"]);
            assert_eq!(releases[0].page, server.url("/page/tag/v0.1.0-alpha.3"));
            let files: Vec<&str> = releases[0].assets.iter().map(|a| a.name.as_str()).collect();
            assert_eq!(
                files,
                [
                    "OpenRecord-0.1.0-alpha.3-windows-x64-setup.exe",
                    CHECKSUMS_FILE
                ]
            );
            assert_eq!(
                releases[0].assets[0].url,
                server.url(
                    "/page/download/v0.1.0-alpha.3/OpenRecord-0.1.0-alpha.3-windows-x64-setup.exe"
                )
            );
            // Without its checksums, a release is offered by its page only.
            assert_eq!(releases[1].assets, Vec::new());
        }
    }

    #[test]
    fn an_error_status_is_an_error() {
        let server = TestServer::start(vec![
            Reply::status("/releases", 500),
            Reply::ok("/page.atom", FEED.as_bytes()),
        ]);
        let error = GithubReleases::at(&server.url("/releases"), &server.url("/page"), false)
            .published()
            .unwrap_err();
        assert!(error.to_string().contains("500"), "{error}");
        assert_eq!(server.requests().len(), 1);
    }

    /// The real releases page, read as when the API asks to wait. It needs
    /// the network.
    #[test]
    #[ignore = "needs the network"]
    fn the_real_releases_page_is_read_over_https() {
        let releases = GithubReleases::new().read_page().unwrap();
        for release in &releases {
            println!("  {} {:?}", release.version, release.assets);
        }
        assert_ne!(releases.len(), 0);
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
