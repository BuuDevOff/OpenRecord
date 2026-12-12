//! The editing state of a single-line text field: its text, selection and
//! input-method composition, with no GPUI type, so every rule is unit
//! tested.
//!
//! Three offset spaces are kept apart:
//! - **content UTF-8**: byte offsets into the text, used everywhere in
//!   this module;
//! - **content UTF-16**: what the platform text services send and
//!   receive, converted at the `*_utf16` methods;
//! - **display UTF-8**: byte offsets into the text that is drawn, which
//!   for a hidden secret is one bullet per grapheme cluster. Only geometry
//!   (layout, hit testing, caret position) goes through [`Display`].
//!
//! A secret buffer never hands its text out except through
//! [`EditBuffer::take`] and [`EditBuffer::with_text`], zeroes the memory it
//! stops using, and prints `<redacted>` in `Debug`. Zeroing is best effort:
//! the clipboard, the platform and GPUI may keep copies this module cannot
//! reach.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

use super::graphemes;

/// The character a hidden secret shows for each grapheme cluster.
pub(super) const BULLET: char = '\u{2022}';

/// Which way a caret moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    /// Towards the start of the text.
    Backward,
    /// Towards the end of the text.
    Forward,
}

/// How far a caret moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Motion {
    /// One grapheme cluster.
    Grapheme(Direction),
    /// To the start (backward) or end (forward) of a word. In a secret,
    /// to the start or end of the text, so the shape of the secret is not
    /// revealed.
    Word(Direction),
    /// To the start of the text.
    LineStart,
    /// To the end of the text.
    LineEnd,
}

/// The editing state of a single-line text field.
pub(super) struct EditBuffer {
    text: String,
    /// The selection, in content bytes; empty when only a caret shows.
    selected: Range<usize>,
    /// Whether the caret is at the start of the selection.
    reversed: bool,
    /// Text the input method is composing, in content bytes.
    marked: Option<Range<usize>>,
    secret: bool,
    /// Longest text accepted, in UTF-8 bytes.
    max_len: usize,
}

/// What a field draws, and how its offsets map to the content's.
pub(super) struct Display<'a> {
    text: Cow<'a, str>,
    /// For a hidden secret, the content offset of each grapheme cluster
    /// boundary: boundary `i` is drawn at display offset
    /// `i * BULLET.len_utf8()`. `None` when the content is drawn as is.
    boundaries: Option<Vec<usize>>,
}

/// Prints the length only: a revealed secret is displayed as itself, and
/// `Display` does not know whether it holds one.
impl fmt::Debug for Display<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Display")
            .field("len", &self.text.len())
            .field("masked", &self.boundaries.is_some())
            .finish_non_exhaustive()
    }
}

impl Display<'_> {
    /// The text to shape and draw.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Display offset of content offset `content`. Inside a hidden
    /// grapheme cluster, the offset of its bullet.
    pub(super) fn to_display(&self, content: usize) -> usize {
        match &self.boundaries {
            None => content.min(self.text.len()),
            Some(boundaries) => {
                let index = boundaries
                    .partition_point(|boundary| *boundary <= content)
                    .saturating_sub(1);
                index * BULLET.len_utf8()
            }
        }
    }

    /// Display range of content range `content`.
    pub(super) fn range_to_display(&self, content: &Range<usize>) -> Range<usize> {
        self.to_display(content.start)..self.to_display(content.end)
    }

    /// Content offset of display offset `display`, on a grapheme cluster
    /// boundary.
    pub(super) fn to_content(&self, display: usize) -> usize {
        match &self.boundaries {
            None => display,
            Some(boundaries) => {
                let index = (display / BULLET.len_utf8()).min(boundaries.len() - 1);
                boundaries[index]
            }
        }
    }
}

impl EditBuffer {
    /// An empty field that accepts up to `max_len` bytes.
    pub(super) fn plain(max_len: usize) -> Self {
        Self::empty(String::new(), false, max_len)
    }

    /// An empty secret field that accepts up to `max_len` bytes. Its whole
    /// capacity is reserved up front, so editing never reallocates and
    /// leaves no copy of the secret behind.
    pub(super) fn secret(max_len: usize) -> Self {
        Self::empty(String::with_capacity(max_len), true, max_len)
    }

