//! The title and category of a destination's stream (TASK.md section 9,
//! ADR-0190).
//!
//! A [`StreamMetadata`] is saved with its destination. It is the user's
//! own text: Open Record hands it to the platform's official API when one
//! lets a streaming tool set it, and keeps it otherwise. The bounds below
//! are Open Record's own, set so that a value fits every form and file:
//! they are not a platform's limit, and a platform may refuse a shorter
//! title. The category is the identifier the platform gives its
//! categories (a number on the platforms whose API Open Record knows), not
//! a display name.

use std::fmt;

use thiserror::Error;

/// Longest title, in characters (Open Record's bound, not a platform's).
pub const TITLE_MAX_CHARS: usize = 140;

/// Longest category identifier, in characters (Open Record's bound).
pub const CATEGORY_MAX_CHARS: usize = 64;

/// Why a title or a category was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MetadataProblem {
    /// The title is longer than [`TITLE_MAX_CHARS`].
    #[error("the title is longer than {TITLE_MAX_CHARS} characters")]
    TitleTooLong,
    /// The category is longer than [`CATEGORY_MAX_CHARS`].
    #[error("the category is longer than {CATEGORY_MAX_CHARS} characters")]
    CategoryTooLong,
    /// The title holds a line break or another control character.
    #[error("the title must be one line without control characters")]
    TitleControl,
    /// The category holds a space, a line break or a control character.
    #[error("the category is an identifier, without spaces or control characters")]
    CategoryControl,
}

/// The title and category of a destination's stream, each trimmed and
/// possibly empty. Only [`StreamMetadata::new`] makes one, so every value
/// is within the bounds of this module.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct StreamMetadata {
    title: String,
    category: String,
}

impl StreamMetadata {
    /// The metadata of `title` and `category`, trimmed.
    ///
    /// # Errors
    ///
    /// The first problem found, the title's first.
    pub fn new(title: &str, category: &str) -> Result<Self, MetadataProblem> {
        let title = title.trim();
        let category = category.trim();
        if title.chars().any(char::is_control) {
            return Err(MetadataProblem::TitleControl);
        }
        if title.chars().count() > TITLE_MAX_CHARS {
            return Err(MetadataProblem::TitleTooLong);
        }
        if category
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(MetadataProblem::CategoryControl);
        }
        if category.chars().count() > CATEGORY_MAX_CHARS {
            return Err(MetadataProblem::CategoryTooLong);
        }
        Ok(Self {
            title: title.to_owned(),
            category: category.to_owned(),
        })
    }

    /// The title; empty when the user set none.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The category identifier; empty when the user set none.
    #[must_use]
    pub fn category(&self) -> &str {
        &self.category
    }

    /// Whether neither a title nor a category is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.category.is_empty()
    }
}

/// The title and category are the user's text: `Debug` says only whether
/// each is set, so a log line never carries them.
impl fmt::Debug for StreamMetadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamMetadata")
            .field("title_set", &!self.title.is_empty())
            .field("category_set", &!self.category.is_empty())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_trimmed_and_may_be_empty() {
        let metadata = StreamMetadata::new("  Speedrun night  ", " 509658 ").unwrap();
        assert_eq!(metadata.title(), "Speedrun night");
        assert_eq!(metadata.category(), "509658");
        assert!(!metadata.is_empty());
        let empty = StreamMetadata::new("   ", "").unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty, StreamMetadata::default());
    }

    #[test]
    fn the_bounds_count_characters_not_bytes() {
        let long = "é".repeat(TITLE_MAX_CHARS);
        assert!(StreamMetadata::new(&long, "").is_ok());
        let longer = "é".repeat(TITLE_MAX_CHARS + 1);
        assert_eq!(
            StreamMetadata::new(&longer, ""),
            Err(MetadataProblem::TitleTooLong)
        );
        let category = "1".repeat(CATEGORY_MAX_CHARS + 1);
        assert_eq!(
            StreamMetadata::new("", &category),
            Err(MetadataProblem::CategoryTooLong)
        );
    }

    #[test]
    fn control_characters_and_spaced_categories_are_refused() {
        assert_eq!(
            StreamMetadata::new("one\ntwo", ""),
            Err(MetadataProblem::TitleControl)
        );
        assert_eq!(
            StreamMetadata::new("tab\there", ""),
            Err(MetadataProblem::TitleControl)
        );
        assert_eq!(
            StreamMetadata::new("", "Just Chatting"),
            Err(MetadataProblem::CategoryControl)
        );
        // A title may hold quotes, backslashes and any script.
        assert!(StreamMetadata::new("\"Ünïcödé\" \\ 配信 🎮", "").is_ok());
    }

    #[test]
    fn debug_never_prints_the_text() {
        let metadata = StreamMetadata::new("Secret plans", "42").unwrap();
        let printed = format!("{metadata:?}");
        assert!(!printed.contains("Secret"), "{printed}");
        assert!(!printed.contains("42"), "{printed}");
        assert!(printed.contains("title_set: true"), "{printed}");
    }
}
