//! Paths of files inside a plugin package (ADR-0064).

use std::fmt;

use thiserror::Error;

/// Longest path inside a package, in bytes. Not fixed by ADR-0064: the
/// package is unpacked under `<data>/plugins/<id>/<version>/`, whose own
/// length the path adds to.
pub const MAX_PATH_BYTES: usize = 255;

/// A relative path inside a package, such as `bin/filter.exe`: segments
/// separated by `/`, each a portable file name. Checked when it is made,
/// so it can be joined to the unpack folder without leaving it.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PackagePath(String);

/// Why a text is not a package path. No variant carries the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PathError {
    /// The path is empty.
    #[error("the path is empty")]
    Empty,
    /// The path is longer than 255 bytes.
    #[error("the path is longer than 255 bytes")]
    TooLong,
    /// The path starts with `/`, ends with `/` or holds `//`.
    #[error("the path is absolute, ends with '/' or has an empty part")]
    EmptySegment,
    /// A segment is `.` or `..`.
    #[error("the path has a '.' or '..' part")]
    DotSegment,
    /// The path holds `\`, which Windows reads as a separator.
    #[error("the path holds a backslash; parts are separated by '/'")]
    Backslash,
    /// The path holds `:`, as a drive or a stream name would.
    #[error("the path holds a colon")]
    Colon,
    /// The path holds a control character.
    #[error("the path holds a control character")]
    ControlCharacter,
    /// A segment holds `<`, `>`, `"`, `|`, `?` or `*`, ends with a dot
    /// or a space, or is a Windows device name such as `NUL` or
    /// `com1.txt`: Windows refuses or renames such files.
    #[error("the path has a part that is not a portable file name")]
    NotPortable,
}

/// Device names Windows reserves in every folder, with any extension.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

impl PackagePath {
    /// Check `text` and keep it as a package path.
    pub fn parse(text: &str) -> Result<Self, PathError> {
        if text.is_empty() {
            return Err(PathError::Empty);
        }
        if text.len() > MAX_PATH_BYTES {
            return Err(PathError::TooLong);
        }
        if text.contains('\\') {
            return Err(PathError::Backslash);
        }
        if text.contains(':') {
            return Err(PathError::Colon);
        }
        if text.chars().any(char::is_control) {
            return Err(PathError::ControlCharacter);
        }
        for segment in text.split('/') {
            match segment {
                "" => return Err(PathError::EmptySegment),
                "." | ".." => return Err(PathError::DotSegment),
                _ if !is_portable(segment) => return Err(PathError::NotPortable),
                _ => {}
            }
        }
        Ok(Self(text.to_owned()))
    }

    /// The path's text, with `/` between segments.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The path in lower case, for comparisons that ignore case as
    /// Windows and macOS file systems do.
    pub(super) fn folded(&self) -> String {
        self.0.to_lowercase()
    }
}

/// Whether Windows keeps `segment` as it is written.
pub(crate) fn is_portable(segment: &str) -> bool {
    if segment.ends_with(['.', ' ']) || segment.contains(['<', '>', '"', '|', '?', '*']) {
        return false;
    }
    let stem = segment.split('.').next().unwrap_or(segment);
    !RESERVED
        .iter()
        .any(|reserved| stem.trim_end().eq_ignore_ascii_case(reserved))
}

/// Shows the length only: a path comes from the package, and debug output
/// may reach a log.
impl fmt::Debug for PackagePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PackagePath({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_portable_paths_are_accepted() {
        for text in [
            "plugin.wasm",
            "bin/filter.exe",
            "a/b/c/d.e.f",
            ".hidden",
            "..name",
            "name..txt",
            "console.txt",
            "com10",
            "Caf\u{e9}/\u{5f55}\u{5c4f}.bin",
            "with space/inside name",
        ] {
            let path = PackagePath::parse(text).unwrap();
            assert_eq!(path.as_str(), text);
        }
        let longest = "a".repeat(MAX_PATH_BYTES);
        assert!(PackagePath::parse(&longest).is_ok());
    }

    #[test]
    fn each_rule_has_its_error() {
        let too_long = "a".repeat(MAX_PATH_BYTES + 1);
        let cases = [
            ("", PathError::Empty),
            (too_long.as_str(), PathError::TooLong),
            ("/plugin.wasm", PathError::EmptySegment),
            ("bin/", PathError::EmptySegment),
            ("bin//x", PathError::EmptySegment),
            ("/", PathError::EmptySegment),
            (".", PathError::DotSegment),
            ("..", PathError::DotSegment),
            ("../plugin.wasm", PathError::DotSegment),
            ("bin/./x", PathError::DotSegment),
            ("bin/../../x", PathError::DotSegment),
            ("bin\\x", PathError::Backslash),
            ("..\\x", PathError::Backslash),
            ("\\\\server\\share", PathError::Backslash),
            ("C:/x", PathError::Colon),
            ("c:x", PathError::Colon),
            ("x:stream", PathError::Colon),
            ("bin/x\u{0}", PathError::ControlCharacter),
            ("bin/x\ny", PathError::ControlCharacter),
            ("x\u{7f}", PathError::ControlCharacter),
            ("x\u{85}", PathError::ControlCharacter),
            ("x.", PathError::NotPortable),
            ("x ", PathError::NotPortable),
            ("bin./x", PathError::NotPortable),
            ("a<b", PathError::NotPortable),
            ("a>b", PathError::NotPortable),
            ("a\"b", PathError::NotPortable),
            ("a|b", PathError::NotPortable),
            ("a?b", PathError::NotPortable),
            ("a*b", PathError::NotPortable),
            ("NUL", PathError::NotPortable),
            ("bin/nul.txt", PathError::NotPortable),
            ("Com1.tar.gz", PathError::NotPortable),
            ("con.d/file", PathError::NotPortable),
            ("lpt9", PathError::NotPortable),
            ("aux /x", PathError::NotPortable),
        ];
        for (text, error) in cases {
            assert_eq!(PackagePath::parse(text), Err(error), "{text:?}");
        }
    }

    #[test]
    fn debug_output_shows_no_text() {
        let path = PackagePath::parse("secret-name.bin").unwrap();
        let shown = format!("{path:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert_eq!(shown, "PackagePath(15 bytes)");
    }
}