    fn empty(text: String, secret: bool, max_len: usize) -> Self {
        Self {
            text,
            selected: 0..0,
            reversed: false,
            marked: None,
            secret,
            max_len,
        }
    }

    /// Whether this buffer holds a secret.
    pub(super) fn is_secret(&self) -> bool {
        self.secret
    }

    /// The text of a plain field; empty for a secret.
    pub(super) fn plain_text(&self) -> &str {
        if self.secret {
            ""
        } else {
            &self.text
        }
    }

    /// Run `read` on the text, for validation that only borrows a secret.
    pub(super) fn with_text<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        read(&self.text)
    }

    /// The selection, in content bytes.
    pub(super) fn selected_range(&self) -> Range<usize> {
        self.selected.clone()
    }

    /// The composition range, in content bytes.
    pub(super) fn marked_range(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// Whether the caret is at the start of the selection.
    pub(super) fn is_reversed(&self) -> bool {
        self.reversed
    }

    /// Where the caret is: the moving end of the selection.
    pub(super) fn cursor(&self) -> usize {
        if self.reversed {
            self.selected.start
        } else {
            self.selected.end
        }
    }

    /// What to draw. A secret shows one bullet per grapheme cluster unless
    /// `reveal` is set.
    pub(super) fn display(&self, reveal: bool) -> Display<'_> {
        if self.secret && !reveal {
            let boundaries = graphemes::boundaries(&self.text);
            let text: String = std::iter::repeat_n(BULLET, boundaries.len() - 1).collect();
            Display {
                text: Cow::Owned(text),
                boundaries: Some(boundaries),
            }
        } else {
            Display {
                text: Cow::Borrowed(&self.text),
                boundaries: None,
            }
        }
    }

    // ----- Editing -----

    /// Replace the whole text with `text`, caret at the end.
    pub(super) fn set_text(&mut self, text: &str) {
        self.marked = None;
        let all = 0..self.text.len();
        let inserted = self.splice(all, text);
        self.collapse_to(inserted.end);
    }

    /// Insert pasted `text` over the selection. A secret drops the spaces
    /// and line breaks around the pasted value, which dashboards often
    /// copy along with a key.
    pub(super) fn paste(&mut self, text: &str) {
        let text = if self.secret { text.trim() } else { text };
        self.marked = None;
        let range = self.selected.clone();
        let inserted = self.splice(range, text);
        self.collapse_to(inserted.end);
    }

    /// Delete the selection, or else from the caret to where `motion`
    /// leads. Returns whether anything was deleted.
    pub(super) fn delete(&mut self, motion: Motion) -> bool {
        if self.delete_selection() {
            return true;
        }
        let cursor = self.cursor();
        let target = self.target(cursor, motion);
        if target == cursor {
            return false;
        }
        let range = cursor.min(target)..cursor.max(target);
        self.marked = None;
        let removed = self.splice(range, "");
        self.collapse_to(removed.start);
        true
    }

    /// Delete the selection. Returns whether it was not empty.
    pub(super) fn delete_selection(&mut self) -> bool {
        if self.selected.is_empty() {
            return false;
        }
        self.marked = None;
        let removed = self.splice(self.selected.clone(), "");
        self.collapse_to(removed.start);
        true
    }

    /// The selected text of a plain field, for the clipboard. A secret
    /// never gives its text to the clipboard.
    pub(super) fn selected_text(&self) -> Option<&str> {
        if self.secret || self.selected.is_empty() {
            None
        } else {
            Some(&self.text[self.selected.clone()])
        }
    }

    // ----- Caret and selection -----

    /// Move the caret by `motion`, dropping the selection. With a
    /// selection, a one-cluster move lands on the selection's edge.
    pub(super) fn move_caret(&mut self, motion: Motion) {
        let caret = match motion {
            Motion::Grapheme(Direction::Backward) if !self.selected.is_empty() => {
                self.selected.start
            }
            Motion::Grapheme(Direction::Forward) if !self.selected.is_empty() => self.selected.end,
            motion => self.target(self.cursor(), motion),
        };
        self.collapse_to(caret);
    }

    /// Extend the selection by moving its caret end by `motion`.
    pub(super) fn select(&mut self, motion: Motion) {
        let target = self.target(self.cursor(), motion);
        self.select_to(target);
    }

    /// Select the whole text.
    pub(super) fn select_all(&mut self) {
        self.selected = 0..self.text.len();
        self.reversed = false;
    }

    /// Select the word, space run or punctuation mark at `offset`, as a
    /// double click does. In a secret, select everything.
    pub(super) fn select_segment_at(&mut self, offset: usize) {
        if self.secret {
            self.select_all();
        } else {
            self.selected = graphemes::segment_at(&self.text, offset);
            self.reversed = false;
        }
    }

    /// Put the caret at `offset`, snapped to a grapheme cluster boundary.
    pub(super) fn move_to(&mut self, offset: usize) {
        let offset = graphemes::snap_to_boundary(&self.text, offset);
        self.collapse_to(offset);
    }

    /// Move the caret end of the selection to `offset`, snapped to a
    /// grapheme cluster boundary.
    pub(super) fn select_to(&mut self, offset: usize) {
        let offset = graphemes::snap_to_boundary(&self.text, offset);
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    // ----- Platform text services (UTF-16) -----

    /// Length of the text in UTF-16 code units.
    pub(super) fn len_utf16(&self) -> usize {
        self.text.encode_utf16().count()
    }

    /// UTF-16 offset of content offset `offset`.
    pub(super) fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.text.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    /// Content offset of UTF-16 offset `offset`, clamped to the text. An
    /// offset inside a surrogate pair moves past the pair.
    pub(super) fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        let mut utf8 = 0;
        for ch in self.text.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    /// UTF-16 range of content range `range`.
    pub(super) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    /// Content range of UTF-16 range `range`, ordered.
    pub(super) fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let (start, end) = (range.start.min(range.end), range.start.max(range.end));
        self.offset_from_utf16(start)..self.offset_from_utf16(end)
    }

    /// Select UTF-16 range `range`, as the platform asks.
    pub(super) fn set_selected_utf16(&mut self, range: &Range<usize>) {
        self.selected = self.range_from_utf16(range);
        self.reversed = false;
    }

    /// End the composition, keeping its text.
    pub(super) fn unmark(&mut self) {
        self.marked = None;
    }

    /// Replace UTF-16 `range` (or the composition, or the selection) with
    /// committed text, as the platform asks.
    pub(super) fn replace_utf16(&mut self, range: Option<&Range<usize>>, text: &str) {
        let range = self.platform_range(range);
        self.marked = None;
        let inserted = self.splice(range, text);
        self.collapse_to(inserted.end);
    }

    /// Replace UTF-16 `range` (or the composition, or the selection) with
    /// composing text, as an input method asks. `selected`, if given, is
    /// the new selection relative to the inserted text, in UTF-16.
    pub(super) fn replace_and_mark_utf16(
        &mut self,
        range: Option<&Range<usize>>,
        text: &str,
        selected: Option<&Range<usize>>,
    ) {
        let range = self.platform_range(range);
        let inserted = self.splice(range, text);
        self.marked = (!inserted.is_empty()).then_some(inserted.clone());
        let start_utf16 = self.offset_to_utf16(inserted.start);
        let inserted_utf16 = self.text[inserted.clone()].encode_utf16().count();
        self.selected = match selected {
            Some(selected) => self.range_from_utf16(
                &(start_utf16 + selected.start.min(inserted_utf16)
                    ..start_utf16 + selected.end.min(inserted_utf16)),
            ),
            None => inserted.end..inserted.end,
        };
        self.reversed = false;
    }

    /// What text services may read of UTF-16 `range` of a secret: one
    /// bullet per UTF-16 code unit, so lengths stay consistent and the
    /// secret is never read. Returns the text and the range it covers.
    pub(super) fn bullets_for_utf16(&self, range: &Range<usize>) -> (String, Range<usize>) {
        let actual = self.range_to_utf16(&self.range_from_utf16(range));
        let bullets = std::iter::repeat_n(BULLET, actual.len()).collect();
        (bullets, actual)
    }

    /// The text of UTF-16 `range` of a plain field, and the range it
    /// covers.
    pub(super) fn text_for_utf16(&self, range: &Range<usize>) -> (String, Range<usize>) {
        let content = self.range_from_utf16(range);
        let actual = self.range_to_utf16(&content);
        (self.text[content].to_owned(), actual)
    }

    // ----- Secrets -----

    /// Move the text out, leaving the field empty. Unused capacity is
    /// zeroed first, so the returned string holds the only copy; a secret
    /// buffer then reserves a fresh allocation.
    pub(super) fn take(&mut self) -> String {
        zero_spare_capacity(&mut self.text);
        let capacity = if self.secret { self.max_len } else { 0 };
        let text = std::mem::replace(&mut self.text, String::with_capacity(capacity));
        self.selected = 0..0;
        self.reversed = false;
        self.marked = None;
        text
    }

    /// Empty the field and overwrite its whole allocation with zeros.
    pub(super) fn wipe(&mut self) {
        scrub(&mut self.text);
        self.selected = 0..0;
        self.reversed = false;
        self.marked = None;
    }

    // ----- Internals -----

    /// Content range of a range the platform gave in UTF-16; without one,
    /// the composition, or else the selection.
    fn platform_range(&self, range: Option<&Range<usize>>) -> Range<usize> {
        range
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selected.clone())
    }

    /// Where `motion` leads from `from`.
    fn target(&self, from: usize, motion: Motion) -> usize {
        match motion {
            Motion::Grapheme(Direction::Backward) => graphemes::prev_grapheme(&self.text, from),
            Motion::Grapheme(Direction::Forward) => graphemes::next_grapheme(&self.text, from),
            Motion::Word(Direction::Backward) if !self.secret => {
                graphemes::prev_word(&self.text, from)
            }
            Motion::Word(Direction::Forward) if !self.secret => {
                graphemes::next_word(&self.text, from)
            }
            Motion::Word(Direction::Backward) | Motion::LineStart => 0,
            Motion::Word(Direction::Forward) | Motion::LineEnd => self.text.len(),
        }
    }

    fn collapse_to(&mut self, offset: usize) {
        self.selected = offset..offset;
        self.reversed = false;
    }

    /// Replace `range` with `text`, filtered and cut to fit `max_len`, in
    /// place. Returns where the inserted text now lies.
    fn splice(&mut self, range: Range<usize>, text: &str) -> Range<usize> {
        let end = self
            .text
            .floor_char_boundary(range.end.min(self.text.len()));
        let start = self.text.floor_char_boundary(range.start.min(end));
        let mut filtered = filter(text, self.secret);
        let room = self.max_len.saturating_sub(self.text.len() - (end - start));
        let fitted = graphemes::prefix_within(&filtered, room);
        self.text.replace_range(start..end, &filtered[..fitted]);
        if self.secret {
            scrub(&mut filtered);
            zero_spare_capacity(&mut self.text);
        }
        start..start + fitted
    }
}

