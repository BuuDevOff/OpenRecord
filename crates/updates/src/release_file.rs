//! A plugin's package among the files of a GitHub release (ADR-0447,
//! ADR-0448): found from the link its author gives, and downloaded.
//!
//! Nothing here is trusted: the caller compares what was downloaded with
//! the digest it holds, or shows the user what is in it.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use ureq::{Agent, ResponseExt};

use crate::folder::FolderError;
use crate::http::agent;

/// How long one package may take: the largest on a slow line.
const TOTAL: Duration = Duration::from_secs(600);
/// The end of a package's file name.
const PACKAGE: &str = ".orplugin";
/// The largest answer read of the API: ten releases with their files.
const ANSWER_LIMIT: u64 = 4 * 1024 * 1024;
/// How many releases are looked at, newest first.
const LOOKED_AT: usize = 10;

/// Why no package was found behind a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FindError {
    /// The link is not one of a GitHub repository, release or release file.
    NotALink,
    /// No answer, or a connection that broke.
    Network,
    /// GitHub knows no such public repository or release.
    NotFound,
    /// GitHub asks to wait.
    Later,
    /// The release, or the last ones, hold no `.orplugin` file.
    NoPackage,
    /// The release holds several: the link of one is needed.
    Several,
}

/// What a link of GitHub names.
#[derive(Debug, PartialEq, Eq)]
enum Link {
    /// A file of a release, as given.
    File(String),
    /// The release `tag` of `repository`, `owner/name`.
    Release { repository: String, tag: String },
    /// A repository, its newest release meant.
    Repository(String),
}

/// Whether `text` could be a link rather than a path.
#[must_use]
pub fn is_link(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("github.com/")
}

fn read_link(text: &str) -> Option<Link> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find("github.com/")?;
    // Written with `https://`, with `www.`, or with neither.
    matches!(&lower[..at], "" | "https://" | "https://www." | "www.").then_some(())?;
    let path = text[at + "github.com/".len()..].split(['?', '#']).next()?;
    let plain = |part: &str| {
        !part.is_empty()
            && !part.chars().all(|c| c == '.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.%+~".contains(c))
    };
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    parts.iter().all(|part| plain(part)).then_some(())?;
    match parts.as_slice() {
        [owner, name] | [owner, name, "releases"] | [owner, name, "releases", "latest"] => {
            let name = name.strip_suffix(".git").unwrap_or(name);
            plain(name).then(|| Link::Repository(format!("{owner}/{name}")))
        }
        [owner, name, "releases", "tag", tag] => Some(Link::Release {
            repository: format!("{owner}/{name}"),
            tag: (*tag).to_owned(),
        }),
        [_, _, "releases", "download", _, file] if file.ends_with(PACKAGE) => Some(Link::File(
            format!("https://github.com/{}", parts.join("/")),
        )),
        _ => None,
    }
}

#[derive(Deserialize)]
struct Release {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// The address of the one package of `release`, if it holds one.
fn package_of(release: Release) -> Result<Option<String>, FindError> {
    let mut packages = release
        .assets
        .into_iter()
        .filter(|asset| asset.name.ends_with(PACKAGE))
        .map(|asset| asset.browser_download_url);
    match (packages.next(), packages.next()) {
        (_, Some(_)) => Err(FindError::Several),
        (package, None) => Ok(package),
    }
}

/// The packages of plugins published on GitHub.
pub struct ReleaseFiles {
    agent: Agent,
    api: String,
}

impl std::fmt::Debug for ReleaseFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReleaseFiles").finish_non_exhaustive()
    }
}

impl Default for ReleaseFiles {
    fn default() -> Self {
        Self::new()
    }
}

