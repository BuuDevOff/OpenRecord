//! Telling whether a message carries a link.
//!
//! This is a detector for the "links" filter, not a URL parser: nothing is
//! parsed, opened or resolved. A message has a link when its text holds
//! `http://`, `https://` or `www.` (in any case) followed by at least one
//! character that is not whitespace. Bare host names such as
//! `example.com` are not detected: telling them apart from ordinary
//! sentences ("ok.so") needs a list of top-level domains, which the
//! domain does not carry.

/// The markers that start a link, in lower case.
const MARKERS: [&str; 3] = ["http://", "https://", "www."];

/// Whether `text` holds a link, see the module documentation.
#[must_use]
pub fn contains_link(text: &str) -> bool {
    let lower = text.to_lowercase();
    MARKERS.iter().any(|marker| {
        lower.match_indices(marker).any(|(index, _)| {
            lower[index + marker.len()..]
                .chars()
                .next()
                .is_some_and(|next| !next.is_whitespace())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_and_www_are_links() {
        for text in [
            "see https://example.invalid/x",
            "HTTP://EXAMPLE.INVALID",
            "go to www.example.invalid now",
            "(https://example.invalid)",
            "mixed\u{e9}https://x",
        ] {
            assert!(contains_link(text), "{text}");
        }
    }

    #[test]
    fn plain_text_has_no_link() {
        for text in [
            "",
            "hello there",
            "http:// alone",
            "https://",
            "www. nothing",
            "ok.so what",
            "example.com",
            "httpx://example.invalid",
        ] {
            assert!(!contains_link(text), "{text}");
        }
    }
}