impl Drop for EditBuffer {
    fn drop(&mut self) {
        if self.secret {
            scrub(&mut self.text);
        }
    }
}

impl fmt::Debug for EditBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("EditBuffer");
        if self.secret {
            debug.field("text", &"<redacted>");
        } else {
            debug
                .field("text", &self.text)
                .field("selected", &self.selected)
                .field("marked", &self.marked);
        }
        debug
            .field("secret", &self.secret)
            .field("max_len", &self.max_len)
            .finish_non_exhaustive()
    }
}

/// Whether `ch` is a bidirectional formatting character (the Unicode
/// Bidi_Control property). Pasted into a channel name or an address, these
/// can make the text read differently from what it is.
fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// `text` as it may enter a field: control and bidirectional formatting
/// characters removed. Line breaks and tabs become one space in a plain
/// field and disappear in a secret. A CR LF pair counts as one break.
/// Zero-width joiners stay, for emoji.
fn filter(text: &str, secret: bool) -> String {
    let mut filtered = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '\r' | '\n' | '\t') {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if !secret {
                filtered.push(' ');
            }
        } else if !ch.is_control() && !is_bidi_control(ch) {
            filtered.push(ch);
        }
    }
    filtered
}

/// Overwrite the whole allocation of `text` with zeros and empty it.
///
/// Safe code cannot get a mutable byte view of a `String`, so the string
/// is refilled with NUL characters up to its capacity, which does not
/// reallocate. `black_box` keeps the compiler from dropping the writes as
/// dead; like every zeroing in safe Rust, this is best effort.
pub(super) fn scrub(text: &mut String) {
    let capacity = text.capacity();
    text.clear();
    text.extend(std::iter::repeat_n('\0', capacity));
    std::hint::black_box(text.as_str());
    text.clear();
}

