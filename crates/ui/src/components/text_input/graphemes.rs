//! Grapheme cluster and word boundaries for caret movement, from the
//! Unicode text segmentation rules (UAX #29,
//! <https://www.unicode.org/reports/tr29/>) as implemented by the
//! `unicode-segmentation` crate.
//!
//! Every offset is a byte offset into UTF-8 text. A caret only ever rests
//! on a grapheme cluster boundary, so one press of an arrow key or
//! Backspace moves over what a reader sees as one character: an accented
//! letter written with a combining mark, an emoji with a skin tone, a
//! family emoji joined with zero-width joiners, or a flag.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// The start of the grapheme cluster before `offset`, or 0.
pub(super) fn prev_grapheme(text: &str, offset: usize) -> usize {
    text.grapheme_indices(true)
        .rev()
        .map(|(start, _)| start)
        .find(|start| *start < offset)
        .unwrap_or(0)
}

/// The end of the grapheme cluster that starts at or after `offset`, or
/// the end of `text`.
pub(super) fn next_grapheme(text: &str, offset: usize) -> usize {
    text.grapheme_indices(true)
        .map(|(start, cluster)| start + cluster.len())
        .find(|end| *end > offset)
        .unwrap_or(text.len())
}

/// Every grapheme cluster boundary of `text`, from 0 to `text.len()`.
pub(super) fn boundaries(text: &str) -> Vec<usize> {
    let mut boundaries: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(start, _)| start)
        .collect();
    boundaries.push(text.len());
    boundaries
}

/// `offset`, moved to the nearest grapheme cluster boundary. Halfway
/// between two boundaries it goes to the earlier one.
pub(super) fn snap_to_boundary(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    for (start, cluster) in text.grapheme_indices(true) {
        let end = start + cluster.len();
        if offset <= start {
            return start;
        }
        if offset < end {
            return if offset - start <= end - offset {
                start
            } else {
                end
            };
        }
    }
    text.len()
}

/// Length of the longest prefix of `text` that is made of whole grapheme
/// clusters and fits in `max_bytes`.
pub(super) fn prefix_within(text: &str, max_bytes: usize) -> usize {
    if text.len() <= max_bytes {
        return text.len();
    }
    text.grapheme_indices(true)
        .map(|(start, cluster)| start + cluster.len())
        .take_while(|end| *end <= max_bytes)
        .last()
        .unwrap_or(0)
}

/// Whether a word-boundary segment is a word rather than spaces or
/// punctuation.
fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// The start of the word before `offset`, skipping the spaces and
/// punctuation in between, or 0.
pub(super) fn prev_word(text: &str, offset: usize) -> usize {
    text.split_word_bound_indices()
        .rev()
        .find(|(start, segment)| *start < offset && is_word(segment))
        .map_or(0, |(start, _)| start)
}

/// The end of the word after `offset`, skipping the spaces and
/// punctuation in between, or the end of `text`.
pub(super) fn next_word(text: &str, offset: usize) -> usize {
    text.split_word_bound_indices()
        .map(|(start, segment)| (start + segment.len(), segment))
        .find(|(end, segment)| *end > offset && is_word(segment))
        .map_or(text.len(), |(end, _)| end)
}

