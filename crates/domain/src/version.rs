//! Release versions and which one an update offers (ADR-0036).
//!
//! A [`Version`] is a SemVer 2.0.0 version without build metadata, the form
//! of the workspace version and of the release tags (`v<version>`,
//! ADR-0035). Versions are ordered by SemVer precedence:
//! `1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-beta < 1.0.0-rc.1 < 1.0.0`.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use thiserror::Error;

/// A SemVer 2.0.0 version without build metadata.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    /// The pre-release identifiers (`rc.1` is `["rc", 1]`), empty for a
    /// release.
    pre: Vec<Identifier>,
}

/// One dot-separated pre-release identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Identifier {
    Numeric(u64),
    Alphanumeric(String),
}

/// Why a text is not a [`Version`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0:?} is not a SemVer version (major.minor.patch, optionally -pre.release)")]
pub struct VersionError(String);

impl Version {
    /// A release version, without a pre-release part.
    #[must_use]
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
            pre: Vec::new(),
        }
    }

    /// Whether the version has a pre-release part (`1.0.0-rc.1`).
    #[must_use]
    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }

    /// The three numbers, without the pre-release part.
    #[must_use]
    pub const fn numbers(&self) -> (u64, u64, u64) {
        (self.major, self.minor, self.patch)
    }
}

/// A number without a leading zero, as SemVer requires.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > 1 && text.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

impl FromStr for Version {
    type Err = VersionError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = || VersionError(text.to_owned());
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            // Build metadata (`+...`) is not allowed: the number check
            // refuses the `+`.
            None => (text, None),
        };
        let mut parts = core.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(error());
        };
        let (Some(major), Some(minor), Some(patch)) = (number(major), number(minor), number(patch))
        else {
            return Err(error());
        };
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|identifier| {
                    if identifier.is_empty()
                        || !identifier
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    {
                        return None;
                    }
                    if identifier.bytes().all(|b| b.is_ascii_digit()) {
                        number(identifier).map(Identifier::Numeric)
                    } else {
                        Some(Identifier::Alphanumeric(identifier.to_owned()))
                    }
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(error)?,
        };
        Ok(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (index, identifier) in self.pre.iter().enumerate() {
            f.write_str(if index == 0 { "-" } else { "." })?;
            match identifier {
                Identifier::Numeric(value) => write!(f, "{value}")?,
                Identifier::Alphanumeric(value) => f.write_str(value)?,
            }
        }
        Ok(())
    }
}

impl Ord for Identifier {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            // Numeric identifiers have lower precedence than alphanumeric
            // ones.
            (Self::Numeric(_), Self::Alphanumeric(_)) => Ordering::Less,
            (Self::Alphanumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::Alphanumeric(a), Self::Alphanumeric(b)) => a.as_bytes().cmp(b.as_bytes()),
        }
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers().cmp(&other.numbers()).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A pre-release comes before its release.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                // Identifier by identifier; when one list is a prefix of
                // the other, the longer one is greater.
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The version an update offers to a user of `current`, among the
/// `published` ones: the newest that is newer than `current`.
///
/// A version with a pre-release part (`1.0.0-rc.1`) is offered only to a
/// user who runs one: someone on a release is never moved to a test build.
/// A `0.x` release has no pre-release part and is offered to everyone.
#[must_use]
pub fn offered_update<'a>(
    current: &Version,
    published: impl IntoIterator<Item = &'a Version>,
) -> Option<&'a Version> {
    published
        .into_iter()
        .filter(|version| *version > current)
        .filter(|version| !version.is_prerelease() || current.is_prerelease())
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn versions_read_and_write_back() {
        for text in [
            "0.0.0",
            "1.2.3",
            "10.20.30",
            "1.0.0-rc.1",
            "1.0.0-alpha.beta-2.0x",
        ] {
            assert_eq!(v(text).to_string(), text);
        }
        assert_eq!(v("1.2.3").numbers(), (1, 2, 3));
        assert!(v("1.0.0-rc.1").is_prerelease());
        assert!(!v("1.0.0").is_prerelease());
        assert_eq!(Version::new(0, 2, 0), v("0.2.0"));
    }

    #[test]
    fn malformed_versions_are_refused() {
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "01.2.3",
            "1.02.3",
            "1.2.03",
            "1.2.3-",
            "1.2.3-rc..1",
            "1.2.3-rc.01",
            "1.2.3-r c",
            "1.2.3+build",
            "1.2.3-rc+build",
            "-1.2.3",
            "1.2.x",
            " 1.2.3",
        ] {
            assert!(text.parse::<Version>().is_err(), "{text:?} was accepted");
        }
    }

    #[test]
    fn precedence_follows_semver() {
        // The chain of the SemVer specification, item 11.
        let chain = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "2.0.0",
            "10.0.0",
        ];
        for pair in chain.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
            assert!(v(pair[1]) > v(pair[0]), "{} > {}", pair[1], pair[0]);
        }
        assert_eq!(v("1.0.0").cmp(&v("1.0.0")), Ordering::Equal);
    }

    #[test]
    fn the_newest_newer_release_is_offered() {
        let published = [v("0.1.0"), v("0.3.0"), v("0.2.0"), v("0.2.5")];
        assert_eq!(offered_update(&v("0.2.0"), &published), Some(&v("0.3.0")));
        assert_eq!(offered_update(&v("0.3.0"), &published), None);
        assert_eq!(offered_update(&v("0.4.0"), &published), None);
        assert_eq!(offered_update(&v("0.2.0"), []), None);
    }

    #[test]
    fn every_earlier_test_version_is_offered_the_newest() {
        let published = [
            v("0.1.0-alpha.1"),
            v("0.1.0-alpha.2"),
            v("0.1.0-alpha.3"),
            v("0.8.3-alpha.3"),
            v("0.9.0-alpha.4"),
            v("1.0.0-beta.1"),
        ];
        for earlier in &published[..5] {
            assert_eq!(offered_update(earlier, &published), Some(&published[5]));
        }
        assert_eq!(offered_update(&published[5], &published), None);
    }

    #[test]
    fn test_builds_are_offered_only_to_users_of_a_test_build() {
        let published = [v("1.0.0"), v("1.1.0-rc.1")];
        assert_eq!(offered_update(&v("0.9.0"), &published), Some(&v("1.0.0")));
        assert_eq!(offered_update(&v("1.0.0"), &published), None);
        assert_eq!(
            offered_update(&v("1.0.0-rc.2"), &published),
            Some(&v("1.1.0-rc.1"))
        );
        // A user of a test build is moved to the release that follows it.
        assert_eq!(
            offered_update(&v("1.0.0-rc.1"), &[v("1.0.0")]),
            Some(&v("1.0.0"))
        );
    }
}