/// Overwrite the unused capacity of `text` with zeros, so text that was
/// deleted or moved does not linger past its end.
fn zero_spare_capacity(text: &mut String) {
    let len = text.len();
    let spare = text.capacity() - len;
    text.extend(std::iter::repeat_n('\0', spare));
    std::hint::black_box(text.as_str());
    text.truncate(len);
}

/// Horizontal scroll that keeps the caret visible in a field.
///
/// `scroll` is the current scroll offset, `caret` the caret position and
/// `content_width` the width of the text plus the caret, all from the
/// start of the text; `view_width` is the visible width. The caret stays
/// at least `margin` away from either edge when the text allows it, and
/// the text never scrolls past its end.
pub(super) fn scroll_to_reveal(
    scroll: f32,
    caret: f32,
    content_width: f32,
    view_width: f32,
    margin: f32,
) -> f32 {
    let max_scroll = (content_width - view_width).max(0.0);
    let margin = margin.min(view_width / 2.0).max(0.0);
    let mut scroll = scroll.clamp(0.0, max_scroll);
    if caret - scroll < margin {
        scroll = caret - margin;
    } else if caret - scroll > view_width - margin {
        scroll = caret - view_width + margin;
    }
    scroll.clamp(0.0, max_scroll)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Motion = Motion::Grapheme(Direction::Backward);
    const RIGHT: Motion = Motion::Grapheme(Direction::Forward);
    const WORD_LEFT: Motion = Motion::Word(Direction::Backward);
    const WORD_RIGHT: Motion = Motion::Word(Direction::Forward);

    fn plain(text: &str) -> EditBuffer {
        let mut buffer = EditBuffer::plain(256);
        buffer.set_text(text);
        buffer
    }

    fn secret(text: &str) -> EditBuffer {
        let mut buffer = EditBuffer::secret(256);
        buffer.set_text(text);
        buffer
    }

    fn text(buffer: &EditBuffer) -> String {
        buffer.with_text(str::to_owned)
    }

    /// Type `text` the way the field receives it: committed text from the
    /// platform, over the composition or else the selection.
    fn type_text(buffer: &mut EditBuffer, text: &str) {
        buffer.replace_utf16(None, text);
    }

    #[test]
    fn typing_inserts_at_the_caret_and_replaces_the_selection() {
        let mut buffer = plain("");
        type_text(&mut buffer, "h");
        type_text(&mut buffer, "i");
        assert_eq!(text(&buffer), "hi");
        assert_eq!(buffer.selected_range(), 2..2);
        buffer.move_caret(LEFT);
        type_text(&mut buffer, "e");
        assert_eq!(text(&buffer), "hei");
        assert_eq!(buffer.cursor(), 2);
        buffer.select_all();
        type_text(&mut buffer, "yo");
        assert_eq!(text(&buffer), "yo");
        assert_eq!(buffer.selected_range(), 2..2);
    }

    #[test]
    fn backspace_and_delete_remove_whole_clusters() {
        // "e" + combining acute, thumbs up with a skin tone, "x".
        let mut buffer = plain("e\u{301}\u{1F44D}\u{1F3FD}x");
        buffer.move_caret(LEFT);
        assert!(buffer.delete(LEFT));
        assert_eq!(text(&buffer), "e\u{301}x");
        assert!(buffer.delete(LEFT));
        assert_eq!(text(&buffer), "x");
        assert!(!buffer.delete(LEFT));
        assert!(buffer.delete(RIGHT));
        assert_eq!(text(&buffer), "");
        assert!(!buffer.delete(RIGHT));
    }

    #[test]
    fn word_deletion_and_movement() {
        let mut buffer = plain("live example key");
        assert!(buffer.delete(WORD_LEFT));
        assert_eq!(text(&buffer), "live example ");
        buffer.move_caret(Motion::LineStart);
        buffer.move_caret(WORD_RIGHT);
        assert_eq!(buffer.cursor(), 4);
        assert!(buffer.delete(WORD_RIGHT));
        assert_eq!(text(&buffer), "live ");
        buffer.move_caret(WORD_LEFT);
        assert_eq!(buffer.cursor(), 0);
    }

    #[test]
    fn selection_grows_from_the_caret_and_can_reverse() {
        let mut buffer = plain("abcdef");
        buffer.move_to(3);
        buffer.select(RIGHT);
        buffer.select(RIGHT);
        assert_eq!(buffer.selected_range(), 3..5);
        assert_eq!(buffer.cursor(), 5);
        buffer.select(LEFT);
        buffer.select(LEFT);
        buffer.select(LEFT);
        assert_eq!(buffer.selected_range(), 2..3);
        assert_eq!(buffer.cursor(), 2);
        buffer.select(Motion::LineStart);
        assert_eq!(buffer.selected_range(), 0..3);
        // A one-cluster move with a selection lands on its edge.
        buffer.move_caret(RIGHT);
        assert_eq!(buffer.selected_range(), 3..3);
        buffer.select(Motion::LineEnd);
        buffer.move_caret(LEFT);
        assert_eq!(buffer.selected_range(), 3..3);
        // Deleting with a selection deletes only the selection.
        buffer.select(WORD_RIGHT);
        assert!(buffer.delete(LEFT));
        assert_eq!(text(&buffer), "abc");
    }

    #[test]
    fn mouse_offsets_snap_to_clusters() {
        let mut buffer = plain("a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b");
        buffer.move_to(3);
        assert_eq!(buffer.cursor(), 1);
        buffer.select_to(12);
        assert_eq!(buffer.selected_range(), 1..19);
        buffer.select_to(0);
        assert_eq!(buffer.selected_range(), 0..1);
        assert_eq!(buffer.cursor(), 0);
    }

    #[test]
    fn double_click_selects_a_word() {
        let mut buffer = plain("rtmp://live.example.com/app");
        buffer.select_segment_at(10);
        assert_eq!(buffer.selected_text(), Some("live.example.com"));
        buffer.select_segment_at(5);
        assert_eq!(buffer.selected_text(), Some("/"));
    }

    #[test]
    fn input_is_filtered() {
        let mut buffer = plain("");
        // Bidi overrides and isolates, a control character, a ZWJ emoji.
        type_text(
            &mut buffer,
            "a\u{202E}b\u{2066}c\u{7}d\u{1F468}\u{200D}\u{1F469}",
        );
        assert_eq!(text(&buffer), "abcd\u{1F468}\u{200D}\u{1F469}");
        // Line breaks and tabs become one space each in a plain field.
        let mut buffer = plain("");
        buffer.paste("one\r\ntwo\nthree\tfour");
        assert_eq!(text(&buffer), "one two three four");
    }

    #[test]
    fn pasting_a_secret_trims_and_removes_line_breaks() {
        let mut buffer = secret("");
        buffer.paste("  live_123\r\n456 \n");
        assert_eq!(text(&buffer), "live_123456");
        // Typed spaces are kept: validation reports them instead.
        type_text(&mut buffer, " ");
        assert_eq!(text(&buffer), "live_123456 ");
    }

    #[test]
    fn max_len_cuts_at_a_cluster_boundary() {
        let mut buffer = EditBuffer::plain(6);
        type_text(&mut buffer, "abcd");
        // The family emoji is 18 bytes: it does not fit, and is not split.
        type_text(&mut buffer, "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}");
        assert_eq!(text(&buffer), "abcd");
        // "e" + combining acute is 3 bytes: it does not fit in 2.
        type_text(&mut buffer, "e\u{301}f");
        assert_eq!(text(&buffer), "abcd");
        type_text(&mut buffer, "efg");
        assert_eq!(text(&buffer), "abcdef");
        buffer.select_all();
        type_text(&mut buffer, "123456789");
        assert_eq!(text(&buffer), "123456");
        assert_eq!(buffer.cursor(), 6);
    }

    #[test]
    fn native_selection_and_length_use_utf16() {
        // Ported from gpui-0.3.0/examples/input.rs.
        let mut buffer = plain("e\u{1F642}\u{6F22}");
        assert_eq!(buffer.len_utf16(), 4);
        buffer.set_selected_utf16(&(1..3));
        assert_eq!(buffer.selected_range(), 1..5);
        assert_eq!(buffer.range_to_utf16(&buffer.selected_range()), 1..3);
        buffer.set_selected_utf16(&(3..99));
        assert_eq!(buffer.selected_range(), 5..8);
    }

    #[test]
    fn marked_selection_is_relative_to_inserted_text() {
        // Ported from gpui-0.3.0/examples/input.rs.
        let mut buffer = plain("A\u{1F642}Z");
        buffer.replace_and_mark_utf16(Some(&(1..3)), "\u{E9}\u{1F642}", Some(&(1..3)));
        assert_eq!(text(&buffer), "A\u{E9}\u{1F642}Z");
        assert_eq!(buffer.marked_range(), Some(1..7));
        assert_eq!(buffer.selected_range(), 3..7);

        buffer.replace_and_mark_utf16(None, "\u{6F22}", Some(&(1..1)));
        assert_eq!(text(&buffer), "A\u{6F22}Z");
        assert_eq!(buffer.marked_range(), Some(1..4));
        assert_eq!(buffer.selected_range(), 4..4);

        buffer.replace_and_mark_utf16(None, "", Some(&(0..0)));
        assert_eq!(text(&buffer), "AZ");
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(buffer.selected_range(), 1..1);
    }

    #[test]
    fn committing_replaces_the_composition() {
        let mut buffer = plain("ab");
        buffer.move_to(1);
        buffer.replace_and_mark_utf16(None, "ni", None);
        assert_eq!(buffer.marked_range(), Some(1..3));
        buffer.replace_utf16(None, "\u{4F60}");
        assert_eq!(text(&buffer), "a\u{4F60}b");
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(buffer.selected_range(), 4..4);
        // Typing also replaces a composition.
        buffer.replace_and_mark_utf16(None, "x", None);
        type_text(&mut buffer, "y");
        assert_eq!(text(&buffer), "a\u{4F60}yb");
        buffer.replace_and_mark_utf16(None, "z", None);
        buffer.unmark();
        assert_eq!(buffer.marked_range(), None);
        assert_eq!(text(&buffer), "a\u{4F60}yzb");
    }

    #[test]
    fn a_hidden_secret_displays_only_bullets_one_per_cluster() {
        let key = "live_123\u{E9}\u{1F44D}\u{1F3FD}";
        let buffer = secret(key);
        let display = buffer.display(false);
        // 8 ASCII letters, "é", and one emoji cluster.
        assert_eq!(display.text().chars().count(), 10);
        assert!(display.text().chars().all(|ch| ch == BULLET));
        assert!(!display.text().contains("live"));
        // Revealing shows the content; a plain field always does.
        assert_eq!(buffer.display(true).text(), key);
        assert_eq!(plain("abc").display(false).text(), "abc");
    }

    #[test]
    fn the_display_map_round_trips_on_boundaries() {
        let buffer = secret("ab\u{1F44D}\u{1F3FD}c");
        let display = buffer.display(false);
        let bullet = BULLET.len_utf8();
        for (index, content) in [0, 1, 2, 10, 11].into_iter().enumerate() {
            assert_eq!(display.to_display(content), index * bullet);
            assert_eq!(display.to_content(index * bullet), content);
        }
        // Inside a cluster, the offset of its bullet.
        assert_eq!(display.to_display(5), 2 * bullet);
        assert_eq!(display.range_to_display(&(1..10)), bullet..3 * bullet);
        // Past the end, the end.
        assert_eq!(display.to_content(99), 11);
        let plain = plain("abc");
        let display = plain.display(false);
        assert_eq!(display.to_display(2), 2);
        assert_eq!(display.to_content(2), 2);
    }

    #[test]
    fn secret_word_moves_and_double_click_cover_everything() {
        let mut buffer = secret("live_123-abc def");
        buffer.move_to(7);
        buffer.move_caret(WORD_LEFT);
        assert_eq!(buffer.cursor(), 0);
        buffer.move_caret(WORD_RIGHT);
        assert_eq!(buffer.cursor(), 16);
        buffer.move_to(7);
        buffer.select_segment_at(7);
        assert_eq!(buffer.selected_range(), 0..16);
        buffer.move_to(7);
        // From inside "123", to the very start, not the start of "123".
        assert!(buffer.delete(WORD_LEFT));
        assert_eq!(text(&buffer), "3-abc def");
    }

    #[test]
    fn secrets_never_reach_the_clipboard_text_services_or_debug() {
        let mut buffer = secret("live_123");
        buffer.select_all();
        assert_eq!(buffer.selected_text(), None);
        assert_eq!(buffer.plain_text(), "");
        let (bullets, actual) = buffer.bullets_for_utf16(&(2..99));
        assert_eq!(actual, 2..8);
        assert_eq!(bullets, "\u{2022}".repeat(6));
        let debug = format!("{buffer:?}");
        assert!(!debug.contains("live_123"), "{debug}");
        assert!(debug.contains("<redacted>"));
        // Nor the display of a revealed secret, which draws the value.
        let revealed = format!("{:?}", buffer.display(true));
        assert!(!revealed.contains("live_123"), "{revealed}");
        // A plain field shows its text to all of them.
        let mut buffer = plain("channel");
        buffer.select_all();
        assert_eq!(buffer.selected_text(), Some("channel"));
        assert_eq!(buffer.text_for_utf16(&(0..4)), ("chan".to_owned(), 0..4));
        assert!(format!("{buffer:?}").contains("channel"));
    }

    #[test]
    fn taking_and_wiping_leave_the_field_empty() {
        let mut buffer = secret("live_123");
        assert_eq!(buffer.take(), "live_123");
        assert_eq!(buffer.text, "");
        assert_eq!(buffer.selected_range(), 0..0);
        type_text(&mut buffer, "again");
        buffer.wipe();
        assert_eq!(buffer.text, "");
        assert_eq!(text(&buffer), "");
        assert_eq!(buffer.selected_range(), 0..0);
    }

    #[test]
    fn scrubbing_zeroes_the_whole_allocation() {
        let mut text = String::with_capacity(32);
        text.push_str("live_123");
        let capacity = text.capacity();
        scrub(&mut text);
        assert_eq!(text, "");
        assert_eq!(text.capacity(), capacity, "no reallocation");
        let mut text = String::with_capacity(16);
        text.push_str("abc");
        zero_spare_capacity(&mut text);
        assert_eq!(text, "abc");
    }

    #[test]
    fn secret_edits_stay_in_the_reserved_allocation() {
        let mut buffer = EditBuffer::secret(64);
        let capacity = buffer.text.capacity();
        for _ in 0..40 {
            type_text(&mut buffer, "k");
        }
        buffer.move_caret(Motion::LineStart);
        type_text(&mut buffer, "x");
        assert!(buffer.delete(RIGHT));
        assert_eq!(buffer.text.capacity(), capacity);
    }

    #[test]
    fn scroll_keeps_the_caret_in_view() {
        // Text narrower than the field never scrolls.
        assert!(scroll_to_reveal(0.0, 50.0, 80.0, 200.0, 8.0).abs() < f32::EPSILON);
        assert!(scroll_to_reveal(30.0, 50.0, 80.0, 200.0, 8.0).abs() < f32::EPSILON);
        // Typing past the right edge scrolls by just enough.
        assert!((scroll_to_reveal(0.0, 250.0, 300.0, 200.0, 8.0) - 58.0).abs() < 1e-4);
        // Moving back left scrolls back to keep the margin.
        assert!((scroll_to_reveal(58.0, 60.0, 300.0, 200.0, 8.0) - 52.0).abs() < 1e-4);
        // A caret already in view keeps the scroll.
        assert!((scroll_to_reveal(58.0, 150.0, 300.0, 200.0, 8.0) - 58.0).abs() < 1e-4);
        // At the end, never past the end of the text.
        assert!((scroll_to_reveal(0.0, 298.0, 300.0, 200.0, 8.0) - 100.0).abs() < 1e-4);
        // After deleting, the scroll shrinks with the text.
        assert!((scroll_to_reveal(100.0, 120.0, 220.0, 200.0, 8.0) - 20.0).abs() < 1e-4);
    }
}
