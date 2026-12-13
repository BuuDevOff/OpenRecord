//! Plugin identifier.

use std::fmt;

use thiserror::Error;

use super::limits::MAX_ID_BYTES;

/// Reverse-DNS identifier, for example `org.example.chat-filter`.
///
/// 3 to 128 bytes of ASCII lower-case letters, digits, `-` and `.`; at
/// least two dot-separated segments, none empty, none starting or ending
/// with `-`. Two non-empty segments and their dot already make three
/// bytes, so a shorter text fails the segment rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PluginId(String);

/// Why a text is not a plugin identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum PluginIdError {
    /// The text is empty.
    #[error("the plugin identifier is empty")]
    Empty,
    /// The text is longer than 128 bytes.
    #[error("the plugin identifier is longer than 128 bytes")]
    TooLong,
    /// A character is not a lower-case ASCII letter, a digit, `-` or `.`.
    #[error("the plugin identifier may only hold lower-case letters, digits, '-' and '.'")]
    BadCharacter,
    /// Fewer than two segments, an empty segment, or a segment that
    /// starts or ends with `-`.
    #[error("the plugin identifier needs two or more dot-separated parts, none empty or starting or ending with '-'")]
    BadSegment,
}

impl PluginId {
    /// Check `text` and keep it as an identifier.
    pub fn parse(text: &str) -> Result<Self, PluginIdError> {
        if text.is_empty() {
            return Err(PluginIdError::Empty);
        }
        if text.len() > MAX_ID_BYTES {
            return Err(PluginIdError::TooLong);
        }
        let allowed = |byte: u8| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
        };
        if !text.bytes().all(allowed) {
            return Err(PluginIdError::BadCharacter);
        }
        let mut segments = 0_usize;
        for segment in text.split('.') {
            if segment.is_empty() || segment.starts_with('-') || segment.ends_with('-') {
                return Err(PluginIdError::BadSegment);
            }
            segments += 1;
        }
        if segments < 2 {
            return Err(PluginIdError::BadSegment);
        }
        Ok(Self(text.to_owned()))
    }

    /// The identifier's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_dns_identifiers_are_accepted() {
        for text in [
            "org.example.chat-filter",
            "a.b",
            "com.example.plugin2",
            "io.github.user-name.my-plugin",
            "0.9",
        ] {
            let id = PluginId::parse(text).unwrap();
            assert_eq!(id.as_str(), text);
            assert_eq!(id.to_string(), text);
        }
    }

    #[test]
    fn each_rule_has_its_error() {
        let cases = [
            ("", PluginIdError::Empty),
            ("Org.example", PluginIdError::BadCharacter),
            ("org.exa mple", PluginIdError::BadCharacter),
            ("org.example_plugin", PluginIdError::BadCharacter),
            ("org.exemple\u{e9}", PluginIdError::BadCharacter),
            ("org/example", PluginIdError::BadCharacter),
            ("example", PluginIdError::BadSegment),
            ("ab", PluginIdError::BadSegment),
            ("org..example", PluginIdError::BadSegment),
            (".org.example", PluginIdError::BadSegment),
            ("org.example.", PluginIdError::BadSegment),
            ("org.-example", PluginIdError::BadSegment),
            ("org.example-", PluginIdError::BadSegment),
            (".", PluginIdError::BadSegment),
        ];
        for (text, error) in cases {
            assert_eq!(PluginId::parse(text), Err(error), "{text:?}");
        }
    }

    #[test]
    fn the_length_limit_is_128_bytes() {
        let longest = format!("org.{}", "a".repeat(MAX_ID_BYTES - 4));
        assert_eq!(longest.len(), MAX_ID_BYTES);
        assert!(PluginId::parse(&longest).is_ok());
        let too_long = format!("{longest}a");
        assert_eq!(PluginId::parse(&too_long), Err(PluginIdError::TooLong));
    }
}