/// The word-boundary segment that contains `offset`: a word, a run of
/// spaces or one punctuation mark. At the end of `text`, the last
/// segment; in empty text, `0..0`.
pub(super) fn segment_at(text: &str, offset: usize) -> Range<usize> {
    let mut last = 0..0;
    for (start, segment) in text.split_word_bound_indices() {
        let range = start..start + segment.len();
        if range.contains(&offset) {
            return range;
        }
        last = range;
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every caret stop reached by pressing Right from the start.
    fn stops_forward(text: &str) -> Vec<usize> {
        let mut stops = vec![0];
        let mut offset = 0;
        while offset < text.len() {
            offset = next_grapheme(text, offset);
            stops.push(offset);
        }
        stops
    }

    /// Every caret stop reached by pressing Left from the end.
    fn stops_backward(text: &str) -> Vec<usize> {
        let mut stops = vec![text.len()];
        let mut offset = text.len();
        while offset > 0 {
            offset = prev_grapheme(text, offset);
            stops.push(offset);
        }
        stops.reverse();
        stops
    }

    #[test]
    fn a_combining_accent_stays_with_its_letter() {
        // "e" + U+0301 COMBINING ACUTE ACCENT, then "x".
        let text = "e\u{301}x";
        assert_eq!(stops_forward(text), vec![0, 3, 4]);
        assert_eq!(stops_backward(text), vec![0, 3, 4]);
        assert_eq!(boundaries(text), vec![0, 3, 4]);
    }

    #[test]
    fn an_emoji_with_a_skin_tone_is_one_cluster() {
        // U+1F44D THUMBS UP + U+1F3FD MEDIUM SKIN TONE: 8 bytes.
        let text = "a\u{1F44D}\u{1F3FD}b";
        assert_eq!(stops_forward(text), vec![0, 1, 9, 10]);
        assert_eq!(stops_backward(text), vec![0, 1, 9, 10]);
    }

    #[test]
    fn a_zero_width_joiner_family_is_one_cluster() {
        // Man, ZWJ, woman, ZWJ, girl: 4 + 3 + 4 + 3 + 4 bytes.
        let text = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(text.len(), 18);
        assert_eq!(stops_forward(text), vec![0, 18]);
        assert_eq!(prev_grapheme(text, 18), 0);
    }

    #[test]
    fn two_flags_are_two_clusters() {
        // Regional indicators F R and D E: two flags of 8 bytes each.
        let text = "\u{1F1EB}\u{1F1F7}\u{1F1E9}\u{1F1EA}";
        assert_eq!(stops_forward(text), vec![0, 8, 16]);
        assert_eq!(stops_backward(text), vec![0, 8, 16]);
    }

    #[test]
    fn crlf_is_one_cluster() {
        let text = "a\r\nb";
        assert_eq!(stops_forward(text), vec![0, 1, 3, 4]);
    }

    #[test]
    fn moves_clamp_at_the_ends() {
        assert_eq!(prev_grapheme("abc", 0), 0);
        assert_eq!(next_grapheme("abc", 3), 3);
        assert_eq!(prev_grapheme("", 0), 0);
        assert_eq!(next_grapheme("", 0), 0);
        assert_eq!(boundaries(""), vec![0]);
    }

    #[test]
    fn word_moves_follow_a_server_address() {
        // UAX #29 keeps "live.example.com" together (full stop between
        // letters) and splits at the colon and the slashes.
        let text = "rtmp://live.example.com/app";
        assert_eq!(next_word(text, 0), 4);
        assert_eq!(next_word(text, 4), 23);
        assert_eq!(next_word(text, 23), 27);
        assert_eq!(next_word(text, 27), 27);
        assert_eq!(prev_word(text, 27), 24);
        assert_eq!(prev_word(text, 24), 7);
        assert_eq!(prev_word(text, 7), 0);
        assert_eq!(prev_word(text, 0), 0);
    }

    #[test]
    fn word_moves_skip_spaces_and_punctuation() {
        let text = "  hello,   world!  ";
        assert_eq!(next_word(text, 0), 7);
        assert_eq!(next_word(text, 7), 16);
        assert_eq!(next_word(text, 16), text.len());
        assert_eq!(prev_word(text, text.len()), 11);
        assert_eq!(prev_word(text, 11), 2);
        assert_eq!(prev_word(text, 2), 0);
        // From inside a word, to its own ends.
        assert_eq!(next_word(text, 4), 7);
        assert_eq!(prev_word(text, 4), 2);
    }

    #[test]
    fn snapping_goes_to_the_nearest_boundary() {
        // Family emoji: boundaries at 0 and 18.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(snap_to_boundary(family, 4), 0);
        assert_eq!(snap_to_boundary(family, 9), 0);
        assert_eq!(snap_to_boundary(family, 10), 18);
        assert_eq!(snap_to_boundary(family, 99), 18);
        assert_eq!(snap_to_boundary("e\u{301}", 1), 0);
        assert_eq!(snap_to_boundary("abc", 2), 2);
    }

    #[test]
    fn prefixes_never_split_a_cluster() {
        let text = "ab\u{1F44D}\u{1F3FD}c";
        assert_eq!(prefix_within(text, 99), 11);
        assert_eq!(prefix_within(text, 11), 11);
        assert_eq!(prefix_within(text, 10), 10);
        assert_eq!(prefix_within(text, 9), 2);
        assert_eq!(prefix_within(text, 2), 2);
        assert_eq!(prefix_within(text, 0), 0);
        assert_eq!(prefix_within("", 0), 0);
    }

    #[test]
    fn segments_cover_words_spaces_and_punctuation() {
        let text = "ab  cd.";
        assert_eq!(segment_at(text, 0), 0..2);
        assert_eq!(segment_at(text, 1), 0..2);
        assert_eq!(segment_at(text, 2), 2..4);
        assert_eq!(segment_at(text, 5), 4..6);
        assert_eq!(segment_at(text, 6), 6..7);
        assert_eq!(segment_at(text, 7), 6..7);
        assert_eq!(segment_at("", 0), 0..0);
    }
}