impl ReleaseFiles {
    /// Over HTTPS only. Connects to nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::at("https://api.github.com", true)
    }

    fn at(api: &str, https_only: bool) -> Self {
        Self {
            agent: agent(TOTAL, https_only),
            api: api.to_owned(),
        }
    }

    /// The address of the package behind `link`: a repository, one of its
    /// releases, or the file itself. Blocks.
    ///
    /// # Errors
    ///
    /// See [`FindError`].
    pub fn find(&self, link: &str) -> Result<String, FindError> {
        let releases: Vec<Release> = match read_link(link).ok_or(FindError::NotALink)? {
            Link::File(address) => return Ok(address),
            Link::Release { repository, tag } => {
                vec![self.ask(&format!("{repository}/releases/tags/{tag}"))?]
            }
            Link::Repository(repository) => {
                self.ask(&format!("{repository}/releases?per_page={LOOKED_AT}"))?
            }
        };
        for release in releases.into_iter().filter(|release| !release.draft) {
            if let Some(package) = package_of(release)? {
                return Ok(package);
            }
        }
        Err(FindError::NoPackage)
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, FindError> {
        let mut answer = self
            .agent
            .get(format!("{}/repos/{path}", self.api))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(|error| match error {
                ureq::Error::StatusCode(404) => FindError::NotFound,
                ureq::Error::StatusCode(403 | 429) => FindError::Later,
                _ => FindError::Network,
            })?;
        let body = answer
            .body_mut()
            .with_config()
            .limit(ANSWER_LIMIT)
            .read_to_vec()
            .map_err(|_| FindError::Network)?;
        serde_json::from_slice(&body).map_err(|_| FindError::Network)
    }

    /// Write the file at `address`, of at most `most` bytes, as the new file
    /// `into`. Follows the redirects of GitHub to its file servers, in HTTPS
    /// only. Blocks. On an error the file is removed.
    ///
    /// # Errors
    ///
    /// See [`FolderError`]; [`FolderError::Storage`] when it cannot be
    /// written.
    pub fn save(&self, address: &str, most: u64, into: &Path) -> Result<(), FolderError> {
        let mut answer = self
            .agent
            .get(address)
            .call()
            .map_err(|error| match error {
                ureq::Error::StatusCode(_) => FolderError::Refused,
                _ => FolderError::Network,
            })?;
        tracing::debug!(host = ?answer.get_uri().host(), "a plugin's package is being downloaded");
        let mut file = File::create_new(into).map_err(|_| FolderError::Storage)?;
        // One byte more tells a file of exactly that size from a longer one.
        let mut body = answer
            .body_mut()
            .with_config()
            .limit(most.saturating_add(1))
            .reader();
        let written = copy(&mut body, &mut file, most);
        drop(file);
        if written.is_err() {
            let _ = fs::remove_file(into);
        }
        written
    }
}

