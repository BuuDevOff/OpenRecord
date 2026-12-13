//! Plugin and host API versions.

use std::fmt;

use thiserror::Error;

/// `MAJOR.MINOR.PATCH`. Pre-release and build parts are refused in
/// manifest format 1, so the field order is also the order of precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PluginVersion {
    /// Raised by a change that breaks compatibility.
    pub major: u32,
    /// Raised by an addition.
    pub minor: u32,
    /// Raised by a fix.
    pub patch: u32,
}

/// Why a text is not a plugin version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PluginVersionError {
    /// Not three dot-separated decimal numbers.
    #[error("a version is three numbers separated by dots, such as 1.2.0")]
    Malformed,
    /// A `-pre-release` or `+build` part follows the three numbers.
    #[error("a plugin version may not have a pre-release or build part")]
    PreReleaseOrBuild,
    /// A number other than `0` starts with `0`.
    #[error("a version number may not start with a zero")]
    LeadingZero,
    /// A number does not fit in 32 bits.
    #[error("a version number is too large")]
    TooLarge,
}

impl PluginVersion {
    /// The version `major.minor.patch`.
    #[must_use]
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Read `MAJOR.MINOR.PATCH`, for example `1.2.0`. Each number is
    /// decimal ASCII digits without a sign and without a leading zero.
    pub fn parse(text: &str) -> Result<Self, PluginVersionError> {
        let (core, has_suffix) = match text.find(['-', '+']) {
            Some(at) => (&text[..at], true),
            None => (text, false),
        };
        let mut parts = core.split('.');
        let (Some(major), Some(minor), Some(patch), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(PluginVersionError::Malformed);
        };
        let version = Self::new(number(major)?, number(minor)?, number(patch)?);
        if has_suffix {
            return Err(PluginVersionError::PreReleaseOrBuild);
        }
        Ok(version)
    }
}

fn number(text: &str) -> Result<u32, PluginVersionError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(PluginVersionError::Malformed);
    }
    if text.len() > 1 && text.starts_with('0') {
        return Err(PluginVersionError::LeadingZero);
    }
    // Only digits are left, so overflow is the one possible failure.
    text.parse().map_err(|_| PluginVersionError::TooLarge)
}

impl fmt::Display for PluginVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Versions from `min` (included) to `max` (excluded).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VersionRange {
    min: PluginVersion,
    max: PluginVersion,
}

impl VersionRange {
    /// The compatible range of `v`: from `v` up to the next raise of its
    /// first non-zero part (1.2.3 -> <2.0.0, 0.2.3 -> <0.3.0,
    /// 0.0.3 -> <0.0.4). 0.0.0 gives the range of 0.0.0 alone. When that
    /// part is already `u32::MAX` it cannot be raised, and the range is
    /// empty: no version is compatible with it.
    #[must_use]
    pub fn compatible_with(v: PluginVersion) -> Self {
        let max = if v.major > 0 {
            v.major
                .checked_add(1)
                .map_or(v, |major| PluginVersion::new(major, 0, 0))
        } else if v.minor > 0 {
            v.minor
                .checked_add(1)
                .map_or(v, |minor| PluginVersion::new(0, minor, 0))
        } else {
            v.patch
                .checked_add(1)
                .map_or(v, |patch| PluginVersion::new(0, 0, patch))
        };
        Self { min: v, max }
    }

    /// Whether `v` is within the range.
    #[must_use]
    pub fn contains(&self, v: PluginVersion) -> bool {
        self.min <= v && v < self.max
    }

    /// Lowest version of the range, included.
    #[must_use]
    pub const fn min(&self) -> PluginVersion {
        self.min
    }

    /// First version past the range, excluded.
    #[must_use]
    pub const fn max(&self) -> PluginVersion {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(major: u32, minor: u32, patch: u32) -> PluginVersion {
        PluginVersion::new(major, minor, patch)
    }

    #[test]
    fn versions_are_read_and_written_back() {
        for (text, version) in [
            ("0.0.0", v(0, 0, 0)),
            ("1.2.0", v(1, 2, 0)),
            ("10.20.30", v(10, 20, 30)),
            ("4294967295.0.1", v(u32::MAX, 0, 1)),
        ] {
            assert_eq!(PluginVersion::parse(text), Ok(version));
            assert_eq!(version.to_string(), text);
        }
    }

    #[test]
    fn malformed_versions_are_refused() {
        let cases = [
            ("", PluginVersionError::Malformed),
            ("1", PluginVersionError::Malformed),
            ("1.2", PluginVersionError::Malformed),
            ("1.2.3.4", PluginVersionError::Malformed),
            ("1..3", PluginVersionError::Malformed),
            ("+1.2.3", PluginVersionError::Malformed),
            ("1.+2.3", PluginVersionError::Malformed),
            ("1.2.3 ", PluginVersionError::Malformed),
            ("v1.2.3", PluginVersionError::Malformed),
            ("1.2.x", PluginVersionError::Malformed),
            ("01.2.3", PluginVersionError::LeadingZero),
            ("1.00.3", PluginVersionError::LeadingZero),
            ("1.2.4294967296", PluginVersionError::TooLarge),
            ("1.2.3-beta.1", PluginVersionError::PreReleaseOrBuild),
            ("1.2.3+build.5", PluginVersionError::PreReleaseOrBuild),
            ("1.2.3-", PluginVersionError::PreReleaseOrBuild),
        ];
        for (text, error) in cases {
            assert_eq!(PluginVersion::parse(text), Err(error), "{text:?}");
        }
    }

    #[test]
    fn order_is_major_then_minor_then_patch() {
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(1, 2, 0) > v(1, 1, 99));
        assert!(v(1, 2, 3) > v(1, 2, 2));
        assert_eq!(v(1, 2, 3).cmp(&v(1, 2, 3)), std::cmp::Ordering::Equal);
    }

    #[test]
    fn compatible_ranges_stop_at_the_next_raise_of_the_first_non_zero_part() {
        let cases = [
            (v(1, 2, 3), v(2, 0, 0)),
            (v(0, 2, 3), v(0, 3, 0)),
            (v(0, 0, 3), v(0, 0, 4)),
            (v(0, 0, 0), v(0, 0, 1)),
        ];
        for (version, max) in cases {
            let range = VersionRange::compatible_with(version);
            assert_eq!(range.min(), version);
            assert_eq!(range.max(), max);
            assert!(range.contains(version));
            assert!(!range.contains(max));
        }
        let range = VersionRange::compatible_with(v(1, 2, 3));
        assert!(range.contains(v(1, 9, 0)));
        assert!(range.contains(v(1, 2, 4)));
        assert!(!range.contains(v(1, 2, 2)));
        assert!(!range.contains(v(0, 9, 9)));
        assert!(!range.contains(v(2, 0, 0)));
        let range = VersionRange::compatible_with(v(0, 1, 0));
        assert!(range.contains(v(0, 1, 7)));
        assert!(!range.contains(v(0, 2, 0)));
    }

    #[test]
    fn a_part_that_cannot_be_raised_gives_an_empty_range() {
        for version in [v(u32::MAX, 0, 0), v(0, u32::MAX, 5), v(0, 0, u32::MAX)] {
            let range = VersionRange::compatible_with(version);
            assert!(!range.contains(version), "{version}");
        }
    }
}