fn copy(from: &mut dyn io::Read, into: &mut File, most: u64) -> Result<(), FolderError> {
    let mut part = vec![0; 64 * 1024];
    let mut left = most;
    loop {
        let count = match from.read(&mut part) {
            Ok(0) => return into.sync_all().map_err(|_| FolderError::Storage),
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(FolderError::Network),
        };
        left = left
            .checked_sub(u64::try_from(count).unwrap_or(u64::MAX))
            .ok_or(FolderError::TooLarge)?;
        into.write_all(&part[..count])
            .map_err(|_| FolderError::Storage)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    #[test]
    fn a_link_names_a_repository_a_release_or_a_file() {
        let repository = || Some(Link::Repository("example/notes".to_owned()));
        for text in [
            "https://github.com/example/notes",
            "https://github.com/example/notes/",
            "github.com/example/notes.git",
            "https://www.GitHub.com/example/notes?tab=readme",
            "https://github.com/example/notes/releases/latest",
        ] {
            assert_eq!(read_link(text), repository(), "{text}");
            assert!(is_link(text) || text.starts_with("www."));
        }
        assert_eq!(
            read_link("https://github.com/example/notes/releases/tag/v1.0"),
            Some(Link::Release {
                repository: "example/notes".to_owned(),
                tag: "v1.0".to_owned()
            })
        );
        let file = "https://github.com/example/notes/releases/download/v1/notes.orplugin";
        assert_eq!(read_link(file), Some(Link::File(file.to_owned())));
        for text in [
            "https://example.org/github.com/example/notes",
            "https://example.org/notes.orplugin",
            "http://github.com/example/notes",
            "https://github.com/example",
            "https://github.com/../notes",
            "https://github.com/example/notes/releases/download/v1/notes.zip",
            "C:\\plugins\\notes",
        ] {
            assert_eq!(read_link(text), None, "{text}");
        }
        assert!(!is_link("C:\\plugins\\notes") && !is_link("./notes"));
    }

    fn release(files: &[&str]) -> String {
        let files: Vec<String> = files
            .iter()
            .map(|name| format!(r#"{{"name":"{name}","browser_download_url":"https://f/{name}"}}"#))
            .collect();
        format!(r#"{{"draft":false,"assets":[{}]}}"#, files.join(","))
    }

    #[test]
    fn the_newest_release_with_a_package_is_the_one() {
        let releases = format!(
            "[{},{},{}]",
            release(&["notes.zip"]),
            release(&["notes.orplugin", "SHA256SUMS.txt"]),
            release(&["old.orplugin"])
        );
        let two = release(&["a.orplugin", "b.orplugin"]);
        let server = TestServer::start(vec![
            Reply::ok("/repos/e/notes/releases?per_page=10", releases.as_bytes()),
            Reply::ok("/repos/e/none/releases?per_page=10", b"[]"),
            Reply::ok("/repos/e/two/releases/tags/v1", two.as_bytes()),
            Reply::status("/repos/e/busy/releases?per_page=10", 403),
            Reply::status("/repos/e/gone/releases?per_page=10", 404),
        ]);
        let files = ReleaseFiles::at(server.url("").trim_end_matches('/'), false);
        let find = |path: &str| files.find(&format!("https://github.com/{path}"));
        assert_eq!(find("e/notes").as_deref(), Ok("https://f/notes.orplugin"));
        assert_eq!(find("e/none"), Err(FindError::NoPackage));
        assert_eq!(find("e/two/releases/tag/v1"), Err(FindError::Several));
        assert_eq!(find("e/busy"), Err(FindError::Later));
        assert_eq!(find("e/gone"), Err(FindError::NotFound));
        assert_eq!(files.find("https://example.org/"), Err(FindError::NotALink));
    }

    #[test]
    fn a_file_is_saved_through_a_redirect_within_its_size() {
        let server = TestServer::start(vec![
            Reply::redirect("/file", "/moved"),
            Reply::ok("/moved", b"12345"),
            Reply::cut("/cut", b"12345", 2),
        ]);
        let into = std::env::temp_dir().join(format!("openrecord-package-{}", std::process::id()));
        let _ = fs::remove_file(&into);
        let files = ReleaseFiles::at("http://127.0.0.1", false);
        assert_eq!(files.save(&server.url("/file"), 5, &into), Ok(()));
        assert_eq!(fs::read(&into).unwrap(), b"12345");
        // Never over a file that is there.
        assert_eq!(
            files.save(&server.url("/file"), 5, &into),
            Err(FolderError::Storage)
        );
        fs::remove_file(&into).unwrap();
        for (path, most, error) in [
            ("/file", 4, FolderError::TooLarge),
            ("/none", 5, FolderError::Refused),
            ("/cut", 5, FolderError::Network),
        ] {
            assert_eq!(
                files.save(&server.url(path), most, &into),
                Err(error),
                "{path}"
            );
            assert!(!into.exists(), "{path}");
        }
    }

    #[test]
    #[ignore = "needs the network"]
    fn a_file_of_a_real_release_is_downloaded_through_its_redirect() {
        let into = std::env::temp_dir().join(format!("or-real-{}", std::process::id()));
        let address = "https://github.com/BuuDevOff/OpenRecord/releases/download/\
                       v0.9.0-alpha.4/SHA256SUMS.txt";
        let saved = ReleaseFiles::new().save(address, 64 * 1024, &into);
        let text = fs::read_to_string(&into);
        let _ = fs::remove_file(&into);
        assert!(saved.is_ok(), "{saved:?}");
        assert!(text.unwrap().contains("windows"));
    }
}
